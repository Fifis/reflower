//! Document structure and OCR evidence around the main cascade; mostly extended rules.
//!
//! Before grouping, `prepare` protects literal layout (`F_LITERAL_BLOCK`) and column layouts (`O_COLUMN_LAYOUT`),
//! omits running heads (`O_PAGE_HEAD`), marks headings (`P_HEADING`), and flags glyph confusions (`O_CONFUSION`),
//! returning `Notice`s that `record` adds to the audit once paragraph groups are known. Within each group,
//! `punctuation_controls` protects punctuation in inline maths, TeX spacing, and OCR stops, and `missing_terminals`
//! infers an unpunctuated sentence boundary (`S_MISSING_TERMINAL`) for `sentences`.

use std::collections::BTreeMap;
use std::ops::Range;
use std::sync::LazyLock;

use regex::Regex;

use crate::{Audit, Boundaries, Decision, Joined, Lexicon, Line, Options, Petals, Source, paragraphs::whitespace};
use crate::languages::LanguageProfile;

pub(crate) struct Notice {
    line: usize,
    column: usize,
    decision: Decision,
    context: String,
}

fn notice(line: usize, column: usize, decision: Decision, text: &str) -> Notice {
    Notice { line, column, decision, context: text.chars().take(140).collect() }
}

pub(crate) fn prepare(
    original: &[String],
    lines: &mut [Line],
    options: &Options,
    petals: &Petals,
    lexicon: &dyn Lexicon,
    audit: &mut Audit,
) -> Result<Vec<Notice>, String> {
    let mut notices = Vec::new();
    // Flowed mail already has authoritative source boundaries, so layout recovery applies to ordinary input.
    if !options.flowed {
        if petals.has("F_LITERAL_BLOCK") {
            literal_blocks(original, lines, &mut notices);
        }
        if options.markdown && petals.has("F_MARKDOWN_LITERAL") {
            markdown_literals(original, lines, &mut notices);
        }
        if options.html && petals.has("F_HTML_LITERAL") {
            html_literals(original, lines, &mut notices);
        }
        if options.latex && petals.has("F_LATEX_LITERAL") {
            latex_literals(original, lines, &mut notices);
        }
        if petals.has("O_COLUMN_LAYOUT") {
            column_blocks(original, lines, options.tab_width, &mut notices);
        }
        if petals.has("O_PAGE_HEAD") {
            page_heads(original, lines, &mut notices, audit)?;
        }
        if petals.has("P_HEADING") {
            headings(lines, petals.profile());
        }
    }
    if petals.has("O_CONFUSION") && lexicon.available() {
        flag_confusions(original, lines, lexicon, &mut notices);
    }
    Ok(notices)
}

pub(crate) fn record(notices: Vec<Notice>, groups: &[Vec<usize>], audit: &mut Audit) -> Result<(), String> {
    for item in notices {
        // An omitted heading belongs to the first surviving paragraph at or after its original line.
        let group = groups.partition_point(|ids| ids.last().is_some_and(|&last| last < item.line));
        let source = Source { line: item.line + 1, column: item.column };
        audit.record((group + 1).min(groups.len()), source, item.decision, item.context)?;
    }
    Ok(())
}

fn protect(
    span: Range<usize>,
    rule: &'static str,
    detail: &str,
    original: &[String],
    lines: &mut [Line],
    out: &mut Vec<Notice>,
) {
    let start = span.start;
    let size = span.len();
    for line in &mut lines[span] {
        line.literal = Some(start);
    }
    let decision =
        Decision::new("literal", rule, "keep", "", rule == "O_COLUMN_LAYOUT", format!("{detail}; {size} lines"));
    out.push(notice(start, 1, decision, &original[start]));
}

fn fence(text: &str) -> Option<(u8, usize, &str)> {
    let line = text.trim_start_matches(' ');
    if text.len() - line.len() > 3 {
        return None;
    }
    let glyph = *line.as_bytes().first()?;
    let width = line.bytes().take_while(|&ch| ch == glyph).count();
    (matches!(glyph, b'`' | b'~') && width >= 3).then(|| (glyph, width, &line[width..]))
}

