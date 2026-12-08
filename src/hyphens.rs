//! Hyphen decisions at a physical wrap: drop, retain, or space.
//!
//! `visible` applies the ordered `H_` rules to a printed wrap hyphen, using dictionary evidence from `lexicon`,
//! spellings attested elsewhere in the input (counted by `joins::JoinEvidence`), and optional Liang patterns
//! (`Hyphenation`). `alto` settles a wrap from ALTO metadata. The fragment and spelling helpers (`is_wrap_hyphen`,
//! `is_dash`, `spelling_key`, `trailing_fragment`) are shared with `joins` and its `wraps` plan, which record the
//! resulting decisions in the audit.

use crate::case::lowercase_spelling;
use crate::joins::JoinEvidence;
use crate::lexicon::Lexicon;
use crate::{Decision, Petals};
use regex::Regex;
use std::collections::HashMap;
use std::sync::LazyLock;

// A lexical fragment can contain combining marks and further runs after a hyphen or an apostrophe.
// Use this same alphabet when deciding a wrap and when counting intact spellings elsewhere.
const WORD: &str = r"[\p{L}\p{M}]+(?:[-‐‑'’][\p{L}\p{M}]+)*";
pub(crate) const DICTIONARY_PETALS: &[&str] = &[
    "H_SUSPENDED",
    "H_JOIN_ONLY",
    "H_JOIN_FRAGMENT",
    "H_BOTH_VALID",
    "H_HYPHEN_VALID",
    "H_JOIN_UNKNOWN_HYPHEN",
    "H_COMPOUND",
];
pub(crate) const ATTESTATION_PETALS: &[&str] = &["H_ATTESTED_JOIN", "H_ATTESTED_HYPHEN", "H_BOTH_ATTESTED"];
static WORDS: LazyLock<Regex> = LazyLock::new(|| Regex::new(WORD).expect("word fragments"));
static WORD_START: LazyLock<Regex> = LazyLock::new(|| Regex::new(&format!(r"^{WORD}")).expect("right fragment"));
static WORD_WRAP: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(&format!(r"({WORD})[-‐‑\u{{ad}}]$")).expect("left fragment and its wrap hyphen"));
static LETTERS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[\p{L}\p{M}]+$").expect("only letters and marks"));
static CAPITAL: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\p{Lu}").expect("initial capital"));
static ALTO_LEFT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"[\p{L}\p{M}\p{N}'’-]+$").expect("ALTO left fragment, including punctuation and digits")
});
static ALTO_RIGHT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^[\p{L}\p{M}\p{N}'’-]+").expect("ALTO right fragment, including punctuation and digits")
});

pub(crate) fn is_wrap_hyphen(ch: char) -> bool {
    matches!(ch, '-' | '‐' | '‑' | '\u{ad}')
}

pub(crate) fn is_dash(ch: char) -> bool {
    matches!(ch, '–' | '—')
}

fn alternatives(choice: &str) -> String {
    ["drop", "retain", "space"].into_iter().filter(|&candidate| candidate != choice).collect::<Vec<_>>().join(" | ")
}

fn hyphen(rule: &'static str, choice: &'static str, ambiguous: bool, evidence: impl Into<String>) -> Decision {
    Decision::new("hyphen", rule, choice, alternatives(choice), ambiguous, evidence)
}

pub(crate) fn verdict(value: Option<bool>) -> &'static str {
    match value {
        Some(true) => "TRUE",
        Some(false) => "FALSE",
        None => "NA",
    }
}

pub(crate) fn spelling_key(spelling: &str) -> String {
    lowercase_spelling(&spelling.replace(['‐', '‑'], "-"))
}

pub(crate) fn count(counts: &HashMap<String, usize>, spelling: &str) -> usize {
    counts.get(&spelling_key(spelling)).copied().unwrap_or(0)
}

pub(crate) fn words(text: &str) -> impl Iterator<Item = &str> {
    WORDS.find_iter(text).map(|item| item.as_str())
}

