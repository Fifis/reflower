//! Sentence evidence and the segmentation of each joined paragraph.
//!
//! `evidence` collects document-wide observations before segmentation: typewriter double spacing, the usual
//! capitalisation of words, and the extent of reference lists. `segment` then decides each candidate terminal in a
//! `Joined` text with the ordered `S_` rules, consulting abbreviation classes, protected spans, and list or
//! bibliography structure, and records each split or keep in the audit. Submodules: `sentence_tokens` (character
//! classes and candidates), `sentence_abbreviations` (abbreviation classes), `expanded` (extended structure), and
//! `learn` (abbreviation suggestions).

mod expanded;
mod learn;
mod sentence_abbreviations;
mod sentence_tokens;

use std::{collections::HashSet, sync::LazyLock};

use regex::Regex;

pub use learn::{AbbreviationCandidate, learn_abbreviations};
pub use sentence_abbreviations::Abbreviations;

use crate::case::lowercase_spelling;
use crate::{Audit, Boundaries, Decision, Joined, Line, Options, Petals, Source};
use expanded::Expanded;
use sentence_tokens::{Run, Text, ends_with_terminal, horizontal, opener, terminal};

const STARTERS: &[&str] = &[
    "I",
    "He",
    "She",
    "It",
    "We",
    "They",
    "You",
    "The",
    "This",
    "That",
    "These",
    "Those",
    "There",
    "Here",
    "Then",
    "However",
    "Nevertheless",
    "But",
    "And",
    "Moreover",
    "Therefore",
    "Thus",
    "Meanwhile",
    "Although",
    "When",
    "After",
    "Before",
    "If",
    "For",
    "In",
    "On",
    "At",
    "As",
    "A",
    "An",
    "What",
    "Who",
    "Why",
    "How",
    "Next",
    "Instead",
    "Finally",
];
const ORTHOGRAPHIC_RULES: &[&str] = &[
    "S_INITIAL",
    "S_DOTTED",
    "S_ABBREVIATION",
    "S_REFERENCE",
    "S_CONNECTIVE",
    "S_MONTH",
    "S_ELLIPSIS",
    "S_NUMBER_OR_LIST",
    "S_DIALOGUE_TAG",
];

#[derive(Default)]
struct Orthography {
    lower: HashSet<String>,
    upper_mid: HashSet<String>,
}

pub(crate) struct SentenceEvidence {
    pub(crate) double_space: bool,
    orthography: Option<Orthography>,
    references: HashSet<usize>,
}