fn table_separator(text: &str) -> bool {
    let text = text.trim();
    text.contains('|')
        && text.trim_matches('|').split('|').all(|cell| {
            let cell = cell.trim().trim_matches(':');
            cell.len() >= 3 && cell.bytes().all(|ch| ch == b'-')
        })
}

fn grid_border(text: &str) -> bool {
    let text = text.trim();
    text.starts_with('+') && text.ends_with('+') && text.contains('-') && text.bytes().all(|b| b"+-=".contains(&b))
}

fn literal_blocks(original: &[String], lines: &mut [Line], out: &mut Vec<Notice>) {
    static YAML_KEY: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[A-Za-z_][A-Za-z0-9_-]*\s*:").unwrap());
    let mut i = 0;
    let first = original.iter().position(|line| !line.trim().is_empty());
    while i < original.len() {
        let text = original[i].trim();
        let remaining = &original[i + 1..];
        // An opening code fence keeps through the closing fence or EOF, including empty lines.
        let block = if let Some((glyph, width, _)) = fence(&original[i]) {
            let close = remaining.iter().position(|line| {
                fence(line).is_some_and(|(ch, length, rest)| ch == glyph && length >= width && rest.trim().is_empty())
            });
            Some((close.map_or(original.len(), |at| i + at + 2), "Markdown code fence"))
        } else if Some(i) == first && text.trim_start_matches('\u{feff}') == "---" {
            // A key and closing marker distinguish YAML front matter from a prose thematic break.
            remaining.iter().position(|line| matches!(line.trim(), "---" | "...")).and_then(|at| {
                remaining[..at].iter().any(|line| YAML_KEY.is_match(line)).then_some((i + at + 2, "YAML front matter"))
            })
        } else if matches!(text, "$$" | "\\[") {
            let closing = if text == "$$" { "$$" } else { "\\]" };
            remaining.iter().position(|line| line.trim() == closing).map(|at| (i + at + 2, "Display mathematics"))
        } else if text.contains('|') && remaining.first().is_some_and(|line| table_separator(line)) {
            let rows = remaining.iter().take_while(|line| line.contains('|')).count();
            Some((i + rows + 1, "Markdown pipe table"))
        } else if grid_border(text) && remaining.first().is_some_and(|line| line.trim_start().starts_with('|')) {
            let rows =
                remaining.iter().take_while(|line| grid_border(line) || line.trim_start().starts_with('|')).count();
            Some((i + rows + 1, "Plain-text grid table"))
        } else {
            None
        };
        if let Some((end, kind)) = block {
            protect(i..end, "F_LITERAL_BLOCK", kind, original, lines, out);
            i = end;
        } else {
            i += 1;
        }
    }
}

