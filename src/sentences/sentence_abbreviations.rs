//! Abbreviation classes and the full-stop rules that use them.
//!
//! `Abbreviations` holds the editable title, reference, connective, and flexible classes with their English defaults.
//! `period` decides whether a full stop after a word ends a sentence, and `inside_known` detects a stop inside a known
//! multi-part form; both serve `sentences::segment`.

use std::sync::LazyLock;

use regex::Regex;

use super::{
    Context,
    sentence_tokens::{classify, horizontal},
};
use crate::Petals;
use crate::case::{lowercase_char, lowercase_spelling};

const MONTHS: &[&str] = &["jan", "feb", "mar", "apr", "jun", "jul", "aug", "sep", "sept", "oct", "nov", "dec"];

/// Editable abbreviation classes. Give each form in lowercase, without its final full stop.
#[derive(Clone, Debug)]
pub struct Abbreviations {
    pub title: Vec<String>,
    pub reference: Vec<String>,
    pub connective: Vec<String>,
    pub flexible: Vec<String>,
}

impl Default for Abbreviations {
    fn default() -> Self {
        fn words(s: &str) -> Vec<String> {
            s.split_ascii_whitespace().map(str::to_owned).collect()
        }

        let mut flexible =
            words("etc inc ltd corp co assn dept univ ave blvd rd misc est a.m p.m u.s u.k u.s.a ph.d m.d b.c a.d");
        flexible.extend(MONTHS.iter().map(|&s| s.to_owned()));
        flexible.extend(words("mon tue wed thu fri sat sun in ft oz lb lbs min hr hrs cm mm km m s sq cu"));
        let mut connective = words("e.g i.e viz cf vs v sc");
        connective.push("et al".to_owned());
        connective.extend(words("al ca approx"));
        Self {
            title: words(
                "mr mrs ms mx dr prof rev hon sr jr st gen col lt sgt capt rep sen gov pres fr br messrs mme mlle",
            ),
            reference: words(concat!(
                "fig figs eq eqs no nos vol vols pp p ch chap sec secs art arts ref refs ",
                "tab ex app para pt pts line l ll",
            )),
            connective,
            flexible,
        }
    }
}

impl Abbreviations {
    pub(super) fn contains(forms: &[String], word: &str) -> bool {
        forms.iter().any(|form| form == word)
    }
}

pub(super) fn inside_known(c: &Context<'_>, abbreviations: &Abbreviations) -> bool {
    if c.word.is_empty() {
        return false;
    }
    let prefix = format!("{}.", lowercase_spelling(c.word));
    // Compare just the required prefix of the right context. Copying that whole suffix for every dot
    // in a paragraph would undo the benefit of scanning token boundaries only once.
    [&abbreviations.title, &abbreviations.reference, &abbreviations.connective, &abbreviations.flexible]
        .into_iter()
        .flatten()
        .filter_map(|form| form.strip_prefix(&prefix))
        .any(|suffix| {
            let mut right = c.tail.chars();
            suffix.chars().all(|ch| right.next().is_some_and(|seen| lowercase_char(seen) == ch))
                && right.next() == Some('.')
        })
}

fn date_after(tail: &str) -> bool {
    // The date regex in R requires horizontal whitespace, a whole decimal day or a four-digit year,
    // and a token boundary. In particular, 3.14 and 1,000 are numbers rather than dates in this context.
    let tail_clean = tail.trim_start_matches(horizontal);
    if tail_clean.len() == tail.len() {
        return false;
    }
    let n = tail_clean.bytes().take_while(|b| b.is_ascii_digit()).count();
    let mut rest = &tail_clean[n..];
    if (1..=2).contains(&n) {
        let day = tail_clean[..n].parse::<u8>().unwrap_or(0);
        if !(1..=31).contains(&day) {
            return false;
        }
        static ORDINAL: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)^(?:st|nd|rd|th)").unwrap());
        if let Some(hit) = ORDINAL.find(rest) {
            rest = &rest[hit.end()..];
        }
    } else if n != 4 || tail_clean.starts_with('0') {
        return false;
    }
    let mut follower = rest.chars();
    match follower.next() {
        Some(ch) if classify(ch).word || ch == '_' => false,
        Some('.' | ',') => !follower.next().is_some_and(|ch| ch.is_ascii_digit()),
        _ => true,
    }
}

fn day_before(c: &Context<'_>) -> bool {
    static DAY: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?i)(?:0?[1-9]|[12][0-9]|3[01])(?:st|nd|rd|th)?$").unwrap());
    let preceding = &c.before[..c.before.len() - c.word.len()];
    let trimmed = preceding.trim_end_matches(horizontal);
    if trimmed.len() == preceding.len() {
        return false;
    }
    let last = trimmed.rsplit(horizontal).next().unwrap_or("");
    DAY.find(last).is_some_and(|at| {
        !last[..at.start()].chars().next_back().is_some_and(|ch| classify(ch).word || matches!(ch, '.' | '_'))
    })
}

