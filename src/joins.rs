//! Joining the physical lines of one paragraph group into a single text.
//!
//! `JoinEvidence::new` gathers document-wide evidence once: intact spelling counts, ALTO words, hyphenation patterns,
//! and the `WrapPlan`. `join` then decides each boundary in turn: flowed soft breaks, ALTO, multi-line repairs from
//! `wraps`, structured tokens, and finally the pairwise hyphen (`hyphens`) and join (`J_`) rules, recording each
//! decision in the audit. The resulting `Joined` text carries a character map to source coordinates, which
//! `sentences` and `roadmap` use. The submodule `wraps` plans repairs that span several lines.

mod wraps;

use crate::hyphens::{self, Hyphenation};
use crate::lexicon::Lexicon;
use crate::{Audit, Decision, Joined, Line, Options, Petals, Source, indent};
use regex::Regex;
use std::cell::{Cell, OnceCell};
use std::collections::HashMap;
use std::sync::LazyLock;
pub(crate) use wraps::WrapPlan;

const LIST_WORD_LIMIT: usize = 6;

// List lines contain no terminal punctuation followed by a space or the end of the line.
// Include closing quotation marks and brackets attached to that punctuation.
static TERMINAL: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"[.!?…][”’"')\]}]*(?: |$)"#).expect("punctuation disqualifying a list line"));
static LETTER_END: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[\p{L}\p{M}]$").expect("trailing letter or mark"));
static LOWER_FRAGMENT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^\p{Ll}[\p{L}\p{M}]").expect("at least two letters or marks, starting with a lowercase letter")
});
static RIGHT_FRAGMENT: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^[\p{L}\p{M}]{2,}").expect("initial pair of letters or marks"));
static LEFT_FRAGMENT: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"[\p{L}\p{M}]{2,}$").expect("final pair of letters or marks"));
static FRAGMENT_BLOCKER: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"[\p{L}\p{M}\p{N}-]$").expect("a letter, mark, number, or hyphen"));
// A border, a grammar assignment, a dotted section number, or a footer can be evidence of a layout problem.
static STRUCTURE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(concat!(
        r"^(?:[|+][-+|]{2,}|[[:alnum:]_-]+\s*::?=|",
        r"[[:digit:]]+(?:\.[[:digit:]]+)+\.?\s|[[:alnum:][:space:]]+\[Page [[:digit:]]+\])"
    ))
    .expect("likely structural markup")
});

pub(crate) struct JoinEvidence<'a> {
    lines: &'a [Line],
    groups: &'a [Vec<usize>],
    counts: OnceCell<HashMap<String, usize>>,
    pattern_source: Option<&'a str>,
    patterns: OnceCell<Hyphenation>,
    alto: HashMap<usize, &'a str>,
    any_visible_petals: bool,
    missing_lexicon: Cell<bool>,
    wraps: &'a WrapPlan,
}

impl<'a> JoinEvidence<'a> {
    pub(crate) fn new(
        lines: &'a [Line],
        groups: &'a [Vec<usize>],
        options: &'a Options,
        petals: &Petals,
        wraps: &'a WrapPlan,
    ) -> Self {
        // ALTO uses physical line numbers, and the first row for a line takes precedence.
        let mut alto = HashMap::new();
        if petals.has("H_ALTO") && !(options.flowed && petals.has("J_FLOWED")) {
            for (line, word) in &options.alto {
                alto.entry(*line).or_insert(word.as_str());
            }
        }
        let any_visible_petals = crate::all_rules()
            .iter()
            .any(|rule| rule.id.starts_with("H_") && rule.id != "H_ORPHAN" && petals.has(rule.id));
        Self {
            lines,
            groups,
            counts: OnceCell::new(),
            alto,
            any_visible_petals,
            missing_lexicon: Cell::new(false),
            pattern_source: options.hyphenation.as_deref(),
            patterns: OnceCell::new(),
            wraps,
        }
    }

    pub(crate) fn counts(&self) -> &HashMap<String, usize> {
        self.counts.get_or_init(|| spelling_counts(self.lines, self.groups))
    }

    pub(crate) fn patterns(&self) -> Option<&Hyphenation> {
        self.pattern_source.map(|source| self.patterns.get_or_init(|| Hyphenation::parse(source)))
    }

    pub(crate) fn note_missing_lexicon(&self) {
        self.missing_lexicon.set(true);
    }

    pub(crate) fn missing_lexicon(&self) -> bool {
        self.missing_lexicon.get()
    }
}

