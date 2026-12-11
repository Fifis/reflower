//! Conversion of a processed text between the four formats of the triad's radio buttons: plain text, Markdown, HTML,
//! and LaTeX.
//!
//! Adapted from ШиК's `src/formats.rs`: the tables of HTML entities and LaTeX commands, the decoding of entities and
//! of LaTeX constructs, the patterns of formulae and verbatim text, and the stripping of HTML markup. ШиК's semantic
//! markers, preambles, and links are left out, since nothing here produces them. The same file serves the reflower
//! and Ёпрст: keep the two copies identical, and their tables in step with ШиК's.
//!
//! The engine processes a text in its input format, markup included, so that every source position stays that of
//! the input; [`markup_spans`] tells it which parts are markup. [`convert`] then turns the result into the output
//! format:
//! - the same format, or plain text and Markdown (Markdown is plain text with conventions), are returned unchanged
//!   but for the ellipsis (see below);
//! - from HTML, tags, comments, scripts, and styles are removed, a line break or the end of a block (`<br>`, `</p>`,
//!   `</li>`, …) becomes a line break, and every entity is decoded;
//! - from LaTeX, only the body of a document is kept, and ties, dashes, quotation marks, and the commands of the
//!   table below become their characters; other commands, formulae, and verbatim text are kept as written;
//! - to HTML, `&`, `<`, and `>` are escaped and typographic characters written as entities; to LaTeX, the special
//!   characters are escaped and typographic characters written as commands.
//!
//! By the owner's choice, as in ШиК, «…» is bad typography: it is written as three full stops in every output format
//! but LaTeX, where it becomes `\ldots{}`, also when input and output formats are the same, and in HTML output so are
//! its entities. Only a web address keeps it, and in LaTeX verbatim text, formulae, and comments too.

use regex::{Captures, Regex};
use std::ops::Range;
use std::sync::LazyLock;

/// The input or output format chosen by the radio buttons.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    Plain,
    Markdown,
    Html,
    Latex,
}

impl Format {
    /// The format named by a radio value of the page. Anything else is treated as plain text, which protects nothing
    /// and converts nothing, and so loses nothing of the input.
    pub fn from_name(name: &str) -> Format {
        match name {
            "markdown" => Format::Markdown,
            "html" => Format::Html,
            "latex" => Format::Latex,
            _ => Format::Plain,
        }
    }

    /// Plain text and Markdown are written alike: neither escapes anything.
    fn is_plain_text(self) -> bool {
        matches!(self, Format::Plain | Format::Markdown)
    }
}

// ── Tables (as in ШиК) ────────────────────────────────────────────────────────────────────────────────────────────

/// A table of characters and what they are written as in one format.
type Table = &'static [(char, &'static str)];

/// Typographic characters and their HTML entities.
const HTML_ENTITIES: &[(char, &str)] = &[
    ('\u{A0}', "&nbsp;"), ('\u{202F}', "&#8239;"), ('\u{2011}', "&#8209;"), ('\u{2009}', "&thinsp;"), ('—', "&mdash;"),
    ('–', "&ndash;"), ('«', "&laquo;"), ('»', "&raquo;"), ('„', "&bdquo;"), ('“', "&ldquo;"), ('”', "&rdquo;"),
    ('‘', "&lsquo;"), ('’', "&rsquo;"), ('\u{AD}', "&shy;"), ('©', "&copy;"), ('®', "&reg;"), ('™', "&trade;"),
    ('±', "&plusmn;"), ('×', "&times;"), ('−', "&minus;"), ('°', "&deg;"), ('№', "&#8470;"), ('§', "&sect;"),
    ('²', "&sup2;"), ('³', "&sup3;"), ('≈', "&asymp;"), ('≠', "&ne;"), ('≤', "&le;"), ('≥', "&ge;"), ('←', "&larr;"),
    ('→', "&rarr;"), ('•', "&bull;"), ('′', "&prime;"), ('″', "&Prime;"), ('½', "&frac12;"), ('¼', "&frac14;"),
    ('¾', "&frac34;"), ('€', "&euro;"), ('\u{301}', "&#x301;"),
];
/// Named entities that are decoded but never produced (the characters are written as they are).
const HTML_DECODE_ONLY: &[(char, &str)] = &[
    ('"', "&quot;"), ('\'', "&apos;"), ('\u{2002}', "&ensp;"), ('\u{2003}', "&emsp;"), ('\u{200A}', "&hairsp;"),
    ('‚', "&sbquo;"), ('·', "&middot;"), ('¶', "&para;"), ('‹', "&lsaquo;"), ('›', "&rsaquo;"), ('…', "&hellip;"),
];
/// Characters that are markup in HTML.
const HTML_MARKUP: &[(char, &str)] = &[('&', "&amp;"), ('<', "&lt;"), ('>', "&gt;")];

