//! Descriptive wrap profile of the original input.
//!
//! `wrap_profile` measures the physical lines (counts, widths, quantiles, modal widths, line-end hyphens) into the
//! `WrapProfile` reported with every `ReflowResult`. It makes no reflow decisions.

use std::cmp::Reverse;
use std::collections::BTreeMap;

use crate::paragraphs::{physical_lines, whitespace};

/// Descriptive measurements of the original physical lines, with one-based source line numbers.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WrapProfile {
    pub lines: usize,
    pub nonblank: usize,
    pub paragraphs: usize,
    pub paragraph_end_lines: Vec<usize>,
    pub interior_lines: usize,
    pub widths: Vec<usize>,
    /// Observed-width quantiles at 0, 10, 25, 50, 75, 90, and 100 per cent.
    pub width_quantiles: [Option<usize>; 7],
    /// Up to five (width, count) pairs, most frequent first and wider first on a tie.
    pub modal_widths: Vec<(usize, usize)>,
    pub line_end_hyphens: usize,
    pub hyphen_lines: Vec<usize>,
}

/// Measure physical line widths. Indentation contributes to widths, whereas trailing whitespace does not.
pub fn wrap_profile(lines: &[String]) -> WrapProfile {
    // R joins its character vector before expanding embedded and terminal line breaks. Already separated
    // lines can be borrowed unless joining the vector would remove its final empty element.
    let expanded;
    let lines = if lines.last().is_some_and(String::is_empty) || lines.iter().any(|line| line.contains(['\n', '\r'])) {
        expanded = physical_lines(&lines.join("\n"));
        expanded.as_slice()
    } else {
        lines
    };
    let mut profile = WrapProfile { lines: lines.len(), ..WrapProfile::default() };
    let mut frequency = BTreeMap::new();

    for (i, text) in lines.iter().enumerate() {
        let visible = text.trim_end_matches(whitespace);
        if visible.is_empty() {
            continue;
        }
        profile.nonblank += 1;
        if visible.ends_with(['-', '\u{2010}', '\u{2011}', '\u{ad}']) {
            profile.hyphen_lines.push(i + 1);
        }

        // A blank line or the end of the document closes a paragraph for this diagnostic.
        if lines.get(i + 1).is_none_or(|next| next.trim_end_matches(whitespace).is_empty()) {
            profile.paragraph_end_lines.push(i + 1);
            continue;
        }
        let width = visible.chars().count();
        profile.widths.push(width);
        *frequency.entry(width).or_insert(0) += 1;
    }

    profile.paragraphs = profile.paragraph_end_lines.len();
    profile.interior_lines = profile.widths.len();
    profile.line_end_hyphens = profile.hyphen_lines.len();
    profile.modal_widths = frequency.into_iter().collect();
    profile.modal_widths.sort_unstable_by_key(|&(width, count)| (Reverse(count), Reverse(width)));
    profile.modal_widths.truncate(5);

    // Type 1 quantiles are observed widths at the ceiling of the desired rank, without interpolation.
    let mut sorted = profile.widths.clone();
    sorted.sort_unstable();
    if !sorted.is_empty() {
        for (i, percent) in [0_u128, 10, 25, 50, 75, 90, 100].into_iter().enumerate() {
            let rank = (sorted.len() as u128 * percent).div_ceil(100).max(1) as usize;
            profile.width_quantiles[i] = Some(sorted[rank - 1]);
        }
    }
    profile
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::paragraphs::physical_lines;

    #[test]
    fn width_profile_records_interior_widths_quantiles_and_hyphens() {
        let text = concat!(
            "    First paragraph is spread\n",
            "over two physical lines.\n\n",
            "The next one is hyphen-\n",
            "ated here. It ends here.",
        );
        let p = wrap_profile(&physical_lines(text));
        assert_eq!((p.lines, p.nonblank, p.paragraphs, p.interior_lines), (5, 4, 2, 2));
        assert_eq!(p.paragraph_end_lines, [2, 5]);
        assert_eq!(p.widths, [29, 23]);
        assert_eq!(p.width_quantiles[0], Some(23));
        assert_eq!(p.width_quantiles[3], Some(23));
        assert_eq!(p.width_quantiles[6], Some(29));
        assert_eq!(p.modal_widths, [(29, 1), (23, 1)]);
        assert_eq!(p.line_end_hyphens, 1);
        assert_eq!(p.hyphen_lines, [4]);
    }

    #[test]
    fn form_feeds_are_blank_and_trailing_spaces_do_not_contribute_to_width() {
        let p = wrap_profile(&physical_lines("ab  \r\ncd\r\n\x0c\r\nef"));
        assert_eq!(p.lines, 4);
        assert_eq!(p.paragraph_end_lines, [2, 4]);
        assert_eq!(p.widths, [2]);
        assert_eq!(wrap_profile(&[]), WrapProfile::default());
    }

    #[test]
    fn public_profile_expands_embedded_breaks_without_counting_a_final_empty_element() {
        let input = ["ab  \r\ncd\n\x0c\nef".into(), String::new()];
        let p = wrap_profile(&input);
        assert_eq!((p.lines, p.nonblank, p.paragraphs), (4, 3, 2));
        assert_eq!(p.widths, [2]);
        assert_eq!(wrap_profile(&[String::new()]), WrapProfile::default());
    }
}
