//! Character classes and candidate sentence terminals.
//!
//! `Text` indexes a joined paragraph by Unicode character. `classify`, `terminal`, `opener`, and `horizontal` define
//! the character classes; `candidates` returns each run of terminal punctuation (`Run`) outside protected spans.
//! Used only by `sentences` and its submodules.

use std::sync::LazyLock;

use regex::{Regex, RegexSet};

use crate::Petals;

pub(super) fn horizontal(ch: char) -> bool {
    matches!(
        ch,
        '\t' | ' ' | '\u{a0}' | '\u{1680}' | '\u{180e}' | '\u{2000}'
            ..='\u{200a}' | '\u{202f}' | '\u{205f}' | '\u{3000}'
    )
}

pub(super) fn terminal(ch: char) -> bool {
    matches!(ch, '.' | '!' | '?' | '…')
}

// Guillemets («») open and close quotations in French, Russian, and Ukrainian as curly quotes do in English.
pub(super) fn opener(ch: char) -> bool {
    matches!(ch, '“' | '‘' | '«' | '"' | '\'' | '(' | '[' | '{')
}

fn bracket_closer(ch: char) -> bool {
    matches!(ch, ')' | ']' | '}')
}

fn printed_closer(ch: char) -> bool {
    bracket_closer(ch) || matches!(ch, '”' | '’' | '»' | '"' | '\'')
}

fn footnote(ch: char) -> bool {
    matches!(ch, '¹' | '²' | '³' | '⁰' | '⁴'..='⁹')
}

pub(super) fn ends_with_terminal(s: &str) -> bool {
    s.chars().rev().find(|c| !printed_closer(*c)).is_some_and(terminal)
}

#[derive(Clone, Copy, Default)]
pub(super) struct Class {
    pub word: bool,
    pub upper: bool,
    pub lower: bool,
    pub number: bool,
}

pub(super) fn classify(ch: char) -> Class {
    // The Rust case properties also admit certain numerals. Use the same general categories as the R regexes.
    static CATEGORIES: LazyLock<RegexSet> =
        LazyLock::new(|| RegexSet::new([r"^[\p{L}\p{M}\p{N}]$", r"^\p{Lu}$", r"^\p{Ll}$", r"^\p{N}$"]).unwrap());
    if ch.is_ascii() {
        return Class {
            word: ch.is_ascii_alphanumeric(),
            upper: ch.is_ascii_uppercase(),
            lower: ch.is_ascii_lowercase(),
            number: ch.is_ascii_digit(),
        };
    }
    let mut buffer = [0; 4];
    let matches = CATEGORIES.matches(ch.encode_utf8(&mut buffer));
    Class { word: matches.matched(0), upper: matches.matched(1), lower: matches.matched(2), number: matches.matched(3) }
}

pub(super) struct Text<'a> {
    text: &'a str,
    offsets: Vec<usize>,
    pub chars: Vec<char>,
    pub classes: Vec<Class>,
    word_starts: Vec<usize>,
}

impl<'a> Text<'a> {
    pub fn new(text: &'a str) -> Self {
        let (mut offsets, chars): (Vec<_>, Vec<_>) = text.char_indices().unzip();
        offsets.push(text.len());
        let classes: Vec<_> = chars.iter().copied().map(classify).collect();
        let mut word_starts = Vec::with_capacity(chars.len() + 1);
        word_starts.push(0);

        // Store the start of the dotted token ending at each character. Long numeric or initial chains are
        // scanned once, even when each interior period needs a separate audit row.
        for (i, class) in classes.iter().enumerate() {
            let start = if !class.word {
                i + 1
            } else if i > 0 && classes[i - 1].word {
                word_starts[i]
            } else if i > 1 && chars[i - 1] == '.' && classes[i - 2].word {
                word_starts[i - 1]
            } else {
                i
            };
            word_starts.push(start);
        }
        Self { text, offsets, chars, classes, word_starts }
    }