/// Typographic characters and their LaTeX commands. One departure from ШиК, whose texts are Russian: the opening
/// English quotation mark “ is written ``` `` ```, which needs no babel and prints the same glyph as ШиК's `\grqq{}`.
const LATEX_COMMANDS: &[(char, &str)] = &[
    ('\u{A0}', "~"), ('\u{202F}', "\\,"), ('\u{2009}', "\\,"), ('\u{2011}', "\"~"), ('—', "---"), ('–', "--"),
    ('„', "\\glqq{}"), ('“', "``"), ('”', "''"), ('…', "\\ldots{}"), ('\u{AD}', "\\-"), ('©', "\\copyright{}"),
    ('°', "\\textdegree{}"), ('№', "\\No{}"), ('§', "\\S{}"), ('±', "$\\pm$"), ('×', "$\\times$"), ('−', "$-$"),
    ('²', "\\textsuperscript{2}"), ('³', "\\textsuperscript{3}"), ('≈', "$\\approx$"), ('≠', "$\\neq$"),
    ('≤', "$\\leq$"), ('≥', "$\\geq$"), ('←', "$\\leftarrow$"), ('→', "$\\rightarrow$"), ('•', "\\textbullet{}"),
    ('′', "$'$"), ('″', "$''$"), ('½', "\\textonehalf{}"), ('¼', "\\textonequarter{}"), ('¾', "\\textthreequarters{}"),
    ('€', "\\texteuro{}"), ('£', "\\pounds{}"), ('¥', "\\textyen{}"), ('¢', "\\textcent{}"),
];
/// Characters that are special in LaTeX.
const LATEX_MARKUP: &[(char, &str)] = &[
    ('\\', "\\textbackslash{}"), ('%', "\\%"), ('$', "\\$"), ('&', "\\&"), ('#', "\\#"), ('_', "\\_"), ('{', "\\{"),
    ('}', "\\}"), ('~', "\\textasciitilde{}"), ('^', "\\textasciicircum{}"),
];

// ── Patterns ──────────────────────────────────────────────────────────────────────────────────────────────────────

/// Parts of HTML that are not text: comments, scripts and styles with their content (lazy, may span lines), and any
/// tag with its attributes.
const HTML_MARKUP_PART: &str = r"<!--[\s\S]*?-->|<(?:script|style)\b[^>]*>[\s\S]*?</(?:script|style)\s*>|<[^>]*>";
static HTML_MARKUP_PARTS: LazyLock<Regex> = LazyLock::new(|| Regex::new(HTML_MARKUP_PART).unwrap());

/// An HTML entity: `&name;`, `&#123;`, or `&#x1F;`; group 1 is its body.
const HTML_ENTITY: &str = r"&(#[0-9]+|#[xX][0-9a-fA-F]+|[a-zA-Z]+);";
static HTML_IN: LazyLock<Regex> = LazyLock::new(|| Regex::new(HTML_ENTITY).unwrap());