fn scientific_formula(c: &Context<'_>, word: &str) -> bool {
    if word == "n" {
        static FOLLOWING: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)^sp\.").unwrap());
        return FOLLOWING.is_match(c.after);
    }
    if word != "sp" || !c.lower {
        return false;
    }
    let preceding = &c.before[..c.before.len() - c.word.len()];
    let trimmed = preceding.trim_end_matches(horizontal);
    if trimmed.len() == preceding.len() {
        return false;
    }
    // Test the same immediate, case-insensitive n. sp. suffix, with no preceding word character.
    let Some(prefix) = trimmed.strip_suffix("n.").or_else(|| trimmed.strip_suffix("N.")) else {
        return false;
    };
    !prefix.chars().next_back().is_some_and(|ch| classify(ch).word)
}

fn attained_degree(c: &Context<'_>) -> bool {
    static VERB: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)(?-u:\b)(?:earned|held|holds|received|obtained|completed|awarded)$").unwrap()
    });
    static LETTERS_AND_DOTS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[\p{L}.]+$").unwrap());
    static DETERMINER: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)^(?:an?|his|her|their)$").unwrap());

    // Read only the immediate tokens. The final token permits leading or repeated dots because OCR
    // can attach marks to a degree, while the actual abbreviation class still requires Ph.D or M.D.
    let mut words = c.before.rsplit(horizontal).filter(|s| !s.is_empty());
    if !words.next().is_some_and(|word| LETTERS_AND_DOTS.is_match(word)) {
        return false;
    }
    let current = words.next().unwrap_or("");
    let verb = if DETERMINER.is_match(current) { words.next().unwrap_or("") } else { current };
    VERB.is_match(verb)
}

pub(super) struct Abbreviation {
    pub rule: &'static str,
    pub keep: bool,
    pub chk12: bool,
    pub petal: Option<&'static str>,
}

pub(super) fn period(
    c: &Context<'_>,
    a: &Abbreviations,
    petals: &Petals,
    initial: bool,
    dotted: bool,
) -> Option<Abbreviation> {
    let word = lowercase_spelling(c.word);
    let result = |rule, keep| Some(Abbreviation { rule, keep, chk12: true, petal: None });

    // Strong abbreviation classes run first. A title can follow a missing space, and an inferred
    // orthographic starter such as Rose does not by itself warrant splitting before a person's name.
    if petals.has("S_TITLE")
        && (Abbreviations::contains(&a.title, &word)
            || Abbreviations::contains(&a.title, word.rsplit('.').next().unwrap_or("")))
    {
        return result("S_TITLE", !c.starter || c.ortho_starter || matches!(c.next_word, "I" | "A"));
    }
    if petals.has("S_REFERENCE") && Abbreviations::contains(&a.reference, &word) {
        return result("S_REFERENCE", !c.starter);
    }
    if petals.has("S_CONNECTIVE") && Abbreviations::contains(&a.connective, &word) {
        return result("S_CONNECTIVE", !c.starter || !matches!(word.as_str(), "al" | "vs" | "v"));
    }
    if petals.has("S_SCIENTIFIC_ABBREVIATION") && scientific_formula(c, &word) {
        return result("S_SCIENTIFIC_ABBREVIATION", true);
    }

    // An English month can be a name as well as a date. An attested date stays together, while a
    // date-incompatible follower or a known starter can turn the same full stop into a boundary.
    let flexible = Abbreviations::contains(&a.flexible, &word);
    if petals.has("S_MONTH") && flexible && MONTHS.contains(&word.as_str()) && (c.number || c.upper) {
        let date = !c.closer && c.number && date_after(c.tail);
        let clear = c.starter || c.closer || c.number;
        let weak = !date && !clear && petals.has("S_MONTH_BEFORE_CAPITAL") && !day_before(c);
        return Some(Abbreviation {
            rule: "S_MONTH",
            keep: date || !(clear || weak),
            chk12: true,
            petal: weak.then_some("S_MONTH_BEFORE_CAPITAL"),
        });
    }
    if petals.has("S_DEGREE_END")
        && flexible
        && c.upper
        && !c.starter
        && !c.closer
        && matches!(word.as_str(), "ph.d" | "m.d")
        && attained_degree(c)
    {
        return result("S_DEGREE_END", false);
    }

    // Ordinary initials, acronyms and flexible abbreviations share the final starter and closer test.
    let flexible = petals.has("S_ABBREVIATION") && flexible;
    let rule = if petals.has("S_INITIAL") && initial {
        "S_INITIAL"
    } else if petals.has("S_DOTTED") && dotted {
        "S_DOTTED"
    } else if flexible {
        "S_ABBREVIATION"
    } else {
        return None;
    };
    Some(Abbreviation { rule, keep: !(c.starter || (c.closer && c.upper)), chk12: flexible, petal: None })
}