pub(crate) fn evidence(lines: &[Line], groups: &[Vec<usize>], petals: &Petals) -> SentenceEvidence {
    // Count original interior gaps of at least two horizontal spaces. Justified text also has wide gaps,
    // but in the typewriter convention they cluster immediately after punctuation and any closing marks.
    static WIDE_GAP: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"[\t \u{a0}\u{1680}\u{180e}\u{2000}-\u{200a}\u{202f}\u{205f}\u{3000}]{2,}").unwrap()
    });
    let mut runs = 0;
    let mut after_punctuation = 0;
    let visible = |ch: char| !matches!(ch, ' ' | '\t' | '\r' | '\n' | '\x0b' | '\x0c');
    for line in lines.iter().filter(|line| line.literal.is_none() && !line.removed) {
        for gap in WIDE_GAP.find_iter(&line.raw) {
            let left = &line.raw[..gap.start()];
            let right = &line.raw[gap.end()..];
            let spaces = gap.as_str();

            // R uses Unicode horizontal spacing with ASCII \S, so a non-breaking space can also
            // satisfy the adjacent-character check. Shorten the gap if an outer edge fails that check.
            let (mut start, mut end) = (0, spaces.len());
            if !left.chars().next_back().is_some_and(visible) {
                let Some((i, ch)) = spaces.char_indices().find(|&(_, ch)| visible(ch)) else { continue };
                start = i + ch.len_utf8();
            }
            if !right.chars().next().is_some_and(visible) {
                let Some((i, _)) = spaces.char_indices().rfind(|&(_, ch)| visible(ch)) else { continue };
                end = i;
            }
            if spaces.get(start..end).is_some_and(|run| run.chars().nth(1).is_some()) {
                runs += 1;
                after_punctuation += usize::from(start == 0 && ends_with_terminal(left));
            }
        }
    }

    // Learn case from the grouped but unrepaired paragraphs. A word qualifies as a prospective starter
    // when it occurs in lowercase and has never been observed capitalised in a sentence's interior.
    let orthography = petals.has("S_ORTHOGRAPHIC").then(|| {
        static BEGIN_WORD: LazyLock<Regex> = LazyLock::new(|| {
            // Skip opening quotes and brackets before matching letters, combining marks, and apostrophes.
            Regex::new(r#"^["'“‘(\[{]*([\p{L}\p{M}]+(?:['’][\p{L}\p{M}]+)*)"#).unwrap()
        });
        let mut observed = Orthography::default();
        for group in groups {
            let mut begin = true;
            let prose = group.iter().map(|&i| &lines[i]).filter(|line| line.literal.is_none() && !line.removed);
            for token in prose.flat_map(|line| line.text.split(horizontal)).filter(|s| !s.is_empty()) {
                if let Some(word) = BEGIN_WORD.captures(token).and_then(|caps| caps.get(1)) {
                    let word = word.as_str();
                    let class = sentence_tokens::classify(word.chars().next().unwrap());
                    if class.lower {
                        observed.lower.insert(lowercase_spelling(word));
                    } else if class.upper && !begin {
                        observed.upper_mid.insert(lowercase_spelling(word));
                    }
                }
                begin = ends_with_terminal(token);
            }
        }
        observed
    });

    // A reference heading can occupy a separate paragraph. Carry its scope across blank lines until
    // an unrelated heading, and mark only plausible entry lines within that scope.
    let mut references = HashSet::new();
    if petals.has("S_BIBLIOGRAPHY") {
        let mut in_references = false;
        for (i, line) in lines.iter().enumerate().filter(|(_, line)| line.literal.is_none() && !line.removed) {
            if expanded::reference_heading(&line.text) {
                in_references = true;
            } else if in_references && expanded::reference_entry(&line.text) {
                references.insert(i + 1);
            } else if line.heading {
                in_references = false;
            }
        }
    }
    SentenceEvidence {
        double_space: after_punctuation >= 2 && 5 * after_punctuation >= 4 * runs,
        orthography,
        references,
    }
}

struct Context<'a> {
    word: &'a str,
    word_len: usize,
    next_word: &'a str,
    punct: &'a str,
    before: &'a str,
    tail: &'a str,
    after: &'a str,
    starter: bool,
    ortho_starter: bool,
    upper: bool,
    lower: bool,
    number: bool,
    closer: bool,
    quote_closer: bool,
    preceding: Option<char>,
    gap: usize,
    new_physical: bool,
    double_space: bool,
    list_label: bool,
    equation_end: bool,
}

static NUMERIC: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\p{N}+(?:\.\p{N}+)*$").unwrap());