/// Markdown blocks that are not prose to rejoin (`F_MARKDOWN_LITERAL`), after the fences, tables, and front matter of
/// `literal_blocks`: a heading «# …», a thematic break «***» or setext underline «===», a reference definition
/// «[label]: address», an HTML block (from a line opening with a tag or comment to the next blank line), and indented
/// code (lines indented by four columns after a blank line, outside a list, with the blank lines between them). Each
/// pattern allows quotation markers before the construct. A list item's indented paragraph is not code: `in_list`
/// follows whether the last block began with a list marker.
fn markdown_literals(original: &[String], lines: &mut [Line], out: &mut Vec<Notice>) {
    // Groups: none. `(?:>[ \t]?)*` admits quotation markers; `[ \t]{0,3}` the indentation CommonMark allows.
    static HEADING: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"^[ \t]{0,3}(?:>[ \t]?)*[ \t]{0,3}#{1,6}(?:[ \t]|$)").unwrap());
    static BREAK: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"^[ \t]{0,3}(?:>[ \t]?)*[ \t]{0,3}(?:(?:[-*_][ \t]*){3,}|=+[ \t]*|-+[ \t]*)$").unwrap()
    });
    static DEFINITION: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"^[ \t]{0,3}(?:>[ \t]?)*[ \t]{0,3}\[[^\]]+\]:[ \t]*\S").unwrap());
    static HTML: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"^[ \t]{0,3}(?:>[ \t]?)*[ \t]{0,3}<(?:[A-Za-z][A-Za-z0-9-]*|/[A-Za-z]|!--)").unwrap()
    });
    static ITEM: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"^[ \t]*(?:>[ \t]?)*[ \t]*(?:[-+*]|\d{1,9}[.)])(?:[ \t]|$)").unwrap());
    let blank = |i: usize| original[i].trim().is_empty();
    let indented = |line: &str| line.starts_with('\t') || line.starts_with("    ");
    let mut in_list = false;
    let mut i = 0;
    while i < original.len() {
        let line = &original[i];
        if lines[i].literal.is_some() || blank(i) {
            i += 1;
            continue;
        }
        let after_blank = i == 0 || blank(i - 1);
        let block = if HEADING.is_match(line) {
            Some((i + 1, "Markdown heading"))
        } else if BREAK.is_match(line) {
            Some((i + 1, "Markdown thematic break or heading underline"))
        } else if DEFINITION.is_match(line) {
            Some((i + 1, "Markdown reference definition"))
        } else if after_blank && HTML.is_match(line) {
            let end =
                (i..original.len()).find(|&at| blank(at) || lines[at].literal.is_some()).unwrap_or(original.len());
            Some((end, "Markdown HTML block"))
        } else if after_blank && !in_list && indented(line) {
            // Through the last indented line before a line that is neither indented nor blank.
            let mut end = i + 1;
            for at in i + 1..original.len() {
                if lines[at].literal.is_some() || !(blank(at) || indented(&original[at])) {
                    break;
                }
                if !blank(at) {
                    end = at + 1;
                }
            }
            Some((end, "Markdown indented code"))
        } else {
            None
        };
        let unindented = !line.starts_with([' ', '\t']);
        if let Some((end, kind)) = block {
            protect(i..end, "F_MARKDOWN_LITERAL", kind, original, lines, out);
            in_list &= !unindented;
            i = end;
            continue;
        }
        // A list begins at a marker and lasts while blocks are indented or are further items; an unindented line
        // after a blank line, or an unindented quotation, ends it (a lazy continuation line does not).
        if ITEM.is_match(line) {
            in_list = true;
        } else if unindented && (after_blank || line.starts_with('>')) {
            in_list = false;
        }
        i += 1;
    }
}

/// HTML that is not prose to rejoin (`F_HTML_LITERAL`): an element whose content keeps its lines or is no prose,
/// `<pre>`, `<textarea>`, `<script>`, `<style>`, or `<table>`, from the line of its opening tag through the line of its
/// closing tag (or the end of the text), and a comment that does not close on the line where it opens. Other tags
/// stay in the prose they mark up; `formats::convert` removes them if another output format is chosen.
fn html_literals(original: &[String], lines: &mut [Line], out: &mut Vec<Notice>) {
    // Group 1: the element's name. Case is ignored, as in HTML; `\b` keeps `<prefix>` from passing for `<pre>`.
    static OPENING: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?i)<(pre|textarea|script|style|table)\b").unwrap());
    // The first line at or after `from` that contains `needle` (compared in lower case), or the end of the text.
    let through = |from: usize, needle: &str| {
        let found = (from..original.len()).find(|&at| original[at].to_ascii_lowercase().contains(needle));
        found.map_or(original.len(), |at| at + 1)
    };
    let mut i = 0;
    while i < original.len() {
        let line = &original[i];
        if lines[i].literal.is_some() {
            i += 1;
            continue;
        }
        let block = if let Some(caps) = OPENING.captures(line) {
            let closing = format!("</{}", caps[1].to_ascii_lowercase());
            let after = line[caps.get(0).unwrap().end()..].to_ascii_lowercase();
            let end = if after.contains(&closing) { i + 1 } else { through(i + 1, &closing) };
            Some((end, format!("HTML <{}> element", caps[1].to_ascii_lowercase())))
        } else if let Some(start) = line.find("<!--") {
            (!line[start..].contains("-->")).then(|| (through(i + 1, "-->"), String::from("HTML comment")))
        } else {
            None
        };
        if let Some((end, kind)) = block {
            protect(i..end, "F_HTML_LITERAL", &kind, original, lines, out);
            i = end;
        } else {
            i += 1;
        }
    }
}