    pub fn slice(&self, start: usize, end: usize) -> &'a str {
        &self.text[self.offsets[start]..self.offsets[end]]
    }

    pub fn word_start(&self, end: usize) -> usize {
        self.word_starts[end]
    }

    pub fn class(&self, at: usize) -> Class {
        self.classes.get(at).copied().unwrap_or_default()
    }

    pub(super) fn char_offset(&self, byte: usize) -> usize {
        self.offsets.binary_search(&byte).expect("regex match ends at a character boundary")
    }
}

#[derive(Clone, Copy)]
struct Span {
    start: usize,
    end: usize,
    rule: &'static str,
}

const WEB: &str = r#"(?-u:\b)(?:https?://|ftp://|www\.)[^\s\u{180e}<>"'“”‘’]+"#;
const EMAIL: &str = r"[\p{L}\p{N}._%+-]+@[\p{L}\p{N}-]+(?:\.[\p{L}\p{N}-]+)+";
const DOI: &str = r"10\.[0-9]{4,9}/[a-z0-9][-._;()/:+%a-z0-9]*";
static PROTECTED: LazyLock<[Regex; 3]> = LazyLock::new(|| {
    [
        Regex::new(&format!("(?i)(?:{WEB}|{EMAIL})")).unwrap(),
        Regex::new(&format!("(?i){DOI}")).unwrap(),
        Regex::new(&format!("(?i)(?:{WEB}|{EMAIL}|{DOI})")).unwrap(),
    ]
});

fn protected_spans(text: &Text<'_>, petals: &Petals) -> Vec<Span> {
    static DOI_HEAD: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^10\.[0-9]{4,9}/").unwrap());
    let mut spans = Vec::new();
    let search = match (petals.has("S_URL_EMAIL"), petals.has("S_DOI")) {
        (true, false) => &PROTECTED[0],
        (false, true) => &PROTECTED[1],
        (true, true) => &PROTECTED[2],
        (false, false) => return spans,
    };

    // Find complete tokens in one scan. A dotted number followed by a slash is a DOI only if it starts
    // outside a word, decimal or underscored identifier. This is the R pattern's negative look-behind.
    let mut from = 0;
    while let Some(hit) = search.find_at(text.text, from) {
        let start = text.char_offset(hit.start());
        let token = hit.as_str();
        let doi = DOI_HEAD.is_match(token);
        if doi && start > 0 && (text.class(start - 1).word || matches!(text.chars[start - 1], '.' | '_')) {
            from = text.offsets[start + 1];
            continue;
        }
        from = hit.end();
        let body =
            token.trim_end_matches(|c| terminal(c) || bracket_closer(c) || footnote(c) || matches!(c, ',' | ';' | ':'));
        spans.push(Span {
            start,
            end: text.char_offset(hit.start() + body.len()),
            rule: if doi { "S_DOI" } else { "S_URL_EMAIL" },
        });
    }
    spans
}

fn containing_span(spans: &[Span], start: usize, end: usize) -> Option<Span> {
    let i = spans.partition_point(|span| span.start <= start);
    i.checked_sub(1).map(|i| spans[i]).filter(|span| end <= span.end)
}

// Pair openings and closings by category. If an outer close skips an unmatched inner opening,
// discard that opening as a possible OCR artefact and preserve the outer pair.
fn pair(
    index: usize,
    opening: Option<usize>,
    closing: Option<usize>,
    stack: &mut Vec<(usize, usize)>,
    pairs: &mut Vec<(usize, usize)>,
) {
    if let Some(i) = closing.and_then(|kind| stack.iter().rposition(|(_, open)| *open == kind)) {
        pairs.push((stack[i].0, index));
        stack.truncate(i);
    } else if let Some(kind) = opening {
        stack.push((index, kind));
    }
}

