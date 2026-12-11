//! Comparison baselines for the native evaluator.
//!
//! `evaluate_naive` scores a join that retains every printed hyphen, keeps a space at each join, and makes no
//! discretionary splits. `evaluate_external` runs an installed ICU or trained NLTK Punkt splitter (`ExternalBaseline`)
//! through a local Python interpreter on the same naively joined paragraphs, without downloading components. Both
//! report through the `Evaluation` structures of the parent `evaluation` module.

use super::{Evaluation, GoldDocument, Position, Predictions, Stage};
use crate::{Language, Options, paragraphs};
use std::ffi::OsStr;
use std::io::Write;
use std::process::{Command, Stdio};

#[derive(Default)]
struct Paragraph {
    text: String,
    source: Vec<Option<Position>>,
}

/// The baseline uses only blank paragraphs and a single space at all other physical wraps.
fn naive_joins(input: &str) -> (Predictions, Vec<Paragraph>) {
    let (_, lines) = paragraphs::prepare(input, &Options::default());
    let mut paragraphs = Vec::new();
    let mut current = Paragraph::default();
    let mut predicted = Predictions::default();
    let mut previous = None;
    for (index, line) in lines.into_iter().enumerate() {
        // Share normalisation and character coordinates with reflow, independent of the decision rules.
        if line.text.is_empty() {
            if !current.text.is_empty() {
                paragraphs.push(std::mem::take(&mut current));
            }
            previous = None;
            continue;
        }
        if let Some(previous_line) = previous {
            predicted.joined_after.insert(previous_line);
            current.text.push(' ');
            current.source.push(None);
        } else if !paragraphs.is_empty() {
            let start = line.map[0].expect("nonempty line has a mapped first character");
            predicted.add(Stage::Paragraph, Position { line: start.line, column: start.column });
        }
        current.text.push_str(&line.text);
        current.source.extend(
            line.map
                .into_iter()
                .map(|source| source.map(|source| Position { line: source.line, column: source.column })),
        );
        previous = Some(index + 1);
    }
    if !current.text.is_empty() {
        paragraphs.push(current);
    }
    (predicted, paragraphs)
}

/// The naive baseline retains every printed hyphen, keeps a space at each join, and makes no discretionary splits.
pub fn evaluate_naive(documents: &[GoldDocument]) -> Evaluation {
    let mut report = Evaluation::default();
    for document in documents {
        report.score(document, &naive_joins(&document.input).0);
    }
    report
}

/// Optional native sentence comparators. Both segment the same naively joined paragraphs.
#[derive(Clone, Copy, Debug)]
pub enum ExternalBaseline {
    Icu,
    Punkt,
}

impl ExternalBaseline {
    pub fn name(self) -> &'static str {
        match self {
            Self::Icu => "ICU",
            Self::Punkt => "Punkt",
        }
    }
}

const ADAPTER: &str = r#"
import sys
kind, locale = sys.argv[1:]
if kind == 'ICU':
    import icu
    iterator = icu.BreakIterator.createSentenceInstance(icu.Locale(locale))
    print(f'ICU {icu.ICU_VERSION}, PyICU {icu.VERSION}, locale {locale}')

    def split(text):
        # ICU offsets count UTF-16 code units; the Rust source map uses Unicode characters.
        indexes = {0: 0}
        offset = 0
        for index, character in enumerate(text, 1):
            offset += 2 if ord(character) > 0xffff else 1
            indexes[offset] = index
        iterator.setText(text)
        return [indexes[point] for point in iterator]
else:
    import nltk
    from nltk.tokenize import PunktTokenizer
    tokenizer = PunktTokenizer('english')
    print(f'NLTK {nltk.__version__}, trained english punkt_tab')

    def split(text):
        return [end for _, end in tokenizer.span_tokenize(text)]

for paragraph in sys.stdin.buffer.read().decode('utf-8').split('\n'):
    print(' '.join(str(point) for point in split(paragraph)))
"#;