/// LaTeX that is not prose to rejoin (`F_LATEX_LITERAL`): the preamble, through the line of `\begin{document}`, and
/// the ending, from the line of `\end{document}`; a verbatim, mathematical, tabular, or picture environment from its
/// `\begin` line through its `\end` line; a line holding a comment, since joining the next line to it would comment
/// that line out; and a line that opens or closes an environment or carries a sectioning or other structural command,
/// which must not be run into the prose around it. `\item` lines are prose: their sentences are rejoined.
fn latex_literals(original: &[String], lines: &mut [Line], out: &mut Vec<Notice>) {
    // Group 1: the environment's name with its optional star, whose content is literal.
    static ENVIRONMENT: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(concat!(
            r"\\begin\{((?:verbatim|Verbatim|BVerbatim|lstlisting|minted|alltt|comment|equation|align|alignat",
            r"|gather|multline|flalign|eqnarray|displaymath|math|tabular|tabularx|longtable|array|tikzpicture",
            r"|picture)\*?)\}",
        ))
        .unwrap()
    });
    // A line whose first token is a structural command; `\b` keeps `\sectionmark` from passing for `\section`.
    static STRUCTURAL: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(concat!(
            r"^\s*\\(?:begin|end|part|chapter|section|subsection|subsubsection|paragraph|subparagraph|label|caption",
            r"|maketitle|tableofcontents|listoffigures|listoftables|appendix|newpage|clearpage|centering",
            r"|includegraphics|bibliography|bibliographystyle|printbibliography)\b",
        ))
        .unwrap()
    });
    // An unescaped `%`: at the start, or after a character other than a backslash and an even run of backslashes.
    static COMMENT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?:^|[^\\])(?:\\\\)*%").unwrap());

    let begin = original.iter().position(|line| line.contains("\\begin{document}"));
    if let Some(begin) = begin {
        protect(0..begin + 1, "F_LATEX_LITERAL", "LaTeX preamble", original, lines, out);
        let end = original[begin + 1..].iter().position(|line| line.contains("\\end{document}"));
        if let Some(end) = end.map(|at| begin + 1 + at) {
            protect(end..original.len(), "F_LATEX_LITERAL", "LaTeX document ending", original, lines, out);
        }
    }
    let mut i = 0;
    while i < original.len() {
        let line = &original[i];
        if lines[i].literal.is_some() {
            i += 1;
            continue;
        }
        let block = if let Some(caps) = ENVIRONMENT.captures(line) {
            let closing = format!("\\end{{{}}}", &caps[1]);
            let after = &line[caps.get(0).unwrap().end()..];
            let end = if after.contains(&closing) {
                i + 1
            } else {
                (i + 1..original.len()).find(|&at| original[at].contains(&closing)).map_or(original.len(), |at| at + 1)
            };
            Some((end, format!("LaTeX {} environment", &caps[1])))
        } else if COMMENT.is_match(line) {
            Some((i + 1, String::from("LaTeX line with a comment")))
        } else if STRUCTURAL.is_match(line) {
            Some((i + 1, String::from("LaTeX structural command")))
        } else {
            None
        };
        if let Some((end, kind)) = block {
            protect(i..end, "F_LATEX_LITERAL", &kind, original, lines, out);
            i = end;
        } else {
            i += 1;
        }
    }
}