fn context<'a>(
    text: &Text<'a>,
    map: &[Option<Source>],
    c: Run,
    observed: &SentenceEvidence,
    petals: &Petals,
    expanded: &Expanded,
) -> Context<'a> {
    let size = text.chars.len();
    let gap = text.chars[c.end..].iter().take_while(|&&ch| horizontal(ch)).count();
    let following = c.end + gap;

    // The audit retains the gap before skipping opening quotes and brackets. The next word and its
    // letter case are read after those opening marks, possibly on a different physical line.
    let next_pos = following + text.chars[following..].iter().take_while(|&&ch| horizontal(ch) || opener(ch)).count();
    let next_end = next_pos + text.classes[next_pos..].iter().take_while(|class| class.word).count();
    let next_word = text.slice(next_pos, next_end);
    let next = text.class(next_pos);
    let recognised = STARTERS.contains(&next_word);
    let ortho_starter = !recognised
        && next.upper
        && observed.orthography.as_ref().is_some_and(|orthography| {
            let key = lowercase_spelling(next_word);
            orthography.lower.contains(&key) && !orthography.upper_mid.contains(&key)
        });
    let punct = text.slice(c.pos, c.punct_end);
    let start = text.word_start(c.pos);
    let word = text.slice(start, c.pos);

    // Spaces inserted at physical joins have no source location. The map also distinguishes a
    // line-leading list number from one that happens to end a sentence in the middle of prose.
    let source = |at| map.get(at).copied().flatten();
    let new_physical = matches!((source(c.pos), source(next_pos)), (Some(a), Some(b)) if a.line != b.line);
    let double_space = petals.has("S_DOUBLE_SPACE")
        && observed.double_space
        && gap > 0
        && matches!((source(c.end - 1), source(following)), (Some(a), Some(b))
                    if a.line == b.line && b.column.saturating_sub(a.column) > 2);
    let list_label = petals.has("S_LIST_LABEL")
        && punct == "."
        && gap > 0
        && !c.closer
        && (next.upper || next.lower)
        && NUMERIC.is_match(word)
        && source(c.pos).is_some_and(|p| {
            source(start).is_some_and(|s| s.line == p.line)
                && (start == 0 || !source(start - 1).is_some_and(|s| s.line == p.line))
        });
    Context {
        word,
        word_len: c.pos - start,
        next_word,
        punct,
        before: text.slice(0, c.pos),
        tail: text.slice(c.end, size),
        after: text.slice(next_pos, size),
        starter: recognised || ortho_starter,
        ortho_starter,
        upper: next.upper,
        lower: next.lower,
        number: next.number || (text.chars.get(next_pos) == Some(&'.') && text.class(next_pos + 1).number),
        closer: c.closer,
        quote_closer: c.quote_closer,
        preceding: c.pos.checked_sub(1).map(|i| text.chars[i]),
        gap,
        new_physical,
        double_space,
        list_label,
        equation_end: expanded.ends_equation(c.pos),
    }
}

fn dialogue(c: &Context<'_>) -> bool {
    static TAG: LazyLock<Regex> = LazyLock::new(|| {
        // A reporting verb may stand alone or follow a personal pronoun or a capitalised name.
        Regex::new(concat!(
            r"^(?:(?:he|she|they|I|we|you|\p{Lu}[\p{L}\p{M}]+) +)?",
            r"(?:said|asked|replied|answered|cried|shouted|whispered|exclaimed|added|continued|",
            r"murmured|thought|wrote|remarked)(?-u:\b)",
        ))
        .unwrap()
    });
    c.quote_closer && (!c.starter || c.next_word == "I") && TAG.is_match(c.after)
}

fn ellipsis(punctuation: &str) -> bool {
    // The candidate retains the original spacing for the audit. Here, spaced dots and an ordinary
    // ellipsis count alike. Mixed punctuation such as an ellipsis followed by a question mark does not.
    let mut marks = punctuation.chars().filter(|&ch| !horizontal(ch));
    match marks.next() {
        Some('.') => marks.next() == Some('.') && marks.all(|ch| ch == '.'),
        Some('…') => marks.all(|ch| ch == '…'),
        _ => false,
    }
}

struct Choice {
    rule: &'static str,
    split: bool,
    ambiguous: bool,
    petal: Option<&'static str>,
}

impl Choice {
    fn new(rule: &'static str, split: bool, ambiguous: bool) -> Self {
        Self { rule, split, ambiguous, petal: None }
    }

    fn keep(rule: &'static str) -> Self {
        Self::new(rule, false, true)
    }

    fn weak(rule: &'static str, petal: &'static str, split: bool) -> Self {
        Self { rule, split, ambiguous: true, petal: split.then_some(petal) }
    }
}