pub(crate) fn leading_fragment(text: &str) -> Option<&str> {
    WORD_START.find(text).map(|item| item.as_str())
}

pub(crate) fn trailing_fragment(text: &str) -> Option<(&str, usize)> {
    // Limit the search to the final space-delimited token. Searching the whole reconstructed
    // paragraph once per wrap would repeat work on everything that has already been joined.
    let token = text.rsplit(' ').next().expect("at least one field");
    WORD_WRAP
        .captures(token)
        .and_then(|matched| matched.get(1))
        .map(|item| (item.as_str(), text.len() - token.len() + item.start()))
}

pub(crate) fn alto(left: &str, right: &str, word: &str) -> Option<Decision> {
    let visible = left.ends_with(is_wrap_hyphen);
    let stem = if visible { left.strip_suffix(is_wrap_hyphen)? } else { left };

    // SUBS_CONTENT describes the complete word. Compare it with both possible spellings at
    // this wrap, disregarding case and leaving any internal hyphens in the fragments.
    let left = ALTO_LEFT.find(stem.rsplit(' ').next()?)?.as_str();
    let right = ALTO_RIGHT.find(right)?.as_str();
    let key = lowercase_spelling(word);
    let evidence = format!("ALTO SUBS_CONTENT={word}");
    if key == lowercase_spelling(&format!("{left}{right}")) {
        return Some(if visible {
            hyphen("H_ALTO", "drop", false, evidence)
        } else {
            Decision::new("join", "H_ALTO", "retain", "space", false, evidence)
        });
    }
    (visible && key == lowercase_spelling(&format!("{left}-{right}")))
        .then(|| hyphen("H_ALTO", "retain", false, evidence))
}

