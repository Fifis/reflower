//! Source-addressed evaluation of the reflow stages and independent comparison baselines.

mod baselines;

pub use baselines::{ExternalBaseline, evaluate_external, evaluate_naive};

use crate::{AuditRow, Options, ReflowResult, hyphens, paragraphs, reflow_with_options};
use std::collections::{BTreeMap, BTreeSet};

/// One-based source line and Unicode character column, as in the reflow audit.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct Position {
    pub line: usize,
    pub column: usize,
}

/// A positive decision at an original source address. Sentence scores cover discretionary splits only.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum Stage {
    Paragraph,
    Sentence,
    Layout,
    Join,
    Ocr,
    PageHead,
}

impl Stage {
    pub const ALL: [Self; 6] = [Self::Paragraph, Self::Sentence, Self::Layout, Self::Join, Self::Ocr, Self::PageHead];

    pub fn name(self) -> &'static str {
        match self {
            Self::Paragraph => "paragraph",
            Self::Sentence => "sentence",
            Self::Layout => "layout",
            Self::Join => "join",
            Self::Ocr => "ocr",
            Self::PageHead => "page-head",
        }
    }
}

/// Drop the printed hyphen, retain it without a space, or retain it with a space.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum HyphenChoice {
    Drop,
    Retain,
    Space,
}

impl HyphenChoice {
    pub const ALL: [Self; 3] = [Self::Drop, Self::Retain, Self::Space];

    pub fn name(self) -> &'static str {
        match self {
            Self::Drop => "drop",
            Self::Retain => "retain",
            Self::Space => "space",
        }
    }

    fn parse(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|choice| choice.name() == name)
    }
}

/// An independent annotation of positive decisions and eligible visible wraps in one input.
#[derive(Debug, Default)]
pub struct GoldDocument {
    pub name: String,
    pub input: String,
    pub positives: BTreeMap<Stage, BTreeSet<Position>>,
    pub hyphens: BTreeMap<Position, HyphenChoice>,
}

/// Exactly matched positions, extra predictions, missed gold positions, and errors flagged for review.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BoundaryMetrics {
    pub true_positive: usize,
    pub false_positive: usize,
    pub false_negative: usize,
    pub errors_flagged: usize,
}

fn ratio(numerator: usize, denominator: usize) -> Option<f64> {
    (denominator != 0).then(|| numerator as f64 / denominator as f64)
}

impl BoundaryMetrics {
    pub fn precision(self) -> Option<f64> {
        ratio(self.true_positive, self.true_positive + self.false_positive)
    }

    pub fn recall(self) -> Option<f64> {
        ratio(self.true_positive, self.true_positive + self.false_negative)
    }

    pub fn f1(self) -> Option<f64> {
        ratio(2 * self.true_positive, 2 * self.true_positive + self.false_positive + self.false_negative)
    }

    pub fn error_capture(self) -> Option<f64> {
        ratio(self.errors_flagged, self.false_positive + self.false_negative)
    }
}

/// Rows are gold choices. Columns are predicted drop, retain, space, and no applied wrap decision.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct HyphenMetrics {
    pub confusion: [[usize; 4]; 3],
    pub errors_flagged: usize,
}

impl HyphenMetrics {
    pub fn total(self) -> usize {
        self.confusion.iter().flatten().sum()
    }

    pub fn correct(self) -> usize {
        self.confusion.iter().enumerate().map(|(index, row)| row[index]).sum()
    }

    pub fn accuracy(self) -> Option<f64> {
        ratio(self.correct(), self.total())
    }

    pub fn error_capture(self) -> Option<f64> {
        ratio(self.errors_flagged, self.total() - self.correct())
    }
}

/// Pooled counts across documents. Every event is scored in its original document's coordinate system.
#[derive(Debug, Default)]
pub struct Evaluation {
    pub documents: usize,
    pub boundaries: BTreeMap<Stage, BoundaryMetrics>,
    pub hyphens: HyphenMetrics,
    pub audit_rows: usize,
    pub review_rows: usize,
    pub input_chars: usize,
}

impl Evaluation {
    pub fn review_rows_per_thousand_chars(&self) -> Option<f64> {
        ratio(self.review_rows, self.input_chars).map(|value| value * 1000.0)
    }
}

