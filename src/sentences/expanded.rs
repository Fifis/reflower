//! Extended sentence structure: list markers, bibliography entries, technical spans, and equations.
//!
//! `Expanded::new` finds structure starts and protected ranges in one joined paragraph when the corresponding extended
//! petals (such as `S_LIST_MARKER` and `S_BIBLIOGRAPHY`) are active. `sentences::segment` queries `starts`,
//! `protection`, and `ends_equation`; `reference_heading` and `reference_entry` help `sentences::evidence` delimit
//! reference lists, and `proper_name` supports name continuations.

use std::collections::HashSet;
use std::ops::Range;
use std::sync::LazyLock;

use regex::Regex;

use super::Context;
use super::sentence_tokens::{Text, horizontal};
use crate::{Petals, Source};

const LABEL: &str = r"(?:[a-z]|[ivxlcdm]{2,8}|[0-9]{1,4})";

static LIST: LazyLock<Regex> = LazyLock::new(|| {
    // A marker can be parenthesised, end with a right parenthesis, or contain several outline levels.
    // Each pattern must finish before actual whitespace, so a period within a name or word stays ordinary.
    Regex::new(&format!(
        concat!(
            r"(?i)^(?:\({L}\)(?:\({L}\))*|(?:{L}\.)+(?:{L}\))?|{L}\)|",
            r"\d{{1,4}}(?:\.\d{{1,4}})*(?:\({L}\))+)[\s\u{{180e}}]+"
        ),
        L = LABEL,
    ))
    .unwrap()
});

static AUTHOR: LazyLock<Regex> = LazyLock::new(|| {
    // A surname and initial, or an initial and surname, form a strong bibliographic signature when a date follows.
    let name = r"\p{Lu}[\p{L}\p{M}'’\-]+";
    Regex::new(&format!(r"^(?:\[[0-9]{{1,4}}\] +)?(?:{name}(?: +{name}){{0,2}}, +\p{{Lu}}\.|\p{{Lu}}\. +{name})"))
        .unwrap()
});
static YEAR: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?:^|[ (])(?:1[5-9]|20)[0-9]{2}[a-z]?(?:[.) ,]|$)").unwrap());
static WRAPPED_YEAR: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^\((?:1[5-9]|20)[0-9]{2}[a-z]?\)(?:[. ,]|$)").unwrap());
static REFERENCE_NUMBER: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^(?:\[[0-9]{1,4}\]|[0-9]{1,4}\.) +\S").unwrap());
static REFERENCES: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)^(?:bibliography|references|works cited|further reading)[:.]?$").unwrap());

pub(super) fn reference_heading(line: &str) -> bool {
    REFERENCES.is_match(line)
}

pub(super) fn reference_entry(line: &str) -> bool {
    AUTHOR.is_match(line) || REFERENCE_NUMBER.is_match(line)
}

#[derive(Clone, Copy)]
pub(super) struct StructureStart {
    pub at: usize,
    pub rule: &'static str,
    pub evidence: &'static str,
}

#[derive(Default)]
pub(super) struct Expanded {
    pub starts: Vec<StructureStart>,
    list: Vec<Range<usize>>,
    bibliography: Vec<Range<usize>>,
    technical: Vec<Range<usize>>,
    equation_ends: Vec<usize>,
}

impl Expanded {
    pub fn new(text: &Text<'_>, source: &[Option<Source>], petals: &Petals, references: &HashSet<usize>) -> Self {
        let mut expanded = Self::default();
        if petals.has("S_LIST_MARKER") || petals.has("S_BIBLIOGRAPHY") {
            let lines = physical_lines(source);
            if petals.has("S_BIBLIOGRAPHY") {
                expanded.bibliography(text, &lines, source, references);
            }
            if petals.has("S_LIST_MARKER") {
                expanded.lists(text, &lines);
            }
            expanded.starts.sort_unstable_by_key(|start| start.at);
        }
        if petals.has("S_TECHNICAL") {
            (expanded.technical, expanded.equation_ends) = technical_spans(text);
        }
        expanded
    }