fn choose(c: &Context<'_>, run: Run, abbreviations: &Abbreviations, petals: &Petals) -> Option<(Choice, bool)> {
    static INITIAL: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\p{Lu}$").unwrap());
    static DOTTED: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^(?:\p{L}\.)+\p{L}$").unwrap());
    static CAPITAL_END: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\p{Lu}{2}$").unwrap());
    let single = c.punct == ".";
    let no_gap = c.gap == 0 && !c.closer;
    let can_start = c.upper || c.number;
    let capital_end = CAPITAL_END.is_match(c.word);
    let initial = single && INITIAL.is_match(c.word);
    let dotted = single && DOTTED.is_match(c.word);
    let ellipsis = ellipsis(c.punct);
    let abbrev = if single { sentence_abbreviations::period(c, abbreviations, petals, initial, dotted) } else { None };
    let following = c.tail.chars().next();
    let following_class = following.map(sentence_tokens::classify).unwrap_or_default();

    // Protect tokens first, then immediate neighbours of punctuation. The decimal rule also admits
    // a leading fraction next to brackets, signs, or an equals sign.
    let choice = if let Some(rule) = run.protected_rule {
        Choice::keep(rule)
    } else if petals.has("S_DECIMAL")
        && single
        && !c.closer
        && following_class.number
        && c.preceding.is_none_or(|ch| {
            sentence_tokens::classify(ch).number
                || horizontal(ch)
                || matches!(ch, '(' | '[' | '{' | '=' | '+' | '-' | '−')
        })
    {
        Choice::new("S_DECIMAL", false, false)
    } else if petals.has("S_FOLLOWING_PUNCT")
        && following.is_some_and(|ch| matches!(ch, ',' | ';' | ':') || (c.closer && terminal(ch)))
    {
        Choice::keep("S_FOLLOWING_PUNCT")
    } else if petals.has("S_SEPARATED_CLOSER")
        && c.gap > 0
        && c.tail.trim_start_matches(horizontal).starts_with([')', ']', '}'])
    {
        Choice::keep("S_SEPARATED_CLOSER")
    } else if petals.has("S_DOTTED_INITIAL") && single && no_gap && (initial || dotted) && following_class.upper {
        Choice::keep("S_DOTTED_INITIAL")
    } else if petals.has("S_ABBREVIATION_INTERNAL")
        && single
        && no_gap
        && sentence_abbreviations::inside_known(c, abbreviations)
    {
        Choice::keep("S_ABBREVIATION_INTERNAL")
    } else if petals.has("S_EMBEDDED_DOT")
        && single
        && no_gap
        && (following_class.lower || following_class.number || following.is_some_and(|ch| ":/@_-".contains(ch)))
    {
        Choice::new("S_EMBEDDED_DOT", false, following_class.lower)
    } else if petals.has("S_PROPER_NAME") && single && expanded::proper_name(c) {
        Choice::keep("S_PROPER_NAME")
    } else if c.equation_end && single && c.gap > 0 && c.upper && !c.closer {
        // A one-letter operand at the end of a complete equation is unlikely to be a person's initial.
        Choice::new("S_TECHNICAL", true, true)

    // Reliable source spacing is considered before dialogue, ellipses, abbreviations, and list labels.
    // In a conflict it still splits, with an ambiguity warning when an abbreviation or poor follower is present.
    } else if c.double_space {
        Choice::new("S_DOUBLE_SPACE", true, abbrev.is_some() || !can_start)
    } else if petals.has("S_DIALOGUE_TAG") && dialogue(c) {
        Choice::keep("S_DIALOGUE_TAG")
    } else if petals.has("S_ELLIPSIS") && ellipsis {
        if c.starter {
            Choice::new("S_ELLIPSIS", true, true)
        } else {
            Choice::weak("S_ELLIPSIS", "S_ELLIPSIS_BEFORE_CAPITAL", c.upper && petals.has("S_ELLIPSIS_BEFORE_CAPITAL"))
        }

    // Apply the first applicable abbreviation class, then distinguish leading outline labels from ordinary numbers.
    } else if let Some(a) = &abbrev {
        Choice { rule: a.rule, split: can_start && !a.keep, ambiguous: true, petal: a.petal }
    } else if c.list_label {
        Choice::keep("S_LIST_LABEL")
    } else if petals.has("S_NUMBER_OR_LIST") && single && NUMERIC.is_match(c.word) {
        if c.upper || c.starter {
            Choice::new("S_NUMBER_OR_LIST", true, true)
        } else {
            Choice::weak("S_NUMBER_OR_LIST", "S_NUMBER_OR_LIST_WEAK", !c.lower && petals.has("S_NUMBER_OR_LIST_WEAK"))
        }

    // The OCR refinements are weaker than the preceding protections. Finally consider emphatic punctuation,
    // then ordinary full stops with their ambiguity categories, in the same order as the R cascade.
    } else if petals.has("S_LOWERCASE") && single && c.lower {
        let weak = petals.has("S_LOWERCASE_AT_WRAP") && (c.new_physical || c.next_word == "i");
        Choice::weak("S_LOWERCASE", "S_LOWERCASE_AT_WRAP", weak)
    } else if petals.has("S_MISSING_SPACE") && c.gap == 0 {
        if single {
            let weak = c.upper && petals.has("S_MISSING_SPACE_BEFORE_CAPITAL");
            Choice::weak("S_MISSING_SPACE", "S_MISSING_SPACE_BEFORE_CAPITAL", weak)
        } else {
            Choice::new("S_MISSING_SPACE", true, true)
        }
    } else if petals.has("S_EXCLAMATION_QUESTION") && !single && !ellipsis {
        Choice::new("S_EXCLAMATION_QUESTION", true, !c.upper || c.closer)
    } else if single {
        if let Some(rule) = [
            ("S_CAPITAL_END", capital_end),
            ("S_NEXT_NUMBER", c.number),
            ("S_CLOSING_MARK", c.closer),
            ("S_SHORT_WORD", c.upper && (1..=3).contains(&c.word_len)),
        ]
        .into_iter()
        .find_map(|(id, applies)| (applies && petals.has(id)).then_some(id))
        {
            Choice::new(rule, can_start, true)
        } else if petals.has("S_DEFAULT") && c.upper {
            Choice::new("S_DEFAULT", true, false)
        } else if petals.has("S_NEXT_NOT_CAPITAL") && !can_start {
            Choice::keep("S_NEXT_NOT_CAPITAL")
        } else {
            return None;
        }
    } else {
        return None;
    };
    Some((choice, abbrev.is_some_and(|a| a.chk12)))
}