/// The start of a tag that breaks the line: `<br`, or the closing tag of a block-level element. `\b` stops at the end
/// of the name, so that `</pre` is not taken for `</p`; case is ignored.
static HTML_BLOCK_END: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(concat!(
        r"(?i)^(?:<br\b|</(?:p|div|li|h[1-6]|tr|blockquote|pre|table|ul|ol|dl|dt|dd|section|article|header|footer",
        r"|figure|figcaption)\b)"
    ))
    .unwrap()
});

/// Math environments, whose content is a formula.
const LATEX_MATH_ENVS: &str = "equation|align|alignat|gather|multline|flalign|eqnarray|displaymath|math";
/// Environments whose content is typeset verbatim (or, for `comment`, not at all).
const LATEX_VERBATIM_ENVS: &str = "verbatim|Verbatim|BVerbatim|lstlisting|minted|alltt|comment";

/// Parts of a LaTeX source that are never decoded, as regex alternatives without capture groups, in this order:
/// - `\\[\\$%]`: an escaped `\`, `$`, or `%`, so that `\$` starts no formula and `\%` no comment;
/// - a verbatim environment with its content, or `\verb` with its argument; `\verb` ends at the next occurrence of
///   its delimiter, and since `regex` has no back-references every delimiter gets an alternative `D[^D\n]*D`;
/// - formulae: `$$…$$`, `\[…\]`, `\(…\)`, a math environment (starred or not), and `$…$`;
/// - a comment: an unescaped `%` and the rest of its line.
///
/// At the same position the first alternative wins: verbatim text may contain `$` or `%`.
fn latex_raw_pattern() -> String {
    const DELIMITERS: &str = r##"!"#$%&'()+,-./:;<=>?@[]^_`|~"##;
    let mut verb = Vec::new();
    for delimiter in DELIMITERS.chars() {
        let escaped = regex::escape(&delimiter.to_string());
        verb.push(format!(r"{escaped}[^{escaped}\n]*{escaped}"));
    }
    format!(
        concat!(
            r"\\[\\$%]",
            r"|\\begin\{{(?:{verbatim})\*?\}}[\s\S]*?\\end\{{(?:{verbatim})\*?\}}|\\verb\*?(?:{verb})",
            r"|\$\$(?:[^$\\]|\\[\s\S])*?\$\$|\\\[[\s\S]*?\\\]|\\\([\s\S]*?\\\)",
            r"|\\begin\{{(?:{math})\*?\}}[\s\S]*?\\end\{{(?:{math})\*?\}}|\$(?:[^$\\]|\\[\s\S])+\$",
            r"|%[^\n]*",
        ),
        verbatim = LATEX_VERBATIM_ENVS,
        verb = verb.join("|"),
        math = LATEX_MATH_ENVS,
    )
}
static LATEX_RAW_PARTS: LazyLock<Regex> = LazyLock::new(|| Regex::new(&latex_raw_pattern()).unwrap());

/// LaTeX constructs that stand for characters, longest first:
/// - `"(?:---|--\*|--~|=|,|~)`: babel-russian shorthands (dashes, breakable hyphen, thin space, unbreakable hyphen);
/// - `\\(name)\b(?:\{\}|[ \t]*)`: a known command (group 1) with its terminating `{}` or the spaces TeX swallows;
/// - `\\'\{(\p{L})\}|\\'(\p{L})`: an acute accent, `\'{о}` or `\'о` (groups 2 and 3), a letter with a stress mark;
/// - `\\,` and `\\-`: a thin space and a soft hyphen;
/// - `\\.`: any other escaped character (`\%`, `\~`), kept as written, so that its `~` is not taken for a tie;
/// - `---|--|~|<<|>>`: dashes, the tie, and guillemets;
/// - ``` ``|'' ```: the TeX quotation marks.
static LATEX_IN: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(concat!(
        r#""(?:---|--\*|--~|=|,|~)"#,
        r"|\\(ldotst|ldotsq|ldotse|ldots|dots|textellipsis|glqq|grqq|textdegree|No|copyright|skipped|S)\b",
        r"(?:\{\}|[ \t]*)",
        r"|\\'\{(\p{L})\}|\\'(\p{L})|\\,|\\-|\\.|---|--|~|<<|>>|``|''",
    ))
    .unwrap()
});