pub(crate) fn visible(
    left: &str,
    right: &str,
    petals: &Petals,
    lexicon: &dyn Lexicon,
    support: &JoinEvidence,
) -> Option<Decision> {
    let mut before = left.chars().rev();
    let glyph = before.next()?;
    let previous = before.next();
    let next = right.chars().next();

    // A numeric range takes precedence over the general dash rule. Dashes elsewhere act as punctuation.
    if petals.has("H_NUMBER_RANGE")
        && matches!(glyph, '-' | '‐' | '‑' | '–')
        && previous.is_some_and(char::is_numeric)
        && next.is_some_and(char::is_numeric)
    {
        return Some(hyphen("H_NUMBER_RANGE", "retain", true, "Numerals flank a hyphen or en dash at the wrap."));
    }
    if is_dash(glyph) {
        return petals.has("H_DASH").then(|| hyphen("H_DASH", "space", true, "Dash at a physical line ending."));
    }

    // The comma in a suspended form such as pre-, peri-, and postoperative can start the next line.
    static LETTER_END: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"[\p{L}\p{M}][-‐‑]$").expect("letter and hyphen"));
    if petals.has("H_BEFORE_PUNCT")
        && next.is_some_and(|ch| matches!(ch, ',' | ';' | ':' | '.' | '!' | '?' | ')' | ']' | '}'))
        && LETTER_END.is_match(left.rsplit(' ').next()?)
    {
        return Some(hyphen("H_BEFORE_PUNCT", "retain", true, "Punctuation follows the wrap hyphen."));
    }
    let (Some((left, _)), Some(right)) = (trailing_fragment(left), leading_fragment(right)) else {
        return petals
            .has("H_NONLEXICAL")
            .then(|| hyphen("H_NONLEXICAL", "space", true, "Could not extract two alphabetic fragments."));
    };

    // Explicit discretionary and non-breaking glyphs settle the wrap before any spelling queries.
    let mut evidence = format!("left={left}; right={right}");
    if glyph == '\u{ad}' {
        return petals
            .has("H_SOFT")
            .then(|| hyphen("H_SOFT", "drop", false, format!("{evidence}; soft hyphen (U+00AD)")));
    }
    if glyph == '‑' {
        return petals
            .has("H_NONBREAKING")
            .then(|| hyphen("H_NONBREAKING", "retain", true, format!("{evidence}; non-breaking hyphen (U+2011)")));
    }

    // Query the fused spelling, the hyphenated spelling, and both fragments in that order. Keep
    // the printed glyphs for output and use ASCII hyphens in dictionary queries.
    let fused = format!("{left}{right}");
    let hyphenated = format!("{left}-{right}");
    let check_words = DICTIONARY_PETALS.iter().any(|id| petals.has(id));
    let mut known = [None; 4];
    let mut extra = Vec::new();
    if check_words {
        let candidates = [&fused[..], &hyphenated[..], left, right].map(|word| word.replace(['‐', '‑'], "-"));
        if lexicon.available() {
            known = candidates.each_ref().map(|word| lexicon.lookup(word));
        } else {
            support.note_missing_lexicon();
        }

        // A recognised compound may be assembled out of valid pieces. An explicitly unlisted
        // spelling is inconclusive evidence of the full form, even when both pieces are known.
        if petals.has("H_EXACT_ENTRY") && known[1] == Some(true) {
            let listed = lexicon.exact_hyphenated(&candidates[1]);
            extra.push(format!("hyphenated-entry={}", verdict(listed)));
            if listed == Some(false) {
                known[1] = None;
            }
        }

        // A second dialect can explain a disagreement without substituting its answer for the chosen dialect.
        if let Some(language) = lexicon.alternate_language().filter(|_| petals.has("H_DIALECTS")) {
            let other = candidates.each_ref().map(|word| lexicon.alternate(word));
            extra.push(format!("other-dialect({language})={}", other.map(verdict).join("/")));
            if (0..2).any(|i| other[i].zip(known[i]).is_some_and(|(other, primary)| other != primary)) {
                extra.push("dialects-disagree".to_owned());
            }
        }
    }

    let pattern = petals
        .has("H_PATTERN")
        .then(|| {
            support
                .patterns()
                .filter(|_| LETTERS.is_match(&fused))
                .map(|pattern| pattern.points(&fused).contains(&left.chars().count()))
        })
        .flatten();
    if petals.has("H_PATTERN") {
        extra.push(format!("pattern-break={}", verdict(pattern)));
    }

    // Some petals need only document attestation. Count intact uses without treating a fragment
    // elsewhere in the source as an independent example of its spelling.
    let attested = check_words || ATTESTATION_PETALS.iter().any(|id| petals.has(id));
    let counts = if attested {
        let counts = support.counts();
        [count(counts, &fused), count(counts, &hyphenated)]
    } else {
        [0, 0]
    };
    let (rule, choice, refinement) = lexical(left, right, known, counts, petals, pattern)?;
    let count_summary = if attested { format!("{}/{}", counts[0], counts[1]) } else { "NA/NA".to_owned() };
    let verdicts = known.map(verdict).join("/");
    evidence.push_str(&format!("; joined={fused}; hyphenated={hyphenated}"));
    evidence.push_str(&format!("; known(joined/hyphenated/left/right)={verdicts}; intact counts={count_summary}"));
    if let Some(refinement) = refinement {
        evidence.push_str(&format!("; petal={refinement}"));
    }
    for detail in extra {
        evidence.push_str("; ");
        evidence.push_str(&detail);
    }
    Some(hyphen(rule, choice, true, evidence))
}