    fn bibliography(
        &mut self,
        text: &Text<'_>,
        lines: &[Range<usize>],
        source: &[Option<Source>],
        references: &HashSet<usize>,
    ) {
        let mut heading = false;
        let mut begin = None;
        let numbered_authors = lines
            .iter()
            .filter(|line| {
                let body = text.slice(line.start, line.end);
                body.starts_with('[') && AUTHOR.is_match(body)
            })
            .count();
        for (i, line) in lines.iter().enumerate() {
            if line.start > 0 && !horizontal(text.chars[line.start - 1]) {
                continue;
            }
            let body = text.slice(line.start, line.end);
            if reference_heading(body) {
                if let Some(start) = begin.take() {
                    self.bibliography.push(start..line.start);
                }
                heading = true;
                self.start(line.start, "S_BIBLIOGRAPHY", "Bibliography heading at the start of a physical line");
                continue;
            }

            // A heading licences numbered entries. Outside that setting, require author-year evidence,
            // or two square-bracketed author entries in the same paragraph.
            let confident = AUTHOR.is_match(body)
                && (YEAR.is_match(body)
                    || lines.get(i + 1).is_some_and(|next| WRAPPED_YEAR.is_match(text.slice(next.start, next.end))));
            let numbered = REFERENCE_NUMBER.is_match(body) && (heading || numbered_authors >= 2);
            let in_reference_section = source[line.start].is_some_and(|at| references.contains(&at.line));
            if confident || numbered || in_reference_section {
                if let Some(start) = begin.replace(line.start) {
                    self.bibliography.push(start..line.start);
                }
                self.start(line.start, "S_BIBLIOGRAPHY", "Bibliographic entry at the start of a physical line");
            }
        }
        if let Some(start) = begin {
            self.bibliography.push(start..text.chars.len());
        }
    }

    fn lists(&mut self, text: &Text<'_>, lines: &[Range<usize>]) {
        let marks: Vec<_> = lines
            .iter()
            .map(|line| {
                if line.start > 0 && !horizontal(text.chars[line.start - 1]) {
                    return None;
                }
                let body = text.slice(line.start, line.end);
                let found = LIST.find(body)?;
                let marker = found.as_str().trim_end_matches(horizontal);
                let rest = &body[found.end()..];
                // Ordinary numeric labels already have an independent legacy rule. Initials such as
                // A. B. Smith are too ambiguous for outline recovery and keep the original behaviour.
                let bare = marker.strip_suffix('.').unwrap_or("");
                if !bare.is_empty() && bare.bytes().all(|b| b.is_ascii_digit()) {
                    return None;
                }
                let capital_initial = bare.len() == 1 && bare.as_bytes()[0].is_ascii_uppercase();
                let another_initial = rest.as_bytes().get(1) == Some(&b'.');
                (!rest.is_empty() && !another_initial).then_some((marker, capital_initial))
            })
            .collect();
        for (i, (line, marker)) in lines.iter().zip(&marks).enumerate() {
            let Some((marker, capital_initial)) = marker else { continue };
            // A solitary capital initial is a weak clue. Confirm it against an adjacent labelled item.
            let neighbour =
                i.checked_sub(1).and_then(|i| marks[i]).is_some() || marks.get(i + 1).is_some_and(Option::is_some);
            if *capital_initial && !neighbour || contains(&self.bibliography, line.start) {
                continue;
            }
            self.list.push(line.start..line.start + marker.chars().count());
            self.start(line.start, "S_LIST_MARKER", "Outline label at the start of a physical line");
        }
    }

    fn start(&mut self, at: usize, rule: &'static str, evidence: &'static str) {
        if at > 0 {
            self.starts.push(StructureStart { at, rule, evidence });
        }
    }

    pub fn protection(&self, at: usize) -> Option<(&'static str, &'static str)> {
        if contains(&self.list, at) {
            Some(("S_LIST_MARKER", "Punctuation belongs to a physical line's outline label"))
        } else if contains(&self.bibliography, at) {
            // Protection ends just before the next entry, leaving its own split free to take effect.
            Some(("S_BIBLIOGRAPHY", "Punctuation lies inside a recognised bibliography entry"))
        } else if contains(&self.technical, at) {
            Some(("S_TECHNICAL", "Punctuation lies inside a date, number, unit, or equation"))
        } else {
            None
        }
    }

    pub fn ends_equation(&self, at: usize) -> bool {
        self.equation_ends.binary_search(&at).is_ok()
    }
}

fn physical_lines(source: &[Option<Source>]) -> Vec<Range<usize>> {
    let mut lines: Vec<Range<usize>> = Vec::new();
    let mut physical = None;
    for (at, source) in source.iter().enumerate() {
        let Some(source) = source else { continue };
        // Joined spaces have no source. Keep separate source ranges even when a paragraph straddles several lines.
        if physical != Some(source.line) {
            physical = Some(source.line);
            lines.push(at..at + 1);
        } else if let Some(last) = lines.last_mut() {
            last.end = at + 1;
        }
    }
    lines
}

fn contains(spans: &[Range<usize>], at: usize) -> bool {
    let found = spans.partition_point(|range| range.start <= at);
    found > 0 && spans[found - 1].contains(&at)
}

