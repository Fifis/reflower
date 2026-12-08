//! Repair plan for words, numbers, and URLs broken across physical lines.
//!
//! `WrapPlan::new` scans the prepared lines before paragraph grouping and records dictionary-supported multi-line
//! repairs (`H_MULTILINE`, `J_MULTILINE`), bridging at most `Options::max_empty_lines` empty lines.
//! `paragraphs::group` asks `bridges_blank` before splitting at a blank gap, and `joins::join` takes each planned
//! `decision`. `structured` repairs a number or URL at a single wrap (`J_WRAP_NUMBER`, `J_WRAP_URL`).

use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;

use regex::Regex;

use crate::{Decision, Line, Options, Petals, lexicon::Lexicon};

// Read one alphabetic piece per physical boundary. Combining marks may follow a letter, and a
// lowercase first letter on following lines rules out most headings, list labels, and proper names.
static LETTERS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\p{L}[\p{L}\p{M}]*$").unwrap());
static CONTINUATION: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\p{Ll}[\p{L}\p{M}]*").unwrap());

// Limit look-ahead by assembled word length, allowing even long compounds to span many short fragments.
const MAX_WORD_BYTES: usize = 256;

const OPEN: [char; 9] = ['(', '[', '{', '“', '‘', '"', '\'', '«', '<'];
const CLOSE: [char; 14] = ['.', ',', ':', ';', '!', '?', ')', ']', '}', '"', '\'', '”', '»', '>'];

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mark {
    None,
    Soft,
    Printed,
}

struct WordWrap {
    rule: &'static str,
    kind: &'static str,
    choice: &'static str,
    alternative: &'static str,
    evidence: String,
    discretionary: bool,
}

/// A precomputed repair plan also tells the paragraph pass which blank gaps have lexical evidence for a keep.
#[derive(Default)]
pub(crate) struct WrapPlan {
    boundaries: HashMap<(usize, usize), WordWrap>,
}

impl WrapPlan {
    pub(crate) fn new(lines: &[Line], options: &Options, petals: &Petals, lexicon: &dyn Lexicon) -> Self {
        let mut plan = Self::default();
        let marked = petals.has("H_MULTILINE");
        let unmarked = petals.has("J_MULTILINE");
        if options.flowed || !(marked || unmarked) {
            return plan;
        }

        // Retain every physical index. Empty lines can be traversed only within the requested gap limit.
        let ids: Vec<_> = (0..lines.len()).filter(|&i| !lines[i].text.is_empty()).collect();
        let alto: HashSet<_> = options.alto.iter().map(|(line, _)| *line).collect();
        let mut start = 0;
        while let Some(&first) = ids.get(start) {
            let Some(token) = last_token(&lines[first].text) else {
                start += 1;
                continue;
            };
            let (stem, mut mark) = piece_mark(token);
            if opaque(&lines[first]) || !LETTERS.is_match(stem) {
                start += 1;
                continue;
            }

            // Accumulate fragments through single-word middle lines. The last line can contain further prose.
            let mut stitched = stem.to_owned();
            let mut cuts = Vec::new();
            let mut rejected = false;
            let mut previous_piece = stem;
            let mut best = None;
            for (end, pair) in (start + 1..).zip(ids[start..].windows(2)) {
                let [left, right] = [pair[0], pair[1]];
                if right - left - 1 > options.max_empty_lines
                    || lines[left].prefixed != lines[right].prefixed
                    || (petals.has("H_ALTO") && alto.contains(&(left + 1)))
                    || lines[left + 1..=right].iter().any(opaque)
                    || match mark {
                        Mark::None => !unmarked,
                        Mark::Printed => !marked,
                        Mark::Soft => !marked || !petals.has("H_SOFT"),
                    }
                {
                    break;
                }
                let Some(piece) = CONTINUATION.find(&lines[right].text).map(|piece| piece.as_str()) else { break };
                if stitched.len() + piece.len() > MAX_WORD_BYTES {
                    break;
                }
                if !rejected && lexicon.available() {
                    rejected = lexicon.lookup(previous_piece) == Some(false);
                }
                cuts.push((stitched.len(), mark));
                stitched.push_str(piece);

                // A wrapped line still ending in a printed hyphen needs another piece. Ordinarily require
                // three pieces. A marked two-piece split may also bridge an explicitly permitted blank gap.
                let rest = &lines[right].text[piece.len()..];
                let next_mark = piece_mark(&lines[right].text).1;
                let unfinished = rest.chars().count() == 1 && next_mark != Mark::None;
                if !unfinished && (cuts.len() >= 2 || (right - left > 1 && mark != Mark::None)) {
                    let rejected_piece = rejected || (lexicon.available() && lexicon.lookup(piece) == Some(false));
                    if let Some((word, retained, soft)) = spelling(&stitched, &cuts, rejected_piece, lexicon) {
                        best = Some((end, word, retained, soft));
                    }
                }
                if !(rest.is_empty() || unfinished) {
                    break;
                }
                previous_piece = piece;
                mark = next_mark;
            }

            let Some((end, word, retained, soft)) = best else {
                start += 1;
                continue;
            };
            // The strongest available reconstruction supplies independent audit choices at each source wrap.
            let support = if soft { "all wrap hyphens are discretionary" } else { "complete spelling recognised" };
            for (step, pair) in ids[start..=end].windows(2).enumerate() {
                let [left, right] = [pair[0], pair[1]];
                let (column, marker) = cuts[step];
                let (rule, kind, choice, alternative) = match marker {
                    Mark::None => ("J_MULTILINE", "join", "retain", "space"),
                    Mark::Printed if retained.contains(&column) => ("H_MULTILINE", "hyphen", "retain", "drop | space"),
                    _ => ("H_MULTILINE", "hyphen", "drop", "retain | space"),
                };
                let evidence =
                    format!("word={word}; {support}; pieces={}; empty lines={}", end - start + 1, right - left - 1);
                plan.boundaries
                    .insert((left, right), WordWrap { rule, kind, choice, alternative, evidence, discretionary: soft });
            }
            // A second wrap can start at the last word of the final line, but cannot reuse the same piece.
            start = end + usize::from(!lines[ids[end]].text.contains(' '));
        }
        plan
    }