type LexicalChoice = (&'static str, &'static str, Option<&'static str>);

fn lexical(
    left: &str,
    right: &str,
    known: [Option<bool>; 4],
    counts: [usize; 2],
    petals: &Petals,
    pattern: Option<bool>,
) -> Option<LexicalChoice> {
    let [joined, hyphenated, left_known, right_known] = known.map(|value| value == Some(true));
    let both_fragments = left_known && right_known;
    let [joined_count, hyphenated_count] = counts;
    let lower = lowercase_spelling(right);

    // Preserve the space in suspended compounds before weighing any competing complete spelling.
    if petals.has("H_SUSPENDED")
        && matches!(&lower[..], "and" | "or" | "to" | "but")
        && (left_known || left.chars().take(2).count() > 1)
    {
        return Some(("H_SUSPENDED", "space", None));
    }

    // Attestation supplies the most direct lexical evidence. When both forms are in use, the
    // ordinary choice keeps the hyphen, while the refinement can prefer a more frequent fused form.
    if petals.has("H_ATTESTED_JOIN") && joined_count > 0 && hyphenated_count == 0 {
        return Some(("H_ATTESTED_JOIN", "drop", None));
    }
    if petals.has("H_ATTESTED_HYPHEN") && hyphenated_count > 0 && joined_count == 0 {
        return Some(("H_ATTESTED_HYPHEN", "retain", None));
    }
    if petals.has("H_BOTH_ATTESTED") && joined_count > 0 && hyphenated_count > 0 {
        return Some(if petals.has("H_BOTH_ATTESTED_PREFER_JOINED") && joined_count > hyphenated_count {
            ("H_BOTH_ATTESTED", "drop", Some("H_BOTH_ATTESTED_PREFER_JOINED"))
        } else {
            ("H_BOTH_ATTESTED", "retain", None)
        });
    }

    // The first active rule with sufficient evidence wins. In particular, keep the capital
    // guard and fragment refinement at the same priority they have in the R implementation.
    let decided = [
        ("H_CAPITAL", CAPITAL.is_match(right), "retain"),
        ("H_JOIN_ONLY", joined && known[1] == Some(false), "drop"),
        ("H_JOIN_FRAGMENT", joined && !both_fragments, "drop"),
        ("H_BOTH_VALID", joined && hyphenated, "retain"),
        ("H_HYPHEN_VALID", hyphenated, "retain"),
    ]
    .into_iter()
    .find(|&(id, applies, _)| applies && petals.has(id));
    if let Some((id, _, choice)) = decided {
        return Some((id, choice, None));
    }
    if petals.has("H_JOIN_UNKNOWN_HYPHEN") && joined && known[1].is_none() {
        return Some(if petals.has("H_JOIN_UNKNOWN_HYPHEN_DROP") {
            ("H_JOIN_UNKNOWN_HYPHEN", "drop", Some("H_JOIN_UNKNOWN_HYPHEN_DROP"))
        } else {
            ("H_JOIN_UNKNOWN_HYPHEN", "retain", None)
        });
    }

    // Two accepted fragments can make a new compound. Pattern and suffix guesses require that
    // neither complete spelling was recognised, and are weaker than any of the lexical evidence.
    let unfamiliar = !joined && !hyphenated;
    let suffix = matches!(
        &lower[..],
        "ation"
            | "isation"
            | "ization"
            | "tion"
            | "sion"
            | "ment"
            | "ness"
            | "able"
            | "ible"
            | "ically"
            | "ology"
            | "graphy"
            | "ing"
            | "edly"
            | "ously"
            | "ity"
            | "ism"
            | "ist"
            | "ive"
            | "less"
            | "ful"
            | "ance"
            | "ence"
            | "ally"
            | "ly"
    );
    [
        ("H_COMPOUND", both_fragments, "retain"),
        ("H_PATTERN", unfamiliar && pattern == Some(true), "drop"),
        ("H_SUFFIX", unfamiliar && suffix, "drop"),
        ("H_UNKNOWN", true, "retain"),
    ]
    .into_iter()
    .find(|&(id, applies, _)| applies && petals.has(id))
    .map(|(id, _, choice)| (id, choice, None))
}

pub(crate) struct Hyphenation {
    patterns: HashMap<String, Vec<u8>>,
    longest: usize,
    left_min: usize,
    right_min: usize,
}

impl Hyphenation {
    pub(crate) fn parse(text: &str) -> Self {
        let mut result = Self { patterns: HashMap::new(), longest: 0, left_min: 2, right_min: 3 };
        let mut settings = [false; 2];
        for line in text.lines().skip(1).map(str::trim) {
            // The first row declares the encoding. Ordinary Liang pattern rows specify gap
            // weights. Directives, comments, and replacement patterns are handled or skipped here.
            let words: Vec<_> = line.split_whitespace().collect();
            // The reference recognises only unsigned ASCII decimals in these settings.
            if let &[name, value] = words.as_slice()
                && value.bytes().all(|ch| ch.is_ascii_digit())
                && let Ok(value) = value.parse::<usize>()
            {
                match name {
                    "LEFTHYPHENMIN" if !settings[0] => {
                        result.left_min = value;
                        settings[0] = true;
                    }
                    "RIGHTHYPHENMIN" if !settings[1] => {
                        result.right_min = value;
                        settings[1] = true;
                    }
                    _ => {}
                }
            }
            if line.is_empty()
                || line.starts_with('%')
                || line.contains('/')
                || line.bytes().take_while(u8::is_ascii_uppercase).count() >= 3
            {
                continue;
            }

            // In hen5at, the 5 weights the gap after n. Each key gets a gap before its first
            // letter and one after each letter, with zero weights where no digit was supplied.
            let mut key = String::new();
            let mut weights = vec![0];
            for ch in line.chars() {
                if ch.is_ascii_digit() {
                    *weights.last_mut().expect("leading gap") = ch as u8 - b'0';
                } else {
                    key.push(ch);
                    weights.push(0);
                }
            }
            result.longest = result.longest.max(weights.len() - 1);
            result.patterns.insert(key, weights);
        }
        result
    }

    fn points(&self, word: &str) -> Vec<usize> {
        let lower = lowercase_spelling(word);
        let size = lower.chars().count();
        let padded = format!(".{lower}.");
        let chars: Vec<_> = padded.char_indices().map(|(i, _)| i).chain(std::iter::once(padded.len())).collect();
        let mut weights = vec![0_u8; chars.len()];

        // Dots anchor patterns at the word edges. Align matching patterns at each character
        // position and let the largest weight decide whether a gap admits a break.
        for start in 0..chars.len() - 1 {
            for end in start + 1..=(start + self.longest).min(chars.len() - 1) {
                if let Some(found) = self.patterns.get(&padded[chars[start]..chars[end]]) {
                    for (at, &weight) in found.iter().enumerate() {
                        weights[start + at] = weights[start + at].max(weight);
                    }
                }
            }
        }
        (1..size).filter(|&at| weights[at + 1] % 2 == 1 && at >= self.left_min && size - at >= self.right_min).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::{Hyphenation, trailing_fragment};

    #[test]
    fn liang_weights_and_minimum_fragment_lengths_set_the_break_points() {
        let source = "UTF-8\nLEFTHYPHENMIN 2\nRIGHTHYPHENMIN 3\n% comment\nhy3ph\nhe2n\nhena4\nhen5at\n1na/n=n,1,1";
        let mut patterns = Hyphenation::parse(source);
        assert_eq!(patterns.patterns["henat"], [0, 0, 0, 5, 0, 0]);
        assert_eq!(patterns.longest, 5);
        assert_eq!(patterns.points("Hyphenation"), [2, 6]);
        assert!(patterns.points("a").is_empty());
        patterns.right_min = 6;
        assert_eq!(patterns.points("hyphenation"), [2]);
    }

    #[test]
    fn liang_patterns_use_simple_case_and_unsigned_minimum_lengths() {
        // A signed minimum is ignored, and the next valid directive takes effect.
        let source = "UTF-8\nLEFTHYPHENMIN +2\nLEFTHYPHENMIN 1\nRIGHTHYPHENMIN 1\nα1σ";
        let patterns = Hyphenation::parse(source);
        assert_eq!(patterns.left_min, 1);
        assert_eq!(patterns.points("ΑΣ"), [1]);
    }

    #[test]
    fn left_fragment_preserves_internal_hyphens_and_source_bytes() {
        assert_eq!(trailing_fragment("rosé co-oper‐"), Some(("co-oper", 6)));
        assert_eq!(trailing_fragment("rosé:co’oper-"), Some(("co’oper", 6)));
    }
}