#[derive(Default)]
struct Predictions {
    positives: BTreeMap<Stage, BTreeSet<Position>>,
    hyphens: BTreeMap<Position, HyphenChoice>,
    flagged: BTreeMap<Stage, BTreeSet<Position>>,
    hyphens_flagged: BTreeSet<Position>,
    joined_after: BTreeSet<usize>,
    audit_rows: usize,
    review_rows: usize,
}

impl Predictions {
    fn add(&mut self, stage: Stage, position: Position) {
        self.positives.entry(stage).or_default().insert(position);
    }

    fn absorb_audit(&mut self, row: &AuditRow) {
        self.audit_rows += 1;
        self.review_rows += usize::from(row.ambiguous);
        let position = Position { line: row.line, column: row.column };
        // A suppressed false stop is both a sentence keep decision and a positive OCR diagnosis.
        if row.rule == "S_OCR_STOP" {
            self.add(Stage::Ocr, position);
            if row.ambiguous {
                self.flagged.entry(Stage::Ocr).or_default().insert(position);
            }
        }
        // Paragraph endings are scored separately. A mandatory ending offers no sentence evidence by itself.
        let (stage, positive) = match row.kind {
            "paragraph" => (Stage::Paragraph, row.choice == "split"),
            "sentence" if row.rule != "S_PARAGRAPH_END" => (Stage::Sentence, row.choice == "split"),
            "layout" => (Stage::Layout, row.choice == "split"),
            "join" => (Stage::Join, row.choice == "retain"),
            "ocr" => (Stage::Ocr, true),
            "noise" => (Stage::PageHead, row.choice == "omit"),
            "hyphen" => {
                if let Some(choice) = HyphenChoice::parse(row.choice) {
                    self.hyphens.insert(position, choice);
                }
                if row.ambiguous {
                    self.hyphens_flagged.insert(position);
                }
                return;
            }
            _ => return,
        };
        if positive {
            self.add(stage, position);
        }
        if row.ambiguous {
            self.flagged.entry(stage).or_default().insert(position);
        }
    }

    fn from_reflow(result: &ReflowResult) -> Self {
        let mut predicted = Self::default();
        let ends: BTreeSet<_> = result.summary.paragraph_end_lines.iter().copied().collect();
        predicted.joined_after.extend((1..result.input.len()).filter(|line| !ends.contains(line)));
        // Literal paragraphs carry the original newlines. Their physical wraps never receive ordinary join choices.
        for (&end, paragraph) in result.summary.paragraph_end_lines.iter().zip(&result.paragraphs) {
            let count = paragraph.split('\n').count();
            if count > 1 {
                for line in end.saturating_sub(count - 1)..end {
                    predicted.joined_after.remove(&line);
                }
            }
        }
        for row in &result.audit {
            if row.kind == "noise" && row.choice == "omit" {
                predicted.joined_after.remove(&row.line);
            }
            predicted.absorb_audit(row);
        }
        predicted
    }

    fn hyphen_choice(&self, position: Position) -> Option<HyphenChoice> {
        self.hyphens.get(&position).copied().or_else(|| {
            // Some passes join a visible hyphen via a join decision. Otherwise a plain physical join adds a space.
            if self.positives.get(&Stage::Join).is_some_and(|joins| joins.contains(&position)) {
                Some(HyphenChoice::Retain)
            } else {
                self.joined_after.contains(&position.line).then_some(HyphenChoice::Space)
            }
        })
    }
}