    pub(crate) fn contains_boundary(&self, left: usize, right: usize) -> bool {
        self.boundaries.contains_key(&(left, right))
    }

    pub(crate) fn bridges_blank(&self, left: usize, right: usize) -> bool {
        right.saturating_sub(left) > 1 && self.contains_boundary(left, right)
    }

    pub(super) fn decision(&self, left: usize, right: usize) -> Option<Decision> {
        let wrap = self.boundaries.get(&(left, right))?;
        Some(Decision::new(wrap.kind, wrap.rule, wrap.choice, wrap.alternative, !wrap.discretionary, &wrap.evidence))
    }
}

fn opaque(line: &Line) -> bool {
    line.literal.is_some() || line.removed || line.heading || line.signature || line.raw.contains('\x0c')
}

fn last_token(line: &str) -> Option<&str> {
    let token = line.rsplit(' ').next()?.trim_start_matches(OPEN);
    (!token.is_empty()).then_some(token)
}

fn piece_mark(text: &str) -> (&str, Mark) {
    if let Some(part) = text.strip_suffix('\u{ad}') {
        (part, Mark::Soft)
    } else if let Some(part) = text.strip_suffix(['-', '‐']) {
        (part, Mark::Printed)
    } else {
        (text, Mark::None)
    }
}

fn spelling(
    word: &str,
    cuts: &[(usize, Mark)],
    rejected: bool,
    lexicon: &dyn Lexicon,
) -> Option<(String, Vec<usize>, bool)> {
    if cuts.iter().all(|&(_, mark)| mark == Mark::Soft) {
        return Some((word.into(), Vec::new(), true));
    }
    // A definite rejection of a fragment distinguishes a likely broken word from common adjacent words.
    if !rejected || !lexicon.available() {
        return None;
    }
    if lexicon.lookup(word) == Some(true) {
        return Some((word.into(), Vec::new(), false));
    }
    // Try preserving one ordinary hyphen, or all of them. This covers common compounds without enumerating
    // every combination of printed wrap marks in a long sequence. True soft hyphens always disappear.
    let printed: Vec<_> = cuts.iter().filter_map(|&(at, mark)| (mark == Mark::Printed).then_some(at)).collect();
    for retained in printed.iter().map(std::slice::from_ref).chain(std::iter::once(printed.as_slice())) {
        if retained.is_empty() {
            break;
        }
        let mut candidate = word.to_owned();
        for &position in retained.iter().rev() {
            candidate.insert(position, '-');
        }
        if lexicon.lookup(&candidate) == Some(true) {
            return Some((candidate, retained.to_vec(), false));
        }
    }
    None
}

// Use an explicit decimal, grouped thousands, or scientific exponent. Bare adjacent integers do not
// identify a wrap, and a trailing full stop is considered as a decimal point only in prose.
static NUMBER: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^[+-]?(?:[0-9]{1,3}(?:,[0-9]{3})+|[0-9]+)(?:\.[0-9]+)?(?:[eE][+-]?[0-9]+)?$").unwrap()
});
static NUMBER_RIGHT: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^(?:(?:[.,Ee]|[Ee][+-]|[+-])?[0-9][0-9.,Ee+-]*)").unwrap());