/// A LaTeX command name, `\textbf` or `\@ifnextchar`, with an optional star.
const LATEX_COMMAND: &str = r"\\[A-Za-z@]+\*?";
/// A web address, as ШиК's `URL_PATTERN` reads it: a scheme or `www.`, then anything but spaces, angle brackets,
/// quotation marks, and brackets (a bracketed piece without spaces is allowed), ending in a character that is not
/// punctuation, so that a full stop or an ellipsis right after the address stays outside it.
static WEB_ADDRESS: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(concat!(
        r#"\b(?i:(?:https?|ftp)://|www\.)(?:[^\s<>"«»„“”()]|\([^\s()<>]*\))*"#,
        r#"(?:[^\s<>"«»„“”().,;:!?'’…\]}]|\([^\s()<>]*\))"#,
    ))
    .unwrap()
});
/// The ellipsis character, and in HTML also its entities `&hellip;`, `&#8230;`, and `&#x2026;`.
static ELLIPSIS: LazyLock<Regex> = LazyLock::new(|| Regex::new("…").unwrap());
static ELLIPSIS_HTML: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"…|&(?:hellip|#0*8230|#[xX]0*2026);").unwrap());

/// Markup that processing must leave alone, as one alternation per format (see [`markup_spans`]).
static HTML_SPANS: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(&format!("{HTML_MARKUP_PART}|{HTML_ENTITY}")).unwrap());
static LATEX_SPANS: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(&format!("{}|{LATEX_COMMAND}", latex_raw_pattern())).unwrap());

// ── Entry points ──────────────────────────────────────────────────────────────────────────────────────────────────

/// The byte ranges of `text` that are markup rather than prose: in HTML, tags, comments, scripts, styles, and
/// entities; in LaTeX, escapes, verbatim text, formulae, comments, and command names. Plain text and Markdown have
/// none here (Markdown has rules of its own in each application).
pub fn markup_spans(text: &str, format: Format) -> Vec<Range<usize>> {
    let pattern = match format {
        Format::Html => &*HTML_SPANS,
        Format::Latex => &*LATEX_SPANS,
        Format::Plain | Format::Markdown => return Vec::new(),
    };
    pattern.find_iter(text).map(|found| found.range()).collect()
}

/// The processed `text`, written in the input format `from`, converted to the output format `to` (see the module
/// description).
pub fn convert(text: &str, from: Format, to: Format) -> String {
    if from == to || (from.is_plain_text() && to.is_plain_text()) {
        return spell_out_ellipses(text, 0, &ellipsis_keepers(text, to), to);
    }
    let unicode = match from {
        Format::Html => html_to_unicode(text),
        // The preamble and the ending of a LaTeX document mean nothing in another format.
        Format::Latex => latex_to_unicode(split_latex_document(text).1),
        Format::Plain | Format::Markdown => text.to_owned(),
    };
    encode(&unicode, to)
}

/// Consecutive pieces of one processed text, such as the coloured segments of an output pane, converted one by one
/// so that each keeps its own colour: as [`convert`], except that a LaTeX document's preamble and ending are cut from
/// the pieces that hold them, and a line break owed by an HTML block end passes on to the next piece. A piece never
/// splits markup, which processing leaves whole (see [`markup_spans`]).
pub fn convert_pieces(pieces: &[String], from: Format, to: Format) -> Vec<String> {
    if from == to || (from.is_plain_text() && to.is_plain_text()) {
        // The addresses and LaTeX raw parts are found in the whole text, since a piece may cut through an address.
        let whole = pieces.concat();
        let keepers = ellipsis_keepers(&whole, to);
        let mut start = 0;
        let mut converted = Vec::with_capacity(pieces.len());
        for piece in pieces {
            converted.push(spell_out_ellipses(piece, start, &keepers, to));
            start += piece.len();
        }
        return converted;
    }
    // The byte range of the body within the whole text: a LaTeX document's, otherwise everything. Its ends lie at
    // ASCII characters, and the pieces' ends at character boundaries, so the clipped ranges are valid slices.
    let whole = pieces.concat();
    let (head, body, _) = if from == Format::Latex { split_latex_document(&whole) } else { ("", whole.as_str(), "") };
    let (body_start, body_end) = (head.len(), head.len() + body.len());
    let mut owed_newline = false;
    let mut start = 0;
    let mut converted = Vec::with_capacity(pieces.len());
    for piece in pieces {
        let end = start + piece.len();
        let clipped = &whole[start.clamp(body_start, body_end)..end.clamp(body_start, body_end)];
        let unicode = match from {
            Format::Html => html_pieces_to_unicode(clipped, &mut owed_newline),
            Format::Latex => latex_to_unicode(clipped),
            Format::Plain | Format::Markdown => clipped.to_owned(),
        };
        converted.push(encode(&unicode, to));
        start = end;
    }
    converted
}