fn delimiter_pairs(text: &Text<'_>, protected: &[Span]) -> Delimiters {
    const OPEN_BRACKETS: [char; 3] = ['(', '[', '{'];
    const CLOSE_BRACKETS: [char; 3] = [')', ']', '}'];
    // Each opening mark pairs with the closing mark at the same position.
    const OPEN_QUOTES: [char; 5] = ['“', '‘', '«', '"', '\''];
    const CLOSE_QUOTES: [char; 5] = ['”', '’', '»', '"', '\''];
    let mut bracket_stack = Vec::new();
    let mut quote_stack = Vec::new();
    let mut brackets = Vec::new();
    let mut quotes = Vec::new();
    let mut closing_quote = vec![false; text.chars.len()];
    for (i, &ch) in text.chars.iter().enumerate() {
        let open_bracket = OPEN_BRACKETS.iter().position(|&x| x == ch);
        let close_bracket = CLOSE_BRACKETS.iter().position(|&x| x == ch);
        let mut open_quote = OPEN_QUOTES.iter().position(|&x| x == ch);
        let mut close_quote = CLOSE_QUOTES.iter().position(|&x| x == ch);
        if open_bracket.or(close_bracket).or(open_quote).or(close_quote).is_none() {
            continue;
        }
        if containing_span(protected, i, i + 1).is_some() {
            continue;
        }
        pair(i, open_bracket, close_bracket, &mut bracket_stack, &mut brackets);

        // An apostrophe between word characters is part of the word. For straight quotes,
        // whitespace and adjacent words supply separate evidence about opening or closing.
        let left = i.checked_sub(1).map(|j| text.chars[j]);
        let left_word = i.checked_sub(1).is_some_and(|j| text.class(j).word);
        let right_word = text.class(i + 1).word;
        let apostrophe = matches!(ch, '\'' | '‘' | '’') && left_word && right_word;
        let straight = matches!(ch, '"' | '\'');
        if apostrophe || (straight && left_word) {
            open_quote = None;
        }
        if apostrophe || (straight && left.is_some_and(horizontal) && right_word) {
            close_quote = None;
        }
        pair(i, open_quote, close_quote, &mut quote_stack, &mut quotes);
        closing_quote[i] = !apostrophe && (matches!(ch, '”' | '’' | '»') || (straight && !right_word));
    }
    // A matched opener takes priority over the fallback for an orphaned straight quote.
    for &(open, close) in &quotes {
        closing_quote[open] = false;
        closing_quote[close] = true;
    }
    Delimiters { brackets, quotes, closing_quote }
}

struct Delimiters {
    brackets: Vec<(usize, usize)>,
    quotes: Vec<(usize, usize)>,
    closing_quote: Vec<bool>,
}

fn enclosed_boundaries(size: usize, pairs: &[(usize, usize)]) -> Vec<bool> {
    // A boundary lies inside when it follows the opening mark and does not include the closing mark.
    // Accumulate start/end events once so candidates inside deeply nested quotation remain inexpensive.
    let mut events = vec![0_i32; size + 1];
    for &(open, close) in pairs {
        events[open + 1] += 1;
        events[close + 1] -= 1;
    }
    let mut depth = 0;
    events
        .into_iter()
        .map(|event| {
            depth += event;
            depth > 0
        })
        .collect()
}

#[derive(Clone, Copy)]
pub(super) struct Run {
    pub pos: usize,
    pub punct_end: usize,
    pub end: usize,
    pub closer: bool,
    pub quote_closer: bool,
    pub bracket_inside: bool,
    pub quote_inside: bool,
    pub protected_rule: Option<&'static str>,
}

