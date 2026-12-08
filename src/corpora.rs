//! Native-only corpus runner, modelled on R's `testCorpora()`.
//!
//! `test_corpora` reflows the three bundled corpora in `data/corpora` or caller-supplied `CorpusInput`s and returns a
//! `CorpusSummary` (counts, timing, input checksum) for each; it can also write sentence files and audit CSVs.
//! It uses only the public entry points of `lib.rs`.

use std::borrow::Cow;
use std::collections::HashSet;
use std::fmt::Write;
use std::fs;
use std::path::Path;
use std::time::Instant;

use crate::{AuditRow, Lexicon, Options, reflow_with_lexicon, reflow_with_options};

/// A named corpus can come from a file, an already serialised text, or a slice of physical lines.
#[derive(Clone, Copy, Debug)]
pub enum CorpusInput<'a> {
    File(&'a Path),
    Text(&'a str),
    Lines(&'a [String]),
}

/// Descriptive counts, elapsed processing time, and the same input checksum used by R's `testCorpora()`.
#[derive(Debug)]
pub struct CorpusSummary {
    pub source: String,
    pub lines: usize,
    pub nonblank: usize,
    pub paragraphs: usize,
    pub sentences: usize,
    pub decisions: usize,
    pub ambiguous: usize,
    pub seconds: f64,
    pub md5: String,
}

const BUNDLED: [(&str, CorpusInput<'_>); 3] = [
    ("prose", CorpusInput::Text(include_str!("../data/corpora/prose.txt"))),
    ("technical", CorpusInput::Text(include_str!("../data/corpora/technical.txt"))),
    ("newspaper_ocr", CorpusInput::Text(include_str!("../data/corpora/newspaper_ocr.txt"))),
];

/// Reflow each supplied input, or use the three bundled R corpora when `inputs` is `None`.
/// An output directory receives one UTF-8 sentence file and one audit CSV for each input.
pub fn test_corpora(
    inputs: Option<&[(&str, CorpusInput<'_>)]>,
    output_dir: Option<&Path>,
    options: &Options,
    lexicon: Option<&dyn Lexicon>,
) -> Result<Vec<CorpusSummary>, String> {
    let inputs = inputs.unwrap_or(&BUNDLED);
    let mut names = HashSet::new();
    // Each name forms a filename. Validate them before processing any documents or writing results.
    if inputs.is_empty()
        || inputs
            .iter()
            .any(|(name, _)| Path::new(name).file_name().is_none_or(|file| file != *name) || !names.insert(*name))
    {
        return Err("Inputs must have unique non-empty names without directory components.".into());
    }
    if let Some(dir) = output_dir {
        fs::create_dir_all(dir).map_err(|error| format!("{}: {error}", dir.display()))?;
    }

    inputs
        .iter()
        .map(|&(name, source)| {
            // Read file contents verbatim for the checksum, and serialise a slice as R's writeLines() would.
            let stored: Cow<'_, str> = match source {
                CorpusInput::File(path) => {
                    fs::read_to_string(path).map_err(|error| format!("{}: {error}", path.display()))?.into()
                }
                CorpusInput::Text(text) => Cow::Borrowed(text),
                CorpusInput::Lines(lines) => Cow::Owned(lines.iter().map(|line| format!("{line}\n")).collect()),
            };
            let digest = format!("{:x}", md5::compute(stored.as_bytes()));

            // Match R's readLines() followed by reflow's paste(): the file's final terminator is discarded.
            let text = if matches!(source, CorpusInput::File(_) | CorpusInput::Text(_)) {
                stored.strip_prefix('\u{feff}').unwrap_or(&stored)
            } else {
                &stored
            };
            let text = text.strip_suffix("\r\n").or_else(|| text.strip_suffix(['\n', '\r'])).unwrap_or(text);
            let start = Instant::now();
            let result = if let Some(dictionary) = lexicon {
                reflow_with_lexicon(text, options, dictionary)
            } else {
                reflow_with_options(text, options)
            }
            .map_err(|error| format!("{name}: {error}"))?;
            let seconds = start.elapsed().as_secs_f64();

            // Record the full-run counts even when the caller asks for a filtered audit in the CSV.
            if let Some(dir) = output_dir {
                let sentences: String = result.text.iter().map(|line| format!("{line}\n")).collect();
                let csv = audit_csv(&result.audit);
                for (suffix, contents) in [("sentences.txt", sentences), ("audit.csv", csv)] {
                    let path = dir.join(format!("{name}-{suffix}"));
                    fs::write(&path, contents).map_err(|error| format!("{}: {error}", path.display()))?;
                }
            }
            Ok(CorpusSummary {
                source: name.to_owned(),
                lines: result.input.len(),
                nonblank: result.wrap_profile.nonblank,
                paragraphs: result.summary.paragraphs,
                sentences: result.summary.sentences,
                decisions: result.summary.decisions,
                ambiguous: result.summary.ambiguous,
                seconds,
                md5: digest,
            })
        })
        .collect()
}

fn audit_csv(audit: &[AuditRow]) -> String {
    let mut csv = concat!(
        "\"id\",\"paragraph\",\"line\",\"column\",\"kind\",\"rule\",\"choice\",",
        "\"alternative\",\"ambiguous\",\"evidence\",\"context\"\n"
    )
    .to_owned();
    // Quote all text fields, doubling embedded quotation marks as CSV requires.
    let quoted = |value: &str| format!("\"{}\"", value.replace('"', "\"\""));
    for row in audit {
        writeln!(
            csv,
            "{},{},{},{},{},{},{},{},{},{},{}",
            quoted(&row.id),
            row.paragraph,
            row.line,
            row.column,
            quoted(row.kind),
            quoted(row.rule),
            quoted(row.choice),
            quoted(&row.alternative),
            if row.ambiguous { "TRUE" } else { "FALSE" },
            quoted(&row.evidence),
            quoted(&row.context)
        )
        .expect("writing CSV to a string");
    }
    csv
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::WordList;

    #[test]
    fn runs_memory_and_file_corpora_and_writes_traceable_outputs() {
        let timestamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
        let root = std::env::temp_dir().join(format!("reflower-corpora-{}-{timestamp}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let path = root.join("beta.txt");
        let stored = "\u{feff}A file. It ends.\r\n";
        fs::write(&path, stored).unwrap();
        let alpha = ["One sentence.".into(), "Two sentences.".into()];
        let sources = [("alpha", CorpusInput::Lines(&alpha)), ("beta", CorpusInput::File(&path))];
        let out = root.join("results");
        let options = Options::default();
        let dictionary = WordList::new(["rose"], true, Some(false));
        let summary = test_corpora(Some(&sources), Some(&out), &options, Some(&dictionary)).unwrap();

        // Check the output and audit against a direct call, including exact bytes of the file input.
        let direct = reflow_with_lexicon("One sentence.\nTwo sentences.", &options, &dictionary).unwrap();
        assert_eq!(fs::read_to_string(out.join("alpha-sentences.txt")).unwrap(), direct.output() + "\n");
        let csv = fs::read_to_string(out.join("alpha-audit.csv")).unwrap();
        assert_eq!(csv.lines().count(), direct.audit.len() + 1);
        for (line, row) in csv.lines().skip(1).zip(&direct.audit) {
            assert!(line.starts_with(&format!("\"{}\",", row.id)));
        }
        assert_eq!(fs::read_to_string(out.join("beta-sentences.txt")).unwrap(), "A file.\nIt ends.\n");
        assert_eq!(summary[0].md5, format!("{:x}", md5::compute(b"One sentence.\nTwo sentences.\n")));
        assert_eq!(summary[1].md5, format!("{:x}", md5::compute(stored)));
        assert_eq!((summary[0].source.as_str(), summary[0].lines, summary[0].nonblank), ("alpha", 2, 2));
        assert_eq!((summary[1].paragraphs, summary[1].sentences), (1, 2));
        assert_eq!((summary[0].decisions, summary[0].ambiguous), (direct.summary.decisions, direct.summary.ambiguous));
        assert!(summary[0].seconds >= 0.0);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn bundles_the_three_r_sources_and_rejects_invalid_input_names_or_files() {
        let options = Options::default();
        let results = test_corpora(None, None, &options, None).unwrap();
        let observed: Vec<_> = results.iter().map(|item| (item.source.as_str(), item.md5.as_str())).collect();
        assert_eq!(
            observed,
            [
                ("prose", "79b45b0f4cb2098cc396da046db6da1f"),
                ("technical", "364ff1a367863b0722c6e32ac7e85854"),
                ("newspaper_ocr", "07278093dca952404050c74459878bbd"),
            ]
        );
        assert!(results.iter().all(|item| item.lines > 900 && item.sentences > 100));
        let invalid = CorpusInput::Text("A file.");
        for names in [vec![], vec![("", invalid)], vec![("a", invalid), ("a", invalid)], vec![("../a", invalid)]] {
            assert!(test_corpora(Some(&names), None, &options, None).unwrap_err().contains("unique"));
        }
        let missing = [("corpus", CorpusInput::File(Path::new("missing-reflower-corpus.txt")))];
        assert!(test_corpora(Some(&missing), None, &options, None).unwrap_err().contains("missing-reflower-corpus"));
    }
}