impl Evaluation {
    fn score(&mut self, gold: &GoldDocument, predicted: &Predictions) {
        self.documents += 1;
        self.input_chars += gold.input.chars().count();
        self.audit_rows += predicted.audit_rows;
        self.review_rows += predicted.review_rows;
        let empty = BTreeSet::new();

        // Pool matching source-address sets per document, avoiding collisions between different inputs.
        for stage in Stage::ALL {
            let expected = gold.positives.get(&stage).unwrap_or(&empty);
            let actual = predicted.positives.get(&stage).unwrap_or(&empty);
            let flagged = predicted.flagged.get(&stage).unwrap_or(&empty);
            let metrics = self.boundaries.entry(stage).or_default();
            let correct = expected.intersection(actual).count();
            metrics.true_positive += correct;
            metrics.false_positive += actual.len() - correct;
            metrics.false_negative += expected.len() - correct;
            metrics.errors_flagged +=
                expected.symmetric_difference(actual).filter(|site| flagged.contains(site)).count();
        }

        // Score all three alternatives at labelled wraps. A wrap lost to a paragraph break is recorded separately.
        for (&position, &expected) in &gold.hyphens {
            let actual = predicted.hyphen_choice(position);
            self.hyphens.confusion[expected as usize][actual.map_or(3, |choice| choice as usize)] += 1;
            self.hyphens.errors_flagged +=
                usize::from(actual != Some(expected) && predicted.hyphens_flagged.contains(&position));
        }
    }
}

/// Evaluate the full cascade, or an ablation expressed by `Options::exclude`.
/// Collect the unfiltered audit so that evaluation has every decision regardless of display preferences.
pub fn evaluate_reflower(documents: &[GoldDocument], options: &Options) -> Result<Evaluation, String> {
    let mut report = Evaluation::default();
    let options = Options { ambiguous_only: false, ..options.clone() };
    for document in documents {
        let result =
            reflow_with_options(&document.input, &options).map_err(|error| format!("{}: {error}", document.name))?;
        report.score(document, &Predictions::from_reflow(&result));
    }
    Ok(report)
}

fn decode_text(field: &str) -> Result<String, String> {
    let mut chars = field.chars();
    let mut text = String::new();
    while let Some(ch) = chars.next() {
        text.push(if ch == '\\' {
            match chars.next() {
                Some('n') => '\n',
                Some('r') => '\r',
                Some('t') => '\t',
                Some('f') => '\x0c',
                Some('\\') => '\\',
                other => return Err(format!("Invalid text escape {other:?}")),
            }
        } else {
            ch
        });
    }
    Ok(text)
}

fn parse_position(field: &str, physical: &[String]) -> Result<Position, String> {
    let invalid = || format!("Source address {field:?} must identify a visible character by line:column");
    let (line, column) = field.split_once(':').ok_or_else(invalid)?;
    let (line, column) =
        (line.parse::<usize>().map_err(|_| invalid())?, column.parse::<usize>().map_err(|_| invalid())?);
    if line
        .checked_sub(1)
        .and_then(|i| physical.get(i))
        .and_then(|s| column.checked_sub(1).and_then(|j| s.chars().nth(j)))
        .is_none_or(paragraphs::whitespace)
    {
        return Err(invalid());
    }
    Ok(Position { line, column })
}