fn truth(value: bool) -> &'static str {
    if value { "TRUE" } else { "FALSE" }
}

fn control_decision(rule: &'static str) -> Option<(Decision, bool)> {
    let (choice, alternative, ambiguous, evidence) = match rule {
        "S_FORMAT_MATH" => ("keep", "split", false, "Punctuation inside inline mathematics"),
        "S_TEX_SPACE" => ("keep", "split", false, "TeX marks the following gap as ordinary interword space"),
        "S_TEX_STOP" => ("split", "keep", false, "TeX explicitly marks the full stop as sentence-ending"),
        "S_OCR_STOP" => ("keep", "split", true, "Isolated full stop resembles an OCR artefact"),
        _ => return None,
    };
    Some((Decision::new("sentence", rule, choice, alternative, ambiguous, evidence), ambiguous))
}

fn decision(c: &Context<'_>, run: Run, abbreviations: &Abbreviations, petals: &Petals) -> Option<(Decision, bool)> {
    let (mut choice, abbreviation_chk12) = choose(c, run, abbreviations, petals)?;

    // These typographical flags can make a result ambiguous regardless of the winning rule.
    let visible_gap = run.protected_rule.is_none() && c.gap > 0;
    let chk12 = petals.has("S_CHKTEX_12")
        && visible_gap
        && c.punct == "."
        && (abbreviation_chk12
            || (c.lower
                && !c.preceding.is_some_and(|ch| sentence_tokens::classify(ch).upper || matches!(ch, '@' | '.'))));
    let mut letters = c.word.chars().rev().map(sentence_tokens::classify);
    let upper_end = letters.next().is_some_and(|class| class.upper);
    let chk13 = petals.has("S_CHKTEX_13")
        && visible_gap
        && upper_end
        && (c.punct != "." || letters.next().is_some_and(|class| class.upper));

    // Grouping is a veto after selection. A parenthesis takes precedence over a quotation if both
    // enclose the candidate. A quote-group veto also leaves a review marker at the putative split.
    let parenthetical = petals.has("S_PARENTHETICAL") && run.bracket_inside && choice.split;
    let review = petals.has("S_QUOTE_GROUP") && !parenthetical && run.quote_inside && choice.split;
    if parenthetical || review {
        choice.rule = if parenthetical { "S_PARENTHETICAL" } else { "S_QUOTE_GROUP" };
        choice.split = false;
    }

    // Report the winning petal, plus any weaker refinement and other evidence it actually used.
    let orthographic = c.ortho_starter && ORTHOGRAPHIC_RULES.contains(&choice.rule);
    let mut evidence = format!(
        "prev={}; next={}; punct={}; starter={}; capital={}; number={}; closer={}; gap={}; new.physical={}",
        c.word,
        c.next_word,
        c.punct,
        truth(c.starter),
        truth(c.upper),
        truth(c.number),
        truth(c.closer),
        c.gap,
        truth(c.new_physical),
    );
    if let Some(petal) = choice.petal {
        evidence.push_str("; petal=");
        evidence.push_str(petal);
    }
    for (flag, label) in [
        (orthographic, "; petal=S_ORTHOGRAPHIC"),
        (chk12, "; CHK12-like"),
        (chk13, "; CHK13-like"),
        (parenthetical, "; inside-brackets"),
        (review, "; inside-quote"),
    ] {
        if flag {
            evidence.push_str(label);
        }
    }
    let ambiguous =
        choice.ambiguous || choice.petal.is_some() || orthographic || chk12 || chk13 || parenthetical || review;
    let (action, alternative) = if choice.split { ("split", "keep") } else { ("keep", "split") };
    Some((Decision::new("sentence", choice.rule, action, alternative, ambiguous, evidence), review))
}