fn number(left: &str, physical: &str, right: &str) -> Option<String> {
    let left = left.trim_start_matches(['$', '£', '€']);
    let piece = NUMBER_RIGHT.find(right)?.as_str();
    let rest = &right[piece.len()..];
    let piece = piece.trim_end_matches(['.', ',']);
    if rest.starts_with(|ch: char| ch.is_alphabetic() || ch == '_') || (left.ends_with('.') && physical == left) {
        return None;
    }
    // Two four-digit years on opposite sides of a stop are stronger evidence for separate clauses.
    let year = |value: &str| value.len() == 4 && value.parse::<u16>().is_ok_and(|value| (1000..=2999).contains(&value));
    if left.strip_suffix('.').is_some_and(year) && year(piece) {
        return None;
    }
    // A standalone digit fragment or one followed by a unit can finish an already printed decimal or exponent.
    let unit = rest.split_whitespace().next().unwrap_or_default().trim_end_matches(CLOSE);
    let fractional = left.contains(['.', 'e', 'E'])
        && NUMBER.is_match(left)
        && piece.bytes().all(|ch| ch.is_ascii_digit())
        && matches!(unit, "" | "%" | "°C" | "km" | "cm" | "mm" | "kg" | "mg" | "kHz" | "Hz" | "m" | "s");
    let anchor = left.ends_with(['.', ',', 'e', 'E'])
        || left.strip_suffix(['-', '+']).is_some_and(|stem| stem.ends_with(['e', 'E']))
        || piece.starts_with(['.', ',', 'e', 'E'])
        || (left.contains(',') && !NUMBER.is_match(left))
        || fractional;
    if !anchor {
        return None;
    }
    let candidate = format!("{left}{piece}");
    NUMBER.is_match(&candidate).then_some(candidate)
}

// A URL must have an explicit scheme or www prefix and at least two DNS labels (or an IPv4-shaped
// authority). The final character class admits ordinary path, query, and fragment punctuation.
static URL: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(concat!(
        r"(?i)^(?:https?://|ftp://|www\.)[a-z0-9](?:[a-z0-9-]*[a-z0-9])?",
        r"(?:\.[a-z0-9](?:[a-z0-9-]*[a-z0-9])?)+(?::[0-9]{1,5})?(?:[/?#][a-z0-9.~:/?#@!$&'()*+,;=%_-]*)?$"
    ))
    .unwrap()
});
static URL_START: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)^(?:https?:|ftp:|www\.)").unwrap());

fn url(left: &str, right: &str) -> Option<String> {
    let partial = ["http:", "https:", "ftp:", "www."].iter().any(|prefix| {
        left.len() < prefix.len() && prefix.get(..left.len()).is_some_and(|s| s.eq_ignore_ascii_case(left))
    });
    if !partial && !URL_START.is_match(left) {
        return None;
    }
    let piece = right.split(' ').next()?.trim_end_matches(CLOSE);
    let prose =
        matches!(piece, "a" | "an" | "the" | "it" | "and" | "or" | "for" | "of" | "to" | "in" | "with" | "from");
    let path_start = left.rfind("://").map_or(0, |at| at + 3);
    let has_path = left[path_start..].contains(['/', '?', '#']);
    let structured_piece = piece.starts_with(['/', '?', '#', '&']) || piece.contains(['/', '=', '%']);
    let partial_percent = left.rsplit_once('%').is_some_and(|(_, digits)| {
        digits.len() < 2
            && digits.bytes().all(|c| c.is_ascii_hexdigit())
            && piece.bytes().take(2 - digits.len()).filter(u8::is_ascii_hexdigit).count() == 2 - digits.len()
    });

    // A complete, independently usable URL followed by a bare word is ordinarily a prose break.
    let anchor = !URL.is_match(left)
        || structured_piece
        || partial_percent
        || (has_path
            && left.ends_with(['/', '?', '&', '=', '#', '-', '_'])
            && !prose
            && (!right.contains(' ') || piece.starts_with(char::is_lowercase)));
    let candidate = format!("{left}{piece}");
    (anchor && !piece.is_empty() && URL.is_match(&candidate)).then_some(candidate)
}

pub(super) fn structured(joined: &str, left: &Line, right: &Line, petals: &Petals) -> Option<Decision> {
    if opaque(left) || opaque(right) {
        return None;
    }
    let last = last_token(joined)?;
    // Prefer a URL witness because digits and punctuation can be part of a URL's query.
    let (rule, spelling) = if petals.has("J_WRAP_URL")
        && let Some(url) = url(last, &right.text)
    {
        ("J_WRAP_URL", url)
    } else if petals.has("J_WRAP_NUMBER")
        && let Some(number) = number(last, &left.text, &right.text)
    {
        ("J_WRAP_NUMBER", number)
    } else {
        return None;
    };
    Some(Decision::new("join", rule, "retain", "space", true, format!("structured continuation={spelling}")))
}