fn column_blocks(original: &[String], lines: &mut [Line], tab_width: usize, out: &mut Vec<Notice>) {
    static GUTTER: LazyLock<Regex> = LazyLock::new(|| Regex::new(r" +\t[ \t]*|\t[ \t]*| {4,}").unwrap());
    let gutter =
        |line: &str| {
            if line.contains('|') {
                return None;
            }
            let matched = GUTTER.find_iter(line).find(|m| {
                [&line[..m.start()], &line[m.end()..]].into_iter().all(|part| {
                    part.split_whitespace().filter(|word| word.chars().any(char::is_alphabetic)).take(2).count() == 2
                })
            })?;
            Some(line[..matched.end()].chars().fold(0usize, |column, ch| {
                if ch == '\t' { column + tab_width - column % tab_width } else { column + 1 }
            }))
        };
    let mut start = 0;
    while start < lines.len() {
        // Confirm a gutter across at least three consecutive prose rows. Preserve the submitted reading order.
        let Some(column) = gutter(&original[start]).filter(|_| lines[start].literal.is_none()) else {
            start += 1;
            continue;
        };
        let mut end = start + 1;
        while end < lines.len()
            && lines[end].literal.is_none()
            && gutter(&original[end]).is_some_and(|next| column.abs_diff(next) <= 1)
        {
            end += 1;
        }
        if end - start >= 3 {
            protect(
                start..end,
                "O_COLUMN_LAYOUT",
                "Possible parallel columns with an aligned gutter",
                original,
                lines,
                out,
            );
        }
        start = end;
    }
}

fn page_heads(original: &[String], lines: &mut [Line], out: &mut Vec<Notice>, audit: &mut Audit) -> Result<(), String> {
    if !original.iter().any(|line| line.contains('\x0c')) {
        return Ok(());
    }
    let mut pages: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    let mut first = true;
    for (id, line) in lines.iter().enumerate() {
        first |= original[id].trim_start_matches([' ', '\t']).starts_with('\x0c');
        if !first || line.text.is_empty() {
            continue;
        }
        first = false;
        let text = &line.text;
        if line.literal.is_some() || line.prefixed || text.len() > 100 || text.ends_with(['.', '?', '!', '…']) {
            continue;
        }
        // Ignore a terminal page number when testing the repetition of a short banner.
        let key = text
            .rsplit_once(' ')
            .filter(|(_, suffix)| suffix.len() <= 5 && suffix.bytes().all(|b| b.is_ascii_digit()))
            .map_or(text.as_str(), |(prefix, _)| prefix);
        if key.chars().any(char::is_alphabetic) && key.split_whitespace().take(11).count() <= 10 {
            pages.entry(key.to_lowercase()).or_default().push(id);
        }
    }
    for occurrences in pages.into_values().filter(|set| set.len() >= 2) {
        for id in occurrences.iter().copied() {
            let source = lines[id].map[0].expect("visible page heading");
            let reason = format!("Repeated at the start of {} form-feed-delimited pages", occurrences.len());
            let decision = Decision::new("noise", "O_PAGE_HEAD", "omit", "keep", true, reason);
            lines[id].removed = audit.resolve(source, &decision)? == "omit";
            out.push(notice(id, source.column, decision, &original[id]));
        }
    }
    Ok(())
}

/// Whether a line reads as a clause: at least three words, with a probable finite verb among the second to eighth.
/// The verbs and verb endings come from the language profile (`clause_word`, `clause_ending`).
fn clause(text: &str, profile: &LanguageProfile) -> bool {
    let words: Vec<_> = text.split_whitespace().take(8).collect();
    words.len() >= 3
        && words.iter().skip(1).take(7).any(|word| {
            let word = word.trim_matches(|ch: char| !ch.is_alphabetic()).to_lowercase();
            profile.is_clause_word(&word)
        })
}