pub(super) fn proper_name(c: &Context<'_>) -> bool {
    // Before a capitalised follower, strong saint/place prefixes and geographical acronyms followed by a
    // recognised institutional noun can outrank learned case evidence. A lexical sentence starter still wins.
    if !c.upper || c.closer || c.gap == 0 || c.starter && !c.ortho_starter {
        return false;
    }
    matches!(c.word, "St" | "Mt" | "Ft" | "Ste" | "Pt" | "Wm" | "Chas" | "Jas" | "Thos")
        || matches!(c.word, "D.C" | "U.S" | "U.K" | "U.N" | "N.Y" | "L.A" | "E.U")
            && matches!(
                c.next_word,
                "Police"
                    | "Army"
                    | "Navy"
                    | "Agency"
                    | "Council"
                    | "Court"
                    | "Office"
                    | "Department"
                    | "Bureau"
                    | "Embassy"
                    | "Force"
                    | "Commission"
                    | "Parliament"
                    | "Senate"
                    | "Congress"
                    | "Government"
                    | "Treasury"
                    | "Security"
                    | "Fire"
                    | "National"
                    | "Secretary"
            )
}

const DAY: &str = r"(?:0?[1-9]|[12][0-9]|3[01])";
const MONTH: &str = r"(?:0?[1-9]|1[0-2])";
const MONTH_NAME: &str = concat!(
    r"(?i:jan(?:uary)?|feb(?:ruary)?|mar(?:ch)?|apr(?:il)?|may|jun(?:e)?|jul(?:y)?|aug(?:ust)?|",
    r"sept?(?:ember)?|oct(?:ober)?|nov(?:ember)?|dec(?:ember)?)"
);

// Match an explicit assignment with a dot between single variables. Another operand or closing bracket
// is required on the right, and the final full stop lies outside the expression.
const DOT_EQUATION: &str = concat!(
    r"\b[\p{L}\p{N}]+ *(?:=|≈|≠|≤|≥) *[\p{L}\p{N}] *\. *",
    r"[\p{L}\p{N}] *(?:[+−*/×÷·⋅=-] *[\p{L}\p{N}]+|[)\]])"
);
static EQUATION: LazyLock<Regex> = LazyLock::new(|| Regex::new(DOT_EQUATION).unwrap());

const UNIT: &str = concat!(
    r"(?:µg|µm|μg|μm|mm|cm|km|mg|kg|ml|kwh|kw|hz|lbs?|oz|mph|au|",
    r"m[²³]?|s|sec|min|hrs?|ft|in|g|l|w|v|pa|db)"
);

static TECHNICAL: LazyLock<Vec<Regex>> = LazyLock::new(|| {
    let year = r"(?:[12][0-9]{3}|[0-9]{2})";
    [
        // Dotted day/month/year and year/month/day formats admit conventional spaces following a separator.
        format!(r"\b{DAY}\. *{MONTH}\. *{year}\b"),
        format!(r"\b[12][0-9]{{3}}\. *{MONTH}\. *{DAY}\b"),
        format!(r"\b{DAY}\. +{MONTH_NAME}\.? +[12][0-9]{{3}}\b"),
        // Grouped thousands with comma decimals disambiguate a space after the thousands point.
        r"\b[0-9]{1,3}(?:\. *[0-9]{3})+,[0-9]+\b".into(),
        // A clause-internal unit has an explicit continuation, another magnitude and unit, or a unit product.
        format!(
            concat!(
                r"(?i)\b[0-9]+(?:[.,][0-9]+)? *{unit}\.",
                r"(?: +(?:of|per|each|and)\b| +[0-9]+(?:[.,][0-9]+)? *{unit}\b| *[/·⋅×] *\p{{L}})"
            ),
            unit = UNIT
        ),
        // A time abbreviation followed by a known time zone is part of the same expression.
        r"(?i)\b(?:[01]?[0-9]|2[0-3])(?::|\.)[0-5][0-9] +(a\.m\.|p\.m\.) *(?:UTC|GMT|CET|CEST|EST|EDT|PST|PDT)\b"
            .into(),
    ]
    .iter()
    .map(|pattern| Regex::new(pattern).unwrap())
    .collect()
});

fn technical_spans(text: &Text<'_>) -> (Vec<Range<usize>>, Vec<usize>) {
    let contents = text.slice(0, text.chars.len());
    let mut spans: Vec<_> = TECHNICAL
        .iter()
        .flat_map(|pattern| pattern.find_iter(contents))
        .map(|found| text.char_offset(found.start())..text.char_offset(found.end()))
        .collect();
    let equation_ends: Vec<_> = EQUATION
        .find_iter(contents)
        .map(|found| {
            let end = text.char_offset(found.end());
            spans.push(text.char_offset(found.start())..end);
            end
        })
        .collect();
    spans.sort_unstable_by_key(|part| part.start);
    // Several format recognisers can overlap, for instance a clock time and a dotted measurement.
    // Merge overlaps so the same binary search works for every protected range.
    let mut joined: Vec<Range<usize>> = Vec::new();
    for span in spans {
        if let Some(last) = joined.last_mut().filter(|last| last.end >= span.start) {
            last.end = last.end.max(span.end);
        } else {
            joined.push(span);
        }
    }
    (joined, equation_ends)
}