pub(crate) fn segment(
    joined: &Joined,
    options: &Options,
    petals: &Petals,
    observed: &SentenceEvidence,
    audit: &mut Audit,
    paragraph: usize,
) -> Result<Boundaries, String> {
    let text = Text::new(&joined.text);
    let size = text.chars.len();
    let mut ends = joined.layout_ends.clone();
    let mut review = Vec::new();
    if size == 0 {
        return Ok(Boundaries { ends, review });
    }
    let source =
        |at: usize| joined.map[at].ok_or_else(|| format!("No source location for sentence character {}", at + 1));

    // Reserve terminal punctuation for the required paragraph ending. Earlier candidates may split or stay
    // joined, and a user override of that decision is resolved by the audit before rendering.
    let mut terminal = None;
    if petals.has_discretionary_sentences() {
        let expanded = Expanded::new(&text, &joined.map, petals, &observed.references);
        for start in &expanded.starts {
            // Separate marked items at the original first character, keeping the preceding spacer out of the break.
            let end = text.chars[..start.at].iter().rposition(|&ch| !horizontal(ch)).map_or(0, |at| at + 1);
            let context = text.slice(start.at, (start.at + 70).min(size)).to_owned();
            let split = Decision::new("sentence", start.rule, "split", "keep", false, start.evidence);
            if audit.record(paragraph, source(start.at)?, split, context)? == "split" {
                ends.push(end);
            }
        }
        for run in sentence_tokens::candidates(&text, petals) {
            if run.end == size {
                terminal = Some(run.pos);
                continue;
            }
            // Explicit format and OCR hints outrank the contextual inference. Existing token protection
            // still takes priority over the new heuristic scopes for dates, equations, and bibliography.
            let explicit = joined
                .protected_punctuation
                .binary_search_by_key(&run.pos, |&(at, _)| at)
                .ok()
                .and_then(|i| control_decision(joined.protected_punctuation[i].1));
            let protected = (run.protected_rule.is_none())
                .then(|| expanded.protection(run.pos))
                .flatten()
                .map(|(rule, evidence)| (Decision::new("sentence", rule, "keep", "split", false, evidence), false));
            let resolved = explicit.or(protected).or_else(|| {
                let candidate = context(&text, &joined.map, run, observed, petals, &expanded);
                decision(&candidate, run, &options.abbreviations, petals)
            });
            if let Some((decision, needs_review)) = resolved {
                if needs_review {
                    review.push(run.end);
                }
                let context = text.slice(run.pos.saturating_sub(70), (run.end + 70).min(size)).to_owned();
                if audit.record(paragraph, source(run.pos)?, decision, context)? == "split" {
                    ends.push(run.end);
                }
            }
        }
    } else {
        terminal = sentence_tokens::terminal_position(&text.chars);
    }

    // Every paragraph closes, even when discretionary sentence petals are all disabled.
    let ending = Decision::new(
        "sentence",
        "S_PARAGRAPH_END",
        "split",
        "",
        false,
        format!("Forced paragraph ending; terminal punctuation={}", truth(terminal.is_some())),
    );
    let context = text.slice(size.saturating_sub(100), size).to_owned();
    audit.record(paragraph, source(terminal.unwrap_or(size - 1))?, ending, context)?;
    ends.push(size);
    ends.sort_unstable();
    ends.dedup();
    Ok(Boundaries { ends, review })
}