/// The byte ranges of a text in the output format `to` where an ellipsis stays as written: web addresses, and in
/// LaTeX also verbatim text, formulae, and comments.
fn ellipsis_keepers(text: &str, to: Format) -> Vec<Range<usize>> {
    let mut keepers: Vec<Range<usize>> = WEB_ADDRESS.find_iter(text).map(|found| found.range()).collect();
    if to == Format::Latex {
        keepers.extend(LATEX_RAW_PARTS.find_iter(text).map(|found| found.range()));
    }
    keepers
}

/// `text`, which starts at byte `offset` of a larger text, with every ellipsis outside the `keepers` of that text
/// written for the output format `to`: `\ldots{}` in LaTeX, three full stops elsewhere, where in HTML its entities
/// are replaced as well.
fn spell_out_ellipses(text: &str, offset: usize, keepers: &[Range<usize>], to: Format) -> String {
    let (pattern, replacement) = match to {
        Format::Latex => (&*ELLIPSIS, "\\ldots{}"),
        Format::Html => (&*ELLIPSIS_HTML, "..."),
        Format::Plain | Format::Markdown => (&*ELLIPSIS, "..."),
    };
    let mut out = String::with_capacity(text.len());
    let mut last = 0;
    for found in pattern.find_iter(text) {
        let at = offset + found.start();
        if keepers.iter().any(|keeper| keeper.contains(&at)) {
            continue;
        }
        out.push_str(&text[last..found.start()]);
        out.push_str(replacement);
        last = found.end();
    }
    out.push_str(&text[last..]);
    out
}

/// A LaTeX document as preamble (through `\begin{document}`), body, and ending (from the last `\end{document}`);
/// a text without `\begin{document}` is all body.
pub fn split_latex_document(text: &str) -> (&str, &str, &str) {
    const BEGIN: &str = "\\begin{document}";
    const END: &str = "\\end{document}";
    let Some(begin) = text.find(BEGIN) else { return ("", text, "") };
    let body_start = begin + BEGIN.len();
    let body_end = text[body_start..].rfind(END).map_or(text.len(), |at| body_start + at);
    (&text[..body_start], &text[body_start..body_end], &text[body_end..])
}

// ── Decoding ──────────────────────────────────────────────────────────────────────────────────────────────────────

/// HTML as plain Unicode: markup parts vanish, a block end owes a line break that the next non-empty text pays
/// unless it already begins with one, and every entity of the text is decoded, `&lt;` and `&amp;` included.
fn html_to_unicode(text: &str) -> String {
    html_pieces_to_unicode(text, &mut false)
}

/// As `html_to_unicode`, for one of several consecutive pieces: `owed_newline` carries a line break owed by a block
/// end at the close of one piece over to the next.
fn html_pieces_to_unicode(text: &str, owed_newline: &mut bool) -> String {
    let mut out = String::with_capacity(text.len());
    let mut last = 0;
    for part in HTML_MARKUP_PARTS.find_iter(text) {
        push_html_text(&mut out, &text[last..part.start()], owed_newline);
        *owed_newline |= HTML_BLOCK_END.is_match(part.as_str());
        last = part.end();
    }
    push_html_text(&mut out, &text[last..], owed_newline);
    out
}