fn headings(lines: &mut [Line], profile: &LanguageProfile) {
    for id in 0..lines.len().saturating_sub(1) {
        let (line, next) = (&lines[id], &lines[id + 1]);
        if line.literal.is_some()
            || line.removed
            || next.literal.is_some()
            || next.removed
            || !next.text.chars().next().is_some_and(char::is_uppercase)
            || !clause(&next.text, profile)
            || id > 0 && !lines[id - 1].text.is_empty() && !lines[id - 1].text.ends_with(['.', '!', '?', '…'])
        {
            continue;
        }
        let title = &line.text;
        if title.chars().any(|ch| !ch.is_alphabetic() && !matches!(ch, ' ' | '-')) {
            continue;
        }
        let words: Vec<_> = title.split_whitespace().collect();
        let conventional = matches!(
            title.to_ascii_lowercase().as_str(),
            "introduction"
                | "abstract"
                | "background"
                | "methods"
                | "results"
                | "discussion"
                | "conclusion"
                | "references"
        );
        let title_case = (2..=6).contains(&words.len())
            && title.chars().next().is_some_and(char::is_uppercase)
            && words.iter().all(|word| {
                word.starts_with(char::is_uppercase)
                    || matches!(*word, "a" | "and" | "for" | "in" | "of" | "the" | "to")
            });
        if (conventional || title_case) && !clause(title, profile) {
            lines[id].heading = true;
        }
    }
}

fn flag_confusions(original: &[String], lines: &[Line], lexicon: &dyn Lexicon, out: &mut Vec<Notice>) {
    // Match complete Unicode words, then limit substitutions to the Latin OCR confusions being modelled.
    static TOKENS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[\p{L}\p{M}\p{N}]+").unwrap());
    const PAIRS: [(&str, &str); 6] = [("rn", "m"), ("m", "rn"), ("1", "l"), ("1", "I"), ("l", "1"), ("I", "1")];
    for (id, line) in lines.iter().enumerate().filter(|(_, line)| line.literal.is_none() && !line.removed) {
        for token in TOKENS.find_iter(&line.raw) {
            let word = token.as_str();
            if !(3..=32).contains(&word.len())
                || !word.is_ascii()
                || !PAIRS.iter().any(|&(from, _)| word.contains(from))
                || lexicon.lookup(word) != Some(false)
            {
                continue;
            }
            // Prefer a single, recognised substitution. Purely numerical candidates need existing digit context.
            let suggestion = PAIRS.into_iter().find_map(|(from, to)| {
                word.match_indices(from).find_map(|(at, _)| {
                    let corrected = format!("{}{to}{}", &word[..at], &word[at + from.len()..]);
                    let numeric = to == "1"
                        && word.bytes().filter(u8::is_ascii_digit).take(2).count() == 2
                        && corrected.bytes().all(|b| b.is_ascii_digit());
                    ((numeric || to != "1") && (numeric || lexicon.lookup(&corrected) == Some(true)))
                        .then_some((at, corrected))
                })
            });
            if let Some((at, corrected)) = suggestion {
                let column = line.raw[..token.start() + at].chars().count() + 1;
                let decision =
                    Decision::new("ocr", "O_CONFUSION", "keep", "", true, format!("{word} may be {corrected}"));
                out.push(notice(id, column, decision, &original[id]));
            }
        }
    }
}

fn escaped(text: &str, at: usize) -> bool {
    text[..at].bytes().rev().take_while(|&ch| ch == b'\\').count() % 2 == 1
}

fn math_spans(text: &str) -> Vec<Range<usize>> {
    let mut found = Vec::new();
    let mut cursor = 0;
    for (at, _) in text.char_indices() {
        if at < cursor || escaped(text, at) {
            continue;
        }
        let Some((open, close)) = [("$$", "$$"), ("$", "$"), ("\\(", "\\)"), ("\\[", "\\]")]
            .into_iter()
            .find(|(open, _)| text[at..].starts_with(open))
        else {
            continue;
        };
        let start = at + open.len();
        let end = text[start..].match_indices(close).map(|(i, _)| start + i).find(|&i| i > start && !escaped(text, i));
        let Some(end) = end else {
            continue;
        };
        cursor = end + close.len();
        // A price followed by a second price is unlikely to delimit inline maths.
        let content = &text[start..end];
        if open != "$"
            || !content.starts_with(|ch: char| ch.is_ascii_digit())
            || content.split_whitespace().take(2).count() < 2
            || content.contains(['=', '+', '^', '\\', '_', '*'])
        {
            found.push(start..end);
        }
    }
    found
}

