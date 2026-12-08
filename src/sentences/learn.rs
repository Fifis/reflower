//! Abbreviation suggestions learned from a document.
//!
//! `learn_abbreviations` proposes short forms repeatedly followed by a full stop and a lowercase word, ranked as
//! `AbbreviationCandidate`s. It never alters a reflow: a caller reviews the suggestions and adds them to an
//! `Abbreviations` class. `wire` exposes it to the browser.

use std::{collections::HashMap, sync::LazyLock};

use regex::Regex;

use super::sentence_tokens::{classify, horizontal};
use crate::case::lowercase_spelling;

/// An observed abbreviation form, in lowercase and without its final full stop.
#[derive(Clone, Debug, PartialEq)]
pub struct AbbreviationCandidate {
    pub form: String,
    pub count: usize,
    pub total: usize,
    pub ratio: f64,
}

/// Suggest short forms repeatedly followed by a full stop and a lowercase word on the same line.
///
/// The R defaults are a minimum count of `3.0` and a minimum ratio of `0.8`.
/// Suggestions are ordered by descending count, descending ratio, and then by form in Unicode order.
/// Review the results before adding them to an [`Abbreviations`](super::Abbreviations) class.
pub fn learn_abbreviations<T: AsRef<str>>(
    lines: &[T],
    min_count: f64,
    min_ratio: f64,
) -> Result<Vec<AbbreviationCandidate>, String> {
    if !min_count.is_finite() || min_count < 1.0 {
        return Err("The minimum abbreviation count must be finite and at least one.".to_owned());
    }
    if !min_ratio.is_finite() || !(0.0..=1.0).contains(&min_ratio) {
        return Err("The minimum abbreviation ratio must be between zero and one.".to_owned());
    }

    // Ordinary word counts include combining marks and internal hyphens or apostrophes. The shorter
    // abbreviation pattern admits only letters and is checked separately against its left and right neighbours.
    static WORD: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[\p{L}\p{M}]+(?:[-‐‑'’][\p{L}\p{M}]+)*").unwrap());
    static ABBREVIATION: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\p{L}{1,6}\.").unwrap());
    static LETTER_OR_NUMBER: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[\p{L}\p{N}]$").unwrap());
    let mut totals: HashMap<String, usize> = HashMap::new();
    let mut counts: HashMap<String, usize> = HashMap::new();
    for line in lines {
        let line = line.as_ref();
        for word in WORD.find_iter(line) {
            *totals.entry(lowercase_spelling(word.as_str())).or_default() += 1;
        }
        for word in ABBREVIATION.find_iter(line) {
            if line[..word.start()]
                .chars()
                .next_back()
                .is_some_and(|pre| LETTER_OR_NUMBER.is_match(pre.encode_utf8(&mut [0; 4])))
            {
                continue;
            }

            // Inspect the lowercase follower without consuming it. In "prop. fig. applies" both forms may qualify.
            let tail = &line[word.end()..];
            let after = tail.trim_start_matches(horizontal);
            if tail.len() > after.len() && after.chars().next().is_some_and(|ch| classify(ch).lower) {
                let key = lowercase_spelling(&line[word.start()..word.end() - 1]);
                *counts.entry(key).or_default() += 1;
            }
        }
    }

    // Discard suffixes that were never observed as ordinary words, and retain only forms
    // which meet both the frequency and consistency thresholds.
    let mut result: Vec<_> = counts
        .into_iter()
        .filter_map(|(form, count)| {
            let total = *totals.get(&form)?;
            let ratio = count as f64 / total as f64;
            (count as f64 >= min_count && ratio >= min_ratio).then_some(AbbreviationCandidate {
                form,
                count,
                total,
                ratio,
            })
        })
        .collect();
    result.sort_unstable_by(|a, b| {
        b.count.cmp(&a.count).then_with(|| b.ratio.total_cmp(&a.ratio)).then_with(|| a.form.cmp(&b.form))
    });
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::learn_abbreviations;

    #[test]
    fn suggests_adjacent_forms_without_consuming_the_lowercase_follower() {
        let mut lines = vec!["The prop. fig. applies."; 3];
        lines.push("The prop is a flowerpot.");
        let matches = learn_abbreviations(&lines, 3.0, 0.75).unwrap();
        assert_eq!(matches.len(), 2);
        assert_eq!((&matches[0].form[..], matches[0].count, matches[0].total), ("fig", 3, 3));
        assert_eq!((&matches[1].form[..], matches[1].count, matches[1].total), ("prop", 3, 4));
    }

    #[test]
    fn checks_unicode_and_rejects_long_word_suffixes() {
        let lines = ["Éd.\u{a0}élève. jardinière. fleur.", "Éd.\télève. puis 2éd. fleur.", "Éd.\nélève."];
        let matches = learn_abbreviations(&lines, 2.0, 0.5).unwrap();
        assert_eq!(matches.len(), 2);
        assert_eq!((&matches[0].form[..], matches[0].count, matches[0].total), ("élève", 2, 3));
        assert_eq!((&matches[1].form[..], matches[1].count, matches[1].total), ("éd", 2, 4));
        assert!(learn_abbreviations(&["a. b"], f64::NAN, 1.0).is_err());
    }

    #[test]
    fn folds_each_letter_independently_for_word_counts() {
        let matches = learn_abbreviations(&["ΟΣ. word.", "οσ. word.", "İ. word.", "i. word."], 2.0, 1.0).unwrap();
        assert_eq!(matches.iter().map(|m| m.form.as_str()).collect::<Vec<_>>(), ["i", "οσ"]);
    }
}