pub(crate) fn spelling_counts(lines: &[Line], groups: &[Vec<usize>]) -> HashMap<String, usize> {
    let mut spans: Vec<_> = lines.iter().map(|line| 0..line.text.len()).collect();

    // Remove all trailing wrap fragments first. Record the leading fragments which must also be
    // removed, but wait until the trailing edits are complete to count anything.
    let mut successors = Vec::new();
    for pair in groups.iter().flat_map(|group| group.windows(2)) {
        let [left, right] = [pair[0], pair[1]];
        if lines[left].literal.is_none()
            && lines[right].literal.is_none()
            && !lines[left].removed
            && !lines[right].removed
            && let Some((_, start)) = hyphens::trailing_fragment(&lines[left].text)
            && hyphens::leading_fragment(&lines[right].text).is_some()
        {
            spans[left].end = start;
            successors.push(right);
        }
    }
    for right in successors {
        let end = spans[right].end;
        if let Some(word) = hyphens::leading_fragment(&lines[right].text[..end]) {
            spans[right].start = word.len();
        }
    }

    // Match the same fragments as the wrap pass, and treat typographic hyphens as ASCII in the count.
    let mut counts = HashMap::new();
    for (line, span) in lines.iter().zip(spans) {
        if line.literal.is_some() || line.removed {
            continue;
        }
        for word in hyphens::words(&line.text[span]) {
            *counts.entry(hyphens::spelling_key(word)).or_insert(0) += 1;
        }
    }
    counts
}

pub(crate) fn join(
    ids: &[usize],
    options: &Options,
    petals: &Petals,
    lexicon: &dyn Lexicon,
    evidence: &JoinEvidence,
    audit: &mut Audit,
    paragraph: usize,
) -> Result<Joined, String> {
    let lines = evidence.lines;
    let first = &lines[ids[0]];
    let mut joined = Joined {
        text: first.text.clone(),
        map: first.map.clone(),
        layout_ends: Vec::new(),
        review: Vec::new(),
        protected_punctuation: Vec::new(),
    };
    let flowed = options.flowed && petals.has("J_FLOWED");
    let list_lines = !flowed
        && petals.has("J_LIST_LINES")
        && ids.len() >= 2
        && ids.iter().all(|&id| {
            let text = &lines[id].text;
            text.split(' ').take(LIST_WORD_LIMIT + 1).count() <= LIST_WORD_LIMIT && !TERMINAL.is_match(text)
        });
    let list_evidence = list_lines.then(|| {
        format!(
            "{} physical lines, none with terminal punctuation, each with at most {LIST_WORD_LIMIT} words",
            ids.len()
        )
    });
    let check_layout = !flowed && !list_lines && petals.has("J_JOHNFLUX");
    let check_unmarked = !flowed && !list_lines && petals.has("J_UNMARKED_WORD") && lexicon.available();
    let mut in_quote = false;

    for pair in ids.windows(2) {
        let (left, right) = (&lines[pair[0]], &lines[pair[1]]);
        let glyph = left.text.chars().next_back();
        let visible = glyph.is_some_and(|ch| hyphens::is_wrap_hyphen(ch) || hyphens::is_dash(ch));

        // Flowed text trusts the sender's soft breaks. Otherwise, try ALTO first, then repairs with
        // evidence for a complete word or structured token, then the ordinary pairwise rules.
        let supplied = evidence.alto.get(&(pair[0] + 1));
        let decision = if flowed {
            options.delsp.then(|| {
                Decision::new("join", "J_FLOWED", "retain", "space", false, "format=flowed soft break; DelSp=yes")
            })
        } else if let Some(alto) = supplied.and_then(|word| hyphens::alto(&joined.text, &right.text, word)) {
            Some(alto)
        } else if let Some(word) = evidence.wraps.decision(pair[0], pair[1]) {
            Some(word)
        } else if pair[1] == pair[0] + 1
            && let Some(token) = wraps::structured(&joined.text, left, right, petals)
        {
            Some(token)
        } else if visible && evidence.any_visible_petals {
            hyphens::visible(&joined.text, &right.text, petals, lexicon, evidence)
        } else if !visible
            && !list_lines
            && petals.has("J_PUNCT")
            && (left.text.ends_with(['(', '[', '{'])
                || right.text.starts_with([',', ';', ':', '!', '?', '%', ')', ']', '}']))
        {
            Some(Decision::new("join", "J_PUNCT", "retain", "space", true, "Punctuation at physical line boundary"))
        } else if check_unmarked
            && LOWER_FRAGMENT.is_match(&right.text)
            && LETTER_END.is_match(left.text.rsplit(' ').next().unwrap_or(""))
        {
            unmarked(&joined.text, &right.text, lexicon, evidence, petals)
        } else {
            None
        };

        // Preserve the most recent curly quote across physical lines. A new hint outside speech
        // is weaker than a list decision, and only matters if the lexical pass leaves a space.
        let hints = if check_layout {
            if let Some(quote) = left.text.chars().rev().find(|&ch| matches!(ch, '“' | '”')) {
                in_quote = quote == '“';
            }
            if in_quote { String::new() } else { layout_hint(left, right, options.tab_width) }
        } else {
            String::new()
        };
        let source = end_source(left, pair[0]);
        let context = (decision.is_some() || list_lines || !hints.is_empty())
            .then(|| format!("{} ⏎ {}", tail(&joined.text, 65), head(&right.text, 65)));

        // Record the choice at the original physical column. Keep the coordinate map aligned
        // when an override or rule removes a printed glyph. A space inserted here has no source.
        let mut space = true;
        if let Some(decision) = decision {
            let ambiguous = decision.ambiguous;
            let choice = audit.record(paragraph, source, decision, context.as_deref().unwrap_or_default().into())?;
            if choice == "drop" {
                joined.text.pop();
                joined.map.pop();
            }
            space = choice == "space";
            if ambiguous {
                joined.review.push(joined.map.len());
            }
        }

        // Layout hints compete only when the boundary between the two lines still holds a space.
        if space {
            let layout = if let Some(list) = &list_evidence {
                Some(Decision::new("layout", "J_LIST_LINES", "split", "keep", true, list.as_str()))
            } else if !hints.is_empty() {
                let split = petals.has("J_JOHNFLUX_SPLIT");
                let description = if split { format!("{hints}; petal=J_JOHNFLUX_SPLIT") } else { hints };
                let (choice, alternative) = if split { ("split", "keep") } else { ("keep", "split") };
                Some(Decision::new("layout", "J_JOHNFLUX", choice, alternative, true, description))
            } else {
                None
            };
            if let Some(layout) = layout {
                if audit.record(paragraph, source, layout, context.unwrap_or_default())? == "split" {
                    joined.layout_ends.push(joined.map.len());
                }
                joined.review.push(joined.map.len());
            }
            joined.text.push(' ');
            joined.map.push(None);
        }
        joined.text.push_str(&right.text);
        joined.map.extend_from_slice(&right.map);
    }

    // Report the first likely structural line, then a paragraph-final hyphen with no continuation.
    if petals.has("J_STRUCTURE")
        && let Some(&id) = ids.iter().find(|&&id| STRUCTURE.is_match(&lines[id].text))
        && let Some(&source) = lines[id].map.iter().flatten().next()
    {
        let decision = Decision::new(
            "structure",
            "J_STRUCTURE",
            "reflow",
            "pre-filter or parse structurally",
            true,
            "Possible numbered heading, grammar, table or page footer",
        );
        audit.record(paragraph, source, decision, head(&lines[id].text, 140).into())?;
    }
    if petals.has("H_ORPHAN")
        && joined.text.ends_with(hyphens::is_wrap_hyphen)
        && let Some(&Some(source)) = joined.map.last()
    {
        let decision = Decision::new(
            "hyphen",
            "H_ORPHAN",
            "keep",
            "",
            true,
            "No same-paragraph continuation; inspect the original text.",
        );
        audit.record(paragraph, source, decision, tail(&joined.text, 70).into())?;
        joined.review.push(joined.map.len());
    }
    Ok(joined)
}