fn push_html_text(out: &mut String, text: &str, owed_newline: &mut bool) {
    if text.is_empty() {
        return;
    }
    if *owed_newline && !text.starts_with(['\n', '\r']) {
        out.push('\n');
    }
    *owed_newline = false;
    let decoded = HTML_IN.replace_all(text, |caps: &Captures<'_>| match entity_char(&caps[1]) {
        Some(character) => character.to_string(),
        None => caps[0].to_owned(),
    });
    out.push_str(&decoded);
}

/// The character an entity body stands for: `#x2014`, `#8212`, or a name from the tables (`mdash`, `lt`, …).
fn entity_char(body: &str) -> Option<char> {
    if let Some(hex) = body.strip_prefix("#x").or_else(|| body.strip_prefix("#X")) {
        return u32::from_str_radix(hex, 16).ok().and_then(char::from_u32);
    }
    if let Some(decimal) = body.strip_prefix('#') {
        return decimal.parse().ok().and_then(char::from_u32);
    }
    // The names in the tables are stored with their «&» and «;», which are cut off for the comparison.
    let named = HTML_ENTITIES.iter().chain(HTML_DECODE_ONLY).chain(HTML_MARKUP);
    let mut named = named;
    named.find(|(_, entity)| &entity[1..entity.len() - 1] == body).map(|(character, _)| *character)
}

/// LaTeX as Unicode: the constructs of `LATEX_IN` are decoded between the raw parts, which stay as written.
fn latex_to_unicode(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut last = 0;
    for part in LATEX_RAW_PARTS.find_iter(text) {
        out.push_str(&LATEX_IN.replace_all(&text[last..part.start()], decode_latex));
        out.push_str(part.as_str());
        last = part.end();
    }
    out.push_str(&LATEX_IN.replace_all(&text[last..], decode_latex));
    out
}

/// Decode one LaTeX construct matched by `LATEX_IN`.
fn decode_latex(caps: &Captures<'_>) -> String {
    // An accented letter: the letter followed by U+0301, as stresses are written in Unicode.
    if let Some(letter) = caps.get(2).or_else(|| caps.get(3)) {
        return format!("{}\u{301}", letter.as_str());
    }
    if let Some(name) = caps.get(1) {
        let character = match name.as_str() {
            "ldotst" | "ldots" | "dots" | "textellipsis" => "…",
            "ldotsq" => "?..",
            "ldotse" => "!..",
            "glqq" => "„",
            "grqq" => "“",
            "textdegree" => "°",
            "No" => "№",
            "copyright" => "©",
            "skipped" => "<…>",
            _ => "§",
        };
        return character.to_owned();
    }
    let character = match &caps[0] {
        "\"---" | "\"--*" | "\"--~" | "---" => "—",
        "\"=" => "-",
        "\"," | "\\," => "\u{202F}",
        "\"~" => "\u{2011}",
        "--" => "–",
        "~" => "\u{A0}",
        "<<" => "«",
        ">>" => "»",
        "``" => "“",
        "''" => "”",
        "\\-" => "\u{AD}",
        other => other,
    };
    character.to_owned()
}

// ── Encoding ──────────────────────────────────────────────────────────────────────────────────────────────────────