/// Parse tab-separated gold. Use `case<TAB>name<TAB>escaped text`, then one row per labelled event.
/// Event kinds are `paragraph`, `sentence`, `layout`, `join`, `ocr`, `page-head`, or `hyphen`.
/// Each event requires a `line:column` field.
/// The `hyphen` row also carries `drop`, `retain`, or `space`. Blank and comment lines may separate cases.
pub fn parse_gold(input: &str) -> Result<Vec<GoldDocument>, String> {
    let mut documents: Vec<GoldDocument> = Vec::new();
    let mut names = BTreeSet::new();
    let mut physical = Vec::new();
    for (index, row) in input.lines().enumerate().filter(|(_, row)| !row.is_empty() && !row.starts_with('#')) {
        let at = |error| format!("Gold line {}: {error}", index + 1);
        let mut fields = row.split('\t');
        let kind = fields.next().expect("split yields at least one field");
        if kind == "case" {
            let (Some(name), Some(text), None) = (fields.next(), fields.next(), fields.next()) else {
                return Err(at("expected case, name, and escaped text".to_owned()));
            };
            if name.trim().is_empty() || !names.insert(name) {
                return Err(at(format!("Invalid or duplicate case name {name:?}")));
            }
            let input = decode_text(text).map_err(at)?;
            physical = paragraphs::physical_lines(&input);
            documents.push(GoldDocument { name: name.to_owned(), input, ..GoldDocument::default() });
            continue;
        }

        // Validate coordinates at parse time. A bad annotation should never appear as an algorithm error.
        let doc = documents.last_mut().ok_or_else(|| at("labelled event before the first case".to_owned()))?;
        let position = parse_position(fields.next().unwrap_or(""), &physical).map_err(at)?;
        let inserted = if kind == "hyphen" {
            let line = physical[position.line - 1].trim_end_matches(paragraphs::whitespace);
            if position.column != line.chars().count()
                || !line.ends_with(|ch| hyphens::is_wrap_hyphen(ch) || hyphens::is_dash(ch))
                || !physical[position.line..].iter().any(|line| !line.chars().all(paragraphs::whitespace))
            {
                return Err(at("hyphen event must end a physical line that has a continuation".to_owned()));
            }
            let choice = fields
                .next()
                .and_then(HyphenChoice::parse)
                .ok_or_else(|| at("expected a hyphen choice of drop, retain, or space".to_owned()))?;
            doc.hyphens.insert(position, choice).is_none()
        } else {
            let stage = Stage::ALL
                .into_iter()
                .find(|stage| stage.name() == kind)
                .ok_or_else(|| at(format!("Unknown event kind {kind:?}")))?;
            doc.positives.entry(stage).or_default().insert(position)
        };
        if !inserted || fields.next().is_some() {
            return Err(at("duplicate event or unexpected trailing field".to_owned()));
        }
    }
    if documents.is_empty() {
        return Err("The gold data must contain at least one case".to_owned());
    }
    Ok(documents)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn computes_errors_and_capture_at_exact_source_sites() {
        let gold = parse_gold("case\tcoordinates\tX. Y. Z.\nsentence\t1:2\nsentence\t1:5\n").unwrap();
        let mut predicted = Predictions::default();
        predicted.add(Stage::Sentence, Position { line: 1, column: 2 });
        predicted.add(Stage::Sentence, Position { line: 1, column: 8 });
        predicted.flagged.entry(Stage::Sentence).or_default().insert(Position { line: 1, column: 5 });
        let mut report = Evaluation::default();
        report.score(&gold[0], &predicted);
        let s = report.boundaries[&Stage::Sentence];
        assert_eq!((s.true_positive, s.false_positive, s.false_negative, s.errors_flagged), (1, 1, 1, 1));
        assert_eq!(
            (s.precision(), s.recall(), s.f1(), s.error_capture()),
            (Some(0.5), Some(0.5), Some(0.5), Some(0.5))
        );
        assert_eq!(report.boundaries[&Stage::Layout].f1(), None);
    }

    #[test]
    fn gold_rejects_bad_coordinates_duplicate_events_and_invalid_wraps() {
        let error = |input| parse_gold(input).unwrap_err();
        assert!(error("sentence\t1:1").contains("before the first case"));
        assert!(error("case\tx\tÉ.\nsentence\t1:3").contains("visible character"));
        assert!(error("case\tx\tÉ.\nsentence\t1:2\nsentence\t1:2").contains("duplicate event"));
        assert!(error("case\tx\tÉ.\nhyphen\t1:2\tdrop").contains("continuation"));
        assert!(error("case\tx\tÉ.\\q").contains("Invalid text escape"));
        assert!(error("case\tx\tÉ.\ncase\tx\tÉ.").contains("duplicate case"));
    }

    #[test]
    fn literal_and_omitted_lines_have_no_inferred_hyphen_choice() {
        let opts = Options { extended: true, ..Options::default() };
        let literal = reflow_with_options("```\nwrite-\nmore\n```\nRoses bloom.", &opts).unwrap();
        assert!(literal.audit.iter().any(|row| row.rule == "F_LITERAL_BLOCK"));
        let predicted = Predictions::from_reflow(&literal);
        assert_eq!(predicted.hyphen_choice(Position { line: 2, column: 6 }), None);

        let banners = "BULB NEWS -\nFirst flowers.\n\x0c\nBULB NEWS -\nSecond flowers.";
        let omitted = reflow_with_options(banners, &opts).unwrap();
        let predicted = Predictions::from_reflow(&omitted);
        assert_eq!(predicted.positives[&Stage::PageHead].len(), 2);
        assert_eq!(predicted.hyphen_choice(Position { line: 1, column: 11 }), None);
        assert_eq!(predicted.hyphen_choice(Position { line: 4, column: 11 }), None);
    }
}
