//! Synthetic hard-wrap fixtures for tests and evaluation.
//!
//! `hard_wrap` greedily wraps gold paragraphs with the width, indentation, page-break, and hyphenation policies of the
//! R fixture generator, using a seeded random sequence. The `HardWrapped` result keeps the known paragraph starts and
//! each `WrappedHyphen` decision at its source coordinates, for comparison with the reflow audit. It is independent of
//! the reflow cascade.

use std::sync::LazyLock;

use regex::Regex;

use crate::ParagraphMode;

/// Options for generating physical wrap fixtures. The seed belongs to this run, independent of the host.
#[derive(Clone, Debug)]
pub struct HardWrapOptions {
    pub width: Vec<usize>,
    pub justify: bool,
    pub hyphenate: f64,
    pub paragraphs: ParagraphMode,
    pub indent: usize,
    pub hanging: usize,
    pub page_length: usize,
    pub page_marker: Vec<String>,
    pub seed: u64,
}

impl Default for HardWrapOptions {
    fn default() -> Self {
        Self {
            width: vec![72],
            justify: false,
            hyphenate: 0.0,
            paragraphs: ParagraphMode::Blank,
            indent: 0,
            hanging: 0,
            page_length: 0,
            page_marker: vec!["\x0c".to_owned()],
            seed: 1,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HyphenKind {
    Discretionary,
    Compound,
}

/// A known hyphen break at a one-based character column of a one-based physical line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WrappedHyphen {
    pub line: usize,
    pub column: usize,
    pub word: String,
    pub kind: HyphenKind,
}

/// Physical lines with their known paragraph starts and hyphen decisions.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HardWrapped {
    pub lines: Vec<String>,
    pub paragraph_starts: Vec<usize>,
    pub hyphens: Vec<WrappedHyphen>,
}

struct BodyLine {
    text: String,
    start: bool,
    hyphen: Option<(String, HyphenKind)>,
}

static LETTER: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\p{L}$").expect("Unicode letter pattern"));
// PCRE's horizontal and vertical whitespace also include the Mongolian vowel separator (U+180E).
static WORD_GAP: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[\s\u{180e}]+").expect("word separator"));
const PARAGRAPH_MARGIN: &[char] = &[' ', '\t', '\r', '\n'];

fn letter(ch: char) -> bool {
    LETTER.is_match(ch.encode_utf8(&mut [0; 4]))
}

fn body_line(words: &mut Vec<String>, margin: usize, width: usize, justify: bool) -> String {
    let count = words.len();
    let mut line = " ".repeat(margin);
    let used = margin + words.iter().map(|word| word.chars().count()).sum::<usize>() + count.saturating_sub(1);
    let padding = if justify && count > 1 { width.saturating_sub(used) } else { 0 };
    let gaps = count.saturating_sub(1).max(1);

    // Advance through the gaps from the left so the earliest ones receive any remaining padding.
    for (i, word) in words.drain(..).enumerate() {
        if i > 0 {
            let places = 1 + padding / gaps + usize::from(i <= padding % gaps);
            line.extend(std::iter::repeat_n(' ', places));
        }
        line.push_str(&word);
    }
    line
}

fn wrap_break(word: &str, room: usize) -> Option<(String, &str, HyphenKind)> {
    let chars: Vec<_> = word.char_indices().collect();
    let size = chars.len();

    // Find the last existing hyphen that fits, using character indices for the width and byte indices to slice.
    for (i, pair) in chars.windows(3).enumerate().rev() {
        let cut = i + 2;
        if pair[1].1 == '-' && cut >= 3 && cut <= room && size - cut >= 2 && letter(pair[0].1) && letter(pair[2].1) {
            let offset = pair[2].0;
            return Some((word[..offset].to_owned(), &word[offset..], HyphenKind::Compound));
        }
    }

    // Leave room for the inserted hyphen and require letters on either side of the break.
    let cut = room.saturating_sub(1);
    if word.contains('-') || cut < 2 || size < cut.saturating_add(3) {
        return None;
    }
    if !letter(chars[0].1) || !letter(chars[1].1) || !letter(chars[cut - 1].1) || !letter(chars[cut].1) {
        return None;
    }
    let offset = chars[cut].0;
    Some((format!("{}-", &word[..offset]), &word[offset..], HyphenKind::Discretionary))
}

// A small per-run generator supplies reproducible decisions without relying on R's global RNG or another crate.
fn draw_unit(seed: &mut u64) -> f64 {
    *seed = seed.wrapping_add(0x9e3779b97f4a7c15);
    let mut mixed = *seed;
    mixed = (mixed ^ (mixed >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
    mixed = (mixed ^ (mixed >> 27)).wrapping_mul(0x94d049bb133111eb);
    ((mixed ^ (mixed >> 31)) >> 11) as f64 / (1_u64 << 53) as f64
}

fn append_page(lines: &mut Vec<String>, options: &HardWrapOptions, used: &mut usize, page: &mut usize) {
    *used += 1;
    if options.page_length > 0 && *used == options.page_length {
        *page += 1;
        lines.extend(options.page_marker.iter().map(|mark| mark.replace("%d", &page.to_string())));
        *used = 0;
    }
}

/// Greedily wrap gold text with the same width, indentation, and break policies as the R fixture generator.
///
/// Using the same seed reproduces Rust runs. The random sequence is independent of R's global generator.
pub fn hard_wrap(input: &[String], options: &HardWrapOptions) -> Result<HardWrapped, String> {
    // The Rust types already enforce whole-number counts. Check width, probability, and mode before wrapping.
    if options.width.is_empty() || options.width.iter().any(|&width| width <= options.indent.max(options.hanging)) {
        return Err("width must contain whole numbers greater than both indent and hanging.".into());
    }
    if !(0.0..=1.0).contains(&options.hyphenate) {
        return Err("hyphenate must be a probability between 0 and 1.".into());
    }
    if options.paragraphs == ParagraphMode::Both {
        return Err("hard_wrap paragraphs must be blank or indent.".into());
    }
    if options.page_marker.is_empty() {
        return Err("page_marker must contain at least one line.".into());
    }

    // R's trimws() recognises the four margin characters when finding separators. Other Unicode whitespace,
    // such as a form feed or a non-breaking space, counts as a word gap inside a paragraph.
    let paragraphs =
        input.split(|line| line.trim_matches(PARAGRAPH_MARGIN).is_empty()).filter(|group| !group.is_empty());

    // Fill each body line. Keep the whole word for the answer even after a break shortens the working remainder.
    let mut body = Vec::new();
    let mut rng = options.seed;
    for (p, paragraph) in paragraphs.enumerate() {
        // Match strsplit(): a leading non-margin word gap leaves an empty first item, a trailing one leaves none.
        let text = paragraph.join(" ");
        let mut words: Vec<_> = WORD_GAP.split(text.trim_matches(PARAGRAPH_MARGIN)).collect();
        if words.last() == Some(&"") {
            words.pop();
        }
        let width = options.width[p % options.width.len()];
        let mut current = Vec::new();
        let mut first = true;
        let mut used = 0;
        let mut i = 0;
        let mut remaining = words[0];
        let flush = |body: &mut Vec<BodyLine>, current: &mut Vec<String>, first: &mut bool, last: bool, hyphen| {
            let margin = if *first { options.indent } else { options.hanging };
            let text = body_line(current, margin, width, options.justify && !last);
            body.push(BodyLine { text, start: *first, hyphen });
            *first = false;
        };

        while i < words.len() {
            let margin = if first { options.indent } else { options.hanging };
            let room = (width - margin).saturating_sub(used + usize::from(!current.is_empty()));
            let length = remaining.chars().count();
            if length <= room {
                used += length + usize::from(!current.is_empty());
                current.push(remaining.to_owned());
            } else {
                // Only an overflowing word uses the probability. Try its compound break before an inserted hyphen.
                if options.hyphenate > 0.0
                    && draw_unit(&mut rng) < options.hyphenate
                    && let Some((left, right, kind)) = wrap_break(remaining, room)
                {
                    current.push(left);
                    flush(&mut body, &mut current, &mut first, false, Some((words[i].to_owned(), kind)));
                    remaining = right;
                    used = 0;
                    continue;
                }
                if !current.is_empty() {
                    flush(&mut body, &mut current, &mut first, false, None);
                    used = 0;
                    continue;
                }

                // An indivisible word wider than the whole line overflows on a line of its own.
                current.push(remaining.to_owned());
                flush(&mut body, &mut current, &mut first, i + 1 == words.len(), None);
            }

            i += 1;
            if let Some(word) = words.get(i) {
                remaining = word;
            }
        }
        if !current.is_empty() {
            flush(&mut body, &mut current, &mut first, true, None);
        }
    }

    // Add each separator and page marker in output order so their positions are reflected in the answer key.
    let mut result = HardWrapped::default();
    let (mut used, mut page) = (0, 0);
    for line in body {
        if line.start && !result.lines.is_empty() && options.paragraphs == ParagraphMode::Blank {
            result.lines.push(String::new());
            append_page(&mut result.lines, options, &mut used, &mut page);
        }
        let number = result.lines.len() + 1;
        if line.start {
            result.paragraph_starts.push(number);
        }
        if let Some((word, kind)) = line.hyphen {
            result.hyphens.push(WrappedHyphen { line: number, column: line.text.chars().count(), word, kind });
        }
        result.lines.push(line.text);
        append_page(&mut result.lines, options, &mut used, &mut page);
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::paragraphs::physical_lines;

    fn wrap(input: &str, options: HardWrapOptions) -> HardWrapped {
        hard_wrap(&physical_lines(input), &options).unwrap()
    }

    #[test]
    fn ragged_lines_fill_greedily_and_keep_paragraph_starts() {
        let input = "The rose took the chair. The iris raised a point of order.\n\nThe daisy started afresh.";
        let r = wrap(input, HardWrapOptions { width: vec![24], ..HardWrapOptions::default() });
        assert_eq!(
            r.lines,
            ["The rose took the chair.", "The iris raised a point", "of order.", "", "The daisy started", "afresh.",]
        );
        assert_eq!(r.paragraph_starts, [1, 5]);
        assert!(r.hyphens.is_empty());
    }

    #[test]
    fn hard_wrap_keeps_non_margin_whitespace_inside_the_r_paragraph() {
        let options = HardWrapOptions::default();
        assert_eq!(wrap("One\n\x0c\nTwo", options.clone()).lines, ["One Two"]);
        assert_eq!(wrap("One\n\u{a0}\nTwo", options.clone()).lines, ["One Two"]);
        assert_eq!(wrap("\u{a0}One\nTwo", options.clone()).lines, [" One Two"]);
        let result = wrap("\x0c\n\nTwo", options);
        assert_eq!(result.lines, ["", "", "Two"]);
        assert_eq!(result.paragraph_starts, [1, 3]);
    }

    #[test]
    fn known_discretionary_and_compound_breaks_keep_the_whole_word() {
        let r = wrap(
            "Internationalisation matters",
            HardWrapOptions { width: vec![10], hyphenate: 1.0, ..HardWrapOptions::default() },
        );
        assert_eq!(r.lines, ["Internati-", "onalisation", "matters"]);
        assert_eq!(
            r.hyphens,
            [WrappedHyphen {
                line: 1,
                column: 10,
                word: "Internationalisation".into(),
                kind: HyphenKind::Discretionary,
            }]
        );

        let r =
            wrap("A well-known fact", HardWrapOptions { width: vec![8], hyphenate: 1.0, ..HardWrapOptions::default() });
        assert_eq!(r.lines, ["A well-", "known", "fact"]);
        assert_eq!(
            r.hyphens,
            [WrappedHyphen { line: 1, column: 7, word: "well-known".into(), kind: HyphenKind::Compound }]
        );
    }

    #[test]
    fn justification_and_indentation_respect_the_requested_width() {
        let aligned =
            wrap("aa bb cc dd ee", HardWrapOptions { width: vec![9], justify: true, ..HardWrapOptions::default() });
        assert_eq!(aligned.lines, ["aa  bb cc", "dd ee"]);

        let indented = wrap(
            "aa bb cc dd\n\nee ff",
            HardWrapOptions {
                width: vec![8],
                indent: 2,
                paragraphs: ParagraphMode::Indent,
                ..HardWrapOptions::default()
            },
        );
        assert_eq!(indented.lines, ["  aa bb", "cc dd", "  ee ff"]);
        assert_eq!(indented.paragraph_starts, [1, 3]);

        let hanging = wrap("aa bb cc dd", HardWrapOptions { width: vec![8], hanging: 3, ..HardWrapOptions::default() });
        assert_eq!(hanging.lines, ["aa bb cc", "   dd"]);
    }

    #[test]
    fn varied_widths_page_markers_and_overflow_have_their_original_order() {
        let varied = wrap("aa bb\n\ncc dd", HardWrapOptions { width: vec![2, 5], ..HardWrapOptions::default() });
        assert_eq!(varied.lines, ["aa", "bb", "", "cc dd"]);

        let paged = wrap(
            "aa\n\nbb\n\ncc",
            HardWrapOptions {
                width: vec![5],
                page_length: 2,
                page_marker: vec!["- %d -".into()],
                ..HardWrapOptions::default()
            },
        );
        assert_eq!(paged.lines, ["aa", "", "- 1 -", "bb", "", "- 2 -", "cc"]);
        assert_eq!(paged.paragraph_starts, [1, 4, 7]);

        let overflow =
            wrap("tiny extraordinarily long", HardWrapOptions { width: vec![6], ..HardWrapOptions::default() });
        assert_eq!(overflow.lines, ["tiny", "extraordinarily", "long"]);
        assert_eq!(wrap("   \n", HardWrapOptions::default()), HardWrapped::default());
    }

    #[test]
    fn probability_and_seed_are_reproducible() {
        let input = "Characteristically unpredictable hyphenation demonstrates reproducibility admirably.";
        let options = HardWrapOptions { width: vec![15], hyphenate: 0.5, seed: 42, ..HardWrapOptions::default() };
        assert_eq!(wrap(input, options.clone()), wrap(input, options));
        assert!(hard_wrap(&["a".into()], &HardWrapOptions { hyphenate: 2.0, ..HardWrapOptions::default() }).is_err());
    }
}