/// Unicode text written in the format `to`, which differs from the format it came from, so markup characters are
/// always escaped.
fn encode(text: &str, to: Format) -> String {
    let (commands, markup): (Table, Table) = match to {
        Format::Plain | Format::Markdown => (&[], &[]),
        Format::Html => (HTML_ENTITIES, HTML_MARKUP),
        Format::Latex => (LATEX_COMMANDS, LATEX_MARKUP),
    };
    let mut out = String::with_capacity(text.len() + text.len() / 8);
    for character in text.chars() {
        // A combining stress mark follows its vowel; LaTeX wants the accent command around the vowel, «о́» → `\'{о}`,
        // and over the dotless `\i` or `\j` for a Latin «i» or «j» (ChkTeX rule 7).
        if character == '\u{301}' && to == Format::Latex {
            let vowel = match out.pop() {
                Some('i') => String::from("\\i"),
                Some('j') => String::from("\\j"),
                Some(other) => String::from(other),
                None => String::new(),
            };
            out.push_str(&format!("\\'{{{vowel}}}"));
            continue;
        }
        if character == '…' && to != Format::Latex {
            out.push_str("...");
            continue;
        }
        match commands.iter().chain(markup).find(|(mapped, _)| *mapped == character) {
            Some((_, replacement)) => out.push_str(replacement),
            None => out.push(character),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The same format, and plain text with Markdown, change nothing but the ellipsis, which the owner counts as bad
    /// typography: three full stops in plain text, Markdown, and HTML (its entities too), `\ldots{}` in LaTeX. A web
    /// address keeps it, and in LaTeX also verbatim text, formulae, and comments.
    #[test]
    fn identical_formats_change_only_the_ellipsis() {
        let text = "a <b> & `c` --- \\emph{d} &mdash; Так… https://a.ru/x…y …";
        let dots = "a <b> & `c` --- \\emph{d} &mdash; Так... https://a.ru/x…y ...";
        for format in [Format::Plain, Format::Markdown] {
            assert_eq!(convert(text, format, format), dots);
        }
        assert_eq!(convert(text, Format::Plain, Format::Markdown), dots);
        assert_eq!(convert(text, Format::Markdown, Format::Plain), dots);
        let html = "<p title=\"Так…\">Так&hellip; &#8230; &#x2026; <a href=\"https://a.ru/x…y\">…</a></p>";
        assert_eq!(
            convert(html, Format::Html, Format::Html),
            "<p title=\"Так...\">Так... ... ... <a href=\"https://a.ru/x…y\">...</a></p>"
        );
        let latex = "Так… \\verb|а…| $б…$ \\url{https://a.ru/x…y} % в…\n";
        assert_eq!(
            convert(latex, Format::Latex, Format::Latex),
            "Так\\ldots{} \\verb|а…| $б…$ \\url{https://a.ru/x…y} % в…\n"
        );
        assert_eq!(convert("Так.", Format::Html, Format::Html), "Так.");
        let names = ["plain", "markdown", "html", "latex", "rtf"];
        let formats: Vec<Format> = names.iter().map(|name| Format::from_name(name)).collect();
        assert_eq!(formats, [Format::Plain, Format::Markdown, Format::Html, Format::Latex, Format::Plain]);
    }

    /// To HTML and LaTeX, markup characters are escaped and typographic characters written as entities or commands;
    /// the ellipsis is three full stops except in LaTeX, and a stress mark goes around its vowel there.
    #[test]
    fn plain_text_is_escaped_for_html_and_latex() {
        let text = "a\u{A0}— <b> & «c» “d” 50% x_1 …";
        let html = "a&nbsp;&mdash; &lt;b&gt; &amp; &laquo;c&raquo; &ldquo;d&rdquo; 50% x_1 ...";
        assert_eq!(convert(text, Format::Plain, Format::Html), html);
        assert_eq!(convert(text, Format::Markdown, Format::Latex), "a~--- <b> \\& «c» ``d'' 50\\% x\\_1 \\ldots{}");
        assert_eq!(convert("за\u{301}мок i\u{301}", Format::Plain, Format::Latex), "з\\'{а}мок \\'{\\i}");
        assert_eq!(convert("за\u{301}мок", Format::Plain, Format::Html), "за&#x301;мок");
    }

    /// From HTML, the markup goes: tags, comments, and scripts vanish, block ends become line breaks unless one
    /// follows already, and entities are decoded, the markup ones included.
    #[test]
    fn html_is_stripped_and_decoded() {
        let html = concat!(
            "<p>Один&nbsp;&mdash; <b>два</b></p><p>три &lt;4&gt; &amp;</p>\n",
            "<!-- x --><script>s=1</script>пять<br>шесть",
        );
        assert_eq!(convert(html, Format::Html, Format::Plain), "Один\u{A0}— два\nтри <4> &\nпять\nшесть");
        assert_eq!(convert("<i>50%</i> &hellip;", Format::Html, Format::Latex), "50\\% \\ldots{}");
        assert_eq!(convert("&foo; &#x41;", Format::Html, Format::Markdown), "&foo; A");
    }

    /// From LaTeX, ties, dashes, quotation marks, and known commands are decoded outside formulae, verbatim text, and
    /// comments, which stay as written; a document keeps only its body.
    #[test]
    fn latex_is_decoded_outside_raw_parts() {
        let latex = "в~доме --- <<цитата>> ``x'' \\ldots{} 5\\% $x~y$ \\verb|~| % c~d\n\\emph{e}";
        assert_eq!(
            convert(latex, Format::Latex, Format::Plain),
            "в\u{A0}доме — «цитата» “x” ... 5\\% $x~y$ \\verb|~| % c~d\n\\emph{e}"
        );
        assert_eq!(convert("a~b <c>", Format::Latex, Format::Html), "a&nbsp;b &lt;c&gt;");
        let document = "\\documentclass{article}\n\\begin{document}\nТекст --- да.\n\\end{document}\n";
        assert_eq!(convert(document, Format::Latex, Format::Plain), "\nТекст — да.\n");
        assert_eq!(split_latex_document("x"), ("", "x", ""));
    }

    /// Converted piece by piece, a text gives what it gives whole: the LaTeX preamble and ending are cut across
    /// pieces, and a line break owed by an HTML block end reaches the next piece.
    #[test]
    fn pieces_convert_as_the_whole_text() {
        let pieces = |parts: &[&str]| parts.iter().map(|part| part.to_string()).collect::<Vec<String>>();
        let latex = pieces(&["\\documentclass{article}\n\\begin{document}\nВс", "ё", " --- да.\n\\end{document}\n"]);
        assert_eq!(convert_pieces(&latex, Format::Latex, Format::Html), ["\nВс", "ё", " &mdash; да.\n"]);
        let whole = convert(&latex.concat(), Format::Latex, Format::Plain);
        assert_eq!(convert_pieces(&latex, Format::Latex, Format::Plain).concat(), whole);
        let html = pieces(&["<p>Всё</p>", "Её", " &amp; <b>его</b>"]);
        assert_eq!(convert_pieces(&html, Format::Html, Format::Plain), ["Всё", "\nЕё", " & его"]);
        assert_eq!(convert_pieces(&html, Format::Html, Format::Html), html);
        // In the same format only the ellipsis changes, and an address cut across pieces still keeps its own.
        let plain = pieces(&["Всё… https://все.рф/", "ё…", "/x …"]);
        assert_eq!(convert_pieces(&plain, Format::Plain, Format::Plain), ["Всё... https://все.рф/", "ё…", "/x ..."]);
    }

    /// The markup spans: tags, comments, scripts, and entities in HTML; escapes, verbatim text, formulae, comments,
    /// and command names in LaTeX; none in plain text or Markdown.
    #[test]
    fn markup_spans_cover_the_markup_only() {
        let html = "<a title=\"все\">все</a> &laquo;<!-- все -->";
        let spans: Vec<&str> = markup_spans(html, Format::Html).into_iter().map(|span| &html[span]).collect();
        assert_eq!(spans, ["<a title=\"все\">", "</a>", "&laquo;", "<!-- все -->"]);
        let latex = "\\textbf{все} $все$ \\% все % все\n\\verb|все|";
        let spans: Vec<&str> = markup_spans(latex, Format::Latex).into_iter().map(|span| &latex[span]).collect();
        assert_eq!(spans, ["\\textbf", "$все$", "\\%", "% все", "\\verb|все|"]);
        assert!(markup_spans(html, Format::Plain).is_empty() && markup_spans(html, Format::Markdown).is_empty());
    }
}