fn map_anchor(paragraph: &Paragraph, chars: &[char], end: usize) -> Option<Position> {
    if end == 0 || end >= chars.len() {
        return None;
    }
    let visible = chars[..end].iter().rposition(|&ch| !paragraphs::whitespace(ch))?;
    let before_closers = chars[..=visible].iter().rposition(|&ch| {
        !matches!(ch, ')' | ']' | '}' | '"' | '\'' | '»' | '”' | '’' | '¹' | '²' | '³' | '⁰' | '⁴'..='⁹')
    });
    let terminal = |ch| matches!(ch, '.' | '!' | '?' | '…');
    let Some(last) = before_closers.filter(|&index| terminal(chars[index])) else {
        return paragraph.source[visible];
    };
    // Map a boundary after the terminal characters to the start of its punctuation run in the audit.
    let mut first = last;
    while first > 0 && terminal(chars[first - 1]) {
        first -= 1;
    }
    if chars[first..=last].iter().all(|&ch| ch == '.') {
        let mut spaced = first;
        let mut points = last - first + 1;
        while spaced >= 2 && chars[spaced - 1] == ' ' && chars[spaced - 2] == '.' {
            spaced -= 2;
            points += 1;
        }
        if points >= 3 {
            first = spaced;
        }
    }
    paragraph.source[first]
}

/// Score an installed ICU or trained Punkt against the same gold without downloading components.
/// Returns the implementation version and locale/model with the scores for reproducibility.
pub fn evaluate_external(
    documents: &[GoldDocument],
    baseline: ExternalBaseline,
    language: Language,
    python: impl AsRef<OsStr>,
) -> Result<(String, Evaluation), String> {
    let corpus: Vec<_> = documents.iter().map(|doc| naive_joins(&doc.input)).collect();
    let paragraphs: Vec<_> = corpus.iter().flat_map(|(_, paragraphs)| paragraphs).collect();
    // Batch the inputs into a single invocation. The shared normaliser has already removed all embedded line breaks.
    let input = paragraphs.iter().map(|paragraph| paragraph.text.as_str()).collect::<Vec<_>>().join("\n");
    // The external baselines are run with one of the bundled English dictionaries.
    let locale =
        language.bundled_pair().ok_or_else(|| format!("No external baseline dictionary for {}.", language.tag()))?;
    let mut child = Command::new(python)
        .args(["-c", ADAPTER, baseline.name(), locale])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| format!("Could not run Python for {}: {error}", baseline.name()))?;
    let written = child.stdin.take().expect("piped input").write_all(input.as_bytes());
    let output = child.wait_with_output().map_err(|error| format!("{} failed: {error}", baseline.name()))?;
    if !output.status.success() {
        return Err(format!(
            "{} baseline unavailable or failed:\n{}",
            baseline.name(),
            String::from_utf8_lossy(&output.stderr)
        ));
    }
    written.map_err(|error| format!("Could not write to {}: {error}", baseline.name()))?;
    let response = String::from_utf8(output.stdout).map_err(|error| format!("Invalid baseline output: {error}"))?;
    let mut rows = response.lines();
    let version = rows.next().ok_or_else(|| "Missing baseline version".to_owned())?.to_owned();
    let mut report = Evaluation::default();
    for (document, (mut predicted, paragraphs)) in documents.iter().zip(corpus) {
        for paragraph in paragraphs {
            let chars: Vec<_> = paragraph.text.chars().collect();
            let row = rows.next().ok_or_else(|| "Baseline returned too few paragraphs".to_owned())?;
            for field in row.split_ascii_whitespace() {
                let offset = field.parse::<usize>().map_err(|_| format!("Invalid baseline offset {field:?}"))?;
                if offset > chars.len() {
                    return Err(format!("Baseline offset {offset} exceeds its paragraph length"));
                }
                if let Some(position) = map_anchor(&paragraph, &chars, offset) {
                    predicted.add(Stage::Sentence, position);
                }
            }
        }
        report.score(document, &predicted);
    }
    if !input.is_empty() && rows.next().is_some() {
        return Err("Baseline returned too many paragraphs".to_owned());
    }
    Ok((version, report))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn baseline_end_offsets_map_through_unicode_closers_and_spaced_ellipses() {
        let input = "É 😀 . . .”¹ Next.\n\nAnother.";
        let (_, paragraphs) = naive_joins(input);
        let paragraph = &paragraphs[0];
        let chars: Vec<_> = paragraph.text.chars().collect();
        let next = chars.iter().position(|&ch| ch == 'N').unwrap();
        assert_eq!(map_anchor(paragraph, &chars, next), Some(Position { line: 1, column: 5 }));
        assert_eq!(map_anchor(paragraph, &chars, chars.len()), None);
        assert_eq!(paragraphs.len(), 2);
    }
}