pub(crate) fn punctuation_controls(joined: &Joined, petals: &Petals) -> Vec<(usize, &'static str)> {
    let text = &joined.text;
    let mut controls = Vec::new();
    if petals.has("S_FORMAT_MATH") {
        for span in math_spans(text) {
            let offset = text[..span.start].chars().count();
            controls.extend(
                text[span]
                    .chars()
                    .enumerate()
                    .filter_map(|(i, ch)| matches!(ch, '.' | '?' | '!' | '…').then_some((offset + i, "S_FORMAT_MATH"))),
            );
        }
    }
    if petals.has("S_TEX_STOP") {
        controls.extend(
            text.match_indices("\\@.")
                .filter(|&(at, _)| !escaped(text, at))
                .map(|(at, _)| (text[..at + 2].chars().count(), "S_TEX_STOP")),
        );
    }
    if petals.has("S_TEX_SPACE") {
        controls.extend(
            text.match_indices(".\\ ")
                .filter(|&(at, _)| !escaped(text, at))
                .map(|(at, _)| (text[..at].chars().count(), "S_TEX_SPACE")),
        );
    }
    if petals.has("S_OCR_STOP") {
        // A determiner or preposition followed by a word on the same physical line can carry an OCR speck.
        static FALSE_STOP: LazyLock<Regex> = LazyLock::new(|| {
            Regex::new(r"(?i)\b(the|an|of|to|for|with|from|into|and|or)(\.) +([\p{L}][\p{L}\p{M}]+)").unwrap()
        });
        for hit in FALSE_STOP.captures_iter(text) {
            let before = hit.get(1).unwrap().as_str();
            let stop = text[..hit.get(2).unwrap().start()].chars().count();
            let next = text[..hit.get(3).unwrap().start()].chars().count();
            if before.chars().any(char::is_lowercase)
                && joined.map[stop].zip(joined.map[next]).is_some_and(|(a, b)| a.line == b.line)
            {
                controls.push((stop, "S_OCR_STOP"));
            }
        }
    }
    controls.sort_by_key(|&(at, _)| at);
    controls.dedup_by_key(|(at, _)| *at);
    controls
}

pub(crate) fn missing_terminals(
    joined: &Joined,
    lines: &[Line],
    boundaries: &mut Boundaries,
    audit: &mut Audit,
    paragraph: usize,
    petals: &Petals,
) -> Result<(), String> {
    let established = boundaries.ends.clone();
    let profile = petals.profile();
    for (at, window) in joined.map.windows(3).enumerate() {
        let [Some(left), None, Some(right)] = *window else {
            continue;
        };
        let end = at + 1;
        let (before, after) = (&lines[left.line - 1].text, &lines[right.line - 1].text);
        // Require two clause-like spans and a probable new sentence starter. The text itself stays as transcribed.
        let starter = after.split(whitespace).next().unwrap_or_default();
        let likely = profile.is_strong_starter(starter);
        // A connector at the wrap still needs its complement, even when the next line starts with a capital.
        let last = before.split(whitespace).next_back().unwrap_or_default().to_ascii_lowercase();
        let incomplete = profile.is_connector(&last);
        if likely
            && !incomplete
            && established.binary_search(&end).is_err()
            && before.ends_with(char::is_alphabetic)
            && clause(before, profile)
            && clause(after, profile)
        {
            let decision = Decision::new(
                "sentence",
                "S_MISSING_TERMINAL",
                "split",
                "keep",
                true,
                "Two clause-like physical lines with a likely sentence starter and no printed terminal mark.",
            );
            let context = format!("{before} ⏎ {after}");
            if audit.record(paragraph, left, decision, context)? == "split" {
                boundaries.ends.push(end);
                boundaries.review.push(end);
            }
        }
    }
    boundaries.ends.sort_unstable();
    boundaries.ends.dedup();
    Ok(())
}