fn spaced_end(chars: &[char], pos: usize) -> Option<usize> {
    // Spaced ellipses have three or four dots and at least one gap before a dot. Test the longest viable
    // match first, emulating the greedy repetition and the final negative look-ahead for another dot.
    if chars[pos] != '.' {
        return None;
    }
    let mut stops = [0; 4];
    stops[0] = pos + 1;
    let mut count = 1;
    let mut spaced = false;
    while count < stops.len() {
        let after = stops[count - 1];
        let mut next = after;
        while chars.get(next).is_some_and(|&ch| horizontal(ch)) {
            next += 1;
        }
        if chars.get(next) != Some(&'.') {
            break;
        }
        spaced |= next != after;
        stops[count] = next + 1;
        count += 1;
    }
    let end = stops[2..count.max(2)].iter().rev().copied().find(|&at| chars.get(at) != Some(&'.'))?;
    if !spaced {
        // The look-ahead can see a spaced dot beyond the four dots consumed by the match.
        let mut next = end;
        while chars.get(next).is_some_and(|&ch| horizontal(ch)) {
            next += 1;
        }
        if next == end || chars.get(next) != Some(&'.') {
            return None;
        }
    }
    Some(end + chars[end..].iter().take_while(|&&ch| matches!(ch, '!' | '?' | '…')).count())
}

fn punctuation_end(chars: &[char], pos: usize) -> usize {
    spaced_end(chars, pos).unwrap_or_else(|| pos + chars[pos..].iter().take_while(|&&ch| terminal(ch)).count())
}

pub(super) fn candidates(text: &Text<'_>, petals: &Petals) -> Vec<Run> {
    let protected = protected_spans(text, petals);
    let delimiters = delimiter_pairs(text, &protected);
    let brackets = enclosed_boundaries(text.chars.len(), &delimiters.brackets);
    let quotes = petals.has("S_QUOTE_GROUP").then(|| enclosed_boundaries(text.chars.len(), &delimiters.quotes));
    let mut runs = Vec::new();
    let mut pos = 0;
    while pos < text.chars.len() {
        if !terminal(text.chars[pos]) {
            pos += 1;
            continue;
        }
        let punct_end = punctuation_end(&text.chars, pos);

        // Extend across closing marks and superscript footnotes. Resume punctuation search at punct_end
        // instead of end, exactly as candidate discovery does before extending a match.
        let mut end = punct_end;
        let (mut closer, mut quote_closer) = (false, false);
        while let Some(&c) = text.chars.get(end) {
            // French typography sets a no-break space before a closing guillemet («…\u{a0}»): that space and the
            // closing mark still belong to the run. An ordinary space before a closer is left to S_SEPARATED_CLOSER.
            let mut at = end;
            if matches!(c, '\u{a0}' | '\u{202f}') && delimiters.closing_quote.get(end + 1) == Some(&true) {
                at = end + 1;
            }
            let c = text.chars[at];
            let quote = delimiters.closing_quote[at];
            let bracket = bracket_closer(c);
            if !(quote || bracket || footnote(c)) {
                break;
            }
            closer |= quote || bracket;
            quote_closer |= quote;
            end = at + 1;
        }
        runs.push(Run {
            pos,
            punct_end,
            end,
            closer,
            quote_closer,
            bracket_inside: brackets[end],
            quote_inside: quotes.as_ref().is_some_and(|enclosed| enclosed[end]),
            protected_rule: containing_span(&protected, pos, punct_end).map(|span| span.rule),
        });
        pos = punct_end;
    }
    runs
}

pub(super) fn terminal_position(chars: &[char]) -> Option<usize> {
    // With only the compulsory paragraph anchor enabled, inspect the terminal punctuation cluster.
    let end = chars.iter().rposition(|&c| !printed_closer(c) && !footnote(c))? + 1;
    if !terminal(chars[end - 1]) {
        return None;
    }
    let contiguous = chars[..end].iter().rposition(|&c| !terminal(c)).map_or(0, |i| i + 1);
    let region = chars[..contiguous].iter().rposition(|&c| c != '.' && !horizontal(c)).map_or(0, |i| i + 1);
    (region..contiguous).find(|&i| chars[i] == '.' && spaced_end(chars, i) == Some(end)).or(Some(contiguous))
}