fn unmarked(
    left: &str,
    right: &str,
    lexicon: &dyn Lexicon,
    evidence: &JoinEvidence,
    petals: &Petals,
) -> Option<Decision> {
    // Limit the left match to the final token. The character before the fragment cannot be
    // a letter, mark, number, or ASCII hyphen, which rules out the tail of a larger spelling.
    let token = left.rsplit(' ').next()?;
    let matched = LEFT_FRAGMENT.find(token)?;
    if FRAGMENT_BLOCKER.is_match(&token[..matched.start()]) {
        return None;
    }
    let left = matched.as_str();
    let right = RIGHT_FRAGMENT.find(right)?.as_str();
    let word = format!("{left}{right}");
    let known = [&word[..], left, right].map(|candidate| lexicon.lookup(candidate));
    if known[0] != Some(true) {
        return None;
    }

    // An unknown fragment is inconclusive. The fusing refinement needs a definite rejection.
    let fuse = petals.has("J_UNMARKED_WORD_FUSE") && known[1..].contains(&Some(false));
    let mut description = format!(
        "known(joined/left/right)={}; intact count={}",
        known.map(hyphens::verdict).join("/"),
        hyphens::count(evidence.counts(), &word)
    );
    let (choice, alternative) = if fuse {
        description.push_str("; petal=J_UNMARKED_WORD_FUSE");
        ("retain", "space")
    } else {
        ("space", "retain")
    };
    Some(Decision::new("join", "J_UNMARKED_WORD", choice, alternative, true, description))
}

fn layout_hint(left: &Line, right: &Line, tab_width: usize) -> String {
    let mut hints = Vec::new();
    if indent(&right.raw, tab_width) > indent(&left.raw, tab_width) {
        hints.push("indent-increase");
    }
    if right.text.starts_with('“') {
        hints.push("opening-quote");
    }
    if !left.text.ends_with([',', '-']) && !LETTER_END.is_match(left.text.rsplit(' ').next().unwrap_or("")) {
        hints.push("non-letter-comma-hyphen-end");
    }
    hints.join("; ")
}

fn end_source(line: &Line, id: usize) -> Source {
    line.map.last().copied().flatten().unwrap_or(Source { line: id + 1, column: 1 })
}

fn head(text: &str, count: usize) -> &str {
    &text[..text.char_indices().nth(count).map_or(text.len(), |(i, _)| i)]
}

fn tail(text: &str, count: usize) -> &str {
    &text[text.char_indices().nth_back(count - 1).map_or(0, |(i, _)| i)..]
}
