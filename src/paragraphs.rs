//! Physical-line preparation and paragraph grouping.
//!
//! `prepare` splits the input into physical lines and builds the `Line` records (text, source map, flowed quote depth,
//! soft breaks, and signature) that every later pass reads. `group` partitions the lines into paragraph groups with the
//! `P_` rules (blank lines, indentation, `fmt_margins` modes, flowed fixed lines), records each split or keep in the
//! audit, and consults `joins::WrapPlan` before splitting at a blank gap inside a broken word. It also returns the
//! indentation baseline and the lines that need a review marker. `indent`, `whitespace`, and `physical_lines` are
//! shared helpers.

use std::borrow::Cow;
use std::sync::LazyLock;

use regex::Regex;

use crate::{Audit, Decision, FmtMargins, IndentCapital, Line, Options, Petals, Source, joins::WrapPlan};

const INDENT_PETALS: [&str; 5] = ["P_INDENT", "P_INDENT_CASE", "P_PAGE_GAP", "P_INDENT_CHANGE", "P_HANGING"];
const FLOWED_PETALS: [&str; 3] = ["P_SIGNATURE", "P_QUOTE_DEPTH", "P_FLOWED"];

static CAPITAL: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\p{Lu}").expect("uppercase letter pattern"));

pub(crate) struct Grouping {
    pub(crate) groups: Vec<Vec<usize>>,
    pub(crate) baseline: Option<f64>,
    pub(crate) review_lines: Vec<usize>,
}

// These match the horizontal and vertical whitespace classes used by the R code's PCRE patterns.
pub(crate) fn horizontal(ch: char) -> bool {
    matches!(
        ch,
        '\t' | ' ' | '\u{a0}' | '\u{1680}' | '\u{180e}' | '\u{2000}'
            ..='\u{200a}' | '\u{202f}' | '\u{205f}' | '\u{3000}'
    )
}

pub(crate) fn whitespace(ch: char) -> bool {
    horizontal(ch) || matches!(ch, '\n' | '\r' | '\u{b}' | '\u{c}' | '\u{85}' | '\u{2028}' | '\u{2029}')
}

// Expand embedded line breaks once, dropping the empty field after a terminal newline as strsplit does.
pub(crate) fn physical_lines(input: &str) -> Vec<String> {
    let text = if input.contains('\r') {
        Cow::Owned(input.replace("\r\n", "\n").replace('\r', "\n"))
    } else {
        Cow::Borrowed(input)
    };
    text.split_terminator('\n').map(str::to_owned).collect()
}

// Mask a prefix with a space for each Unicode character so that the audit can still address the source.
fn mask(raw: &mut String, start: usize, end: usize) {
    raw.replace_range(start..end, &" ".repeat(raw[start..end].chars().count()));
}

fn prefix_end(line: &str, prefix: &str, bare: &str) -> Option<(usize, usize)> {
    let leading = line.len() - line.trim_start_matches(horizontal).len();
    // Try the same greedy leading indentation as ^\h*. Shorter matches allow a prefix that starts with space.
    let starts = std::iter::once(leading).chain(line[..leading].char_indices().rev().map(|(i, _)| i));
    for start in starts {
        let rest = &line[start..];
        if rest.starts_with(prefix) {
            return Some((leading, (start + prefix.len()).max(leading)));
        }
        // A bare marker is only a prefix on its own physical line, where it represents an empty quoted line.
        if !bare.is_empty() && bare != prefix && rest == bare {
            return Some((leading, line.len()));
        }
    }
    None
}

pub(crate) fn prepare(input: &str, options: &Options) -> (Vec<String>, Vec<Line>) {
    let original = physical_lines(input);
    let lines = original
        .iter()
        .enumerate()
        .map(|(i, input_line)| {
            let mut raw = input_line.clone();
            let (mut depth, mut soft, mut signature, mut prefixed) = (0, false, false, false);
            let (mut lead, mut hard) = (String::new(), false);

            // Read RFC 3676 signals before normalisation removes trailing soft-break spaces and quote markers.
            if options.flowed {
                depth = raw.bytes().take_while(|&ch| ch == b'>').count();
                let content = &raw[depth..];
                let content = content.strip_prefix(' ').unwrap_or(content);
                signature = content == "-- ";
                soft = content.ends_with(' ') && !signature;
                mask(&mut raw, 0, depth);
            } else if options.markdown {
                // Markdown: the quotation markers and indentation before the content form the lead, which the output
                // repeats; they are masked like flowed markers, keeping the columns. Two trailing spaces are a hard
                // line break, read before normalisation removes them.
                let end = markdown_lead(&raw);
                lead = raw[..end].to_owned();
                depth = lead.matches('>').count();
                hard = raw.ends_with("  ") && !raw.trim().is_empty();
                mask(&mut raw, 0, end);
            } else if let Some(prefix) = &options.prefix {
                let bare = prefix.trim_end_matches([' ', '\t', '\n', '\r', '\x0b', '\x0c']);
                if let Some((start, end)) = prefix_end(&raw, prefix, bare) {
                    prefixed = true;
                    mask(&mut raw, start, end);
                }
            }

            // Collapse whitespace runs, retaining the physical origin of each surviving space. Sentence rules use
            // this to distinguish a line-leading numeral from one following a word on the same physical line.
            // In Markdown, the spaces inside a code span are literal and are copied one by one. A single no-break
            // space is the author's choice, as before French «:», «?», and inside «», and is kept as written.
            let mut text = String::with_capacity(raw.len());
            let mut map = Vec::new();
            let mut gap = None;
            let mut gap_chars = Vec::new();
            let code = if options.markdown { code_span_interiors(&raw) } else { Vec::new() };
            for (column, ch) in raw.chars().enumerate() {
                let source = Source { line: i + 1, column: column + 1 };
                if whitespace(ch) && !code.get(column).copied().unwrap_or(false) {
                    if !text.is_empty() {
                        gap.get_or_insert(source);
                        gap_chars.push(ch);
                    }
                    continue;
                }
                if let Some(first_space) = gap.take() {
                    let no_break = matches!(gap_chars.as_slice(), ['\u{a0}' | '\u{202f}' | '\u{2007}']);
                    text.push(if no_break { gap_chars[0] } else { ' ' });
                    map.push(Some(first_space));
                }
                gap_chars.clear();
                text.push(ch);
                map.push(Some(source));
            }
            let (literal, removed, heading) = (None, false, false);
            Line { raw, text, map, prefixed, depth, soft, signature, literal, removed, heading, lead, hard }
        })
        .collect();
    (original, lines)
}

// Measure the left margin in visual columns. Tabs advance to the next stop, while source columns count characters.
pub(crate) fn indent(line: &str, tab_width: usize) -> usize {
    let mut column = 0_usize;
    for ch in line.trim_start_matches('\x0c').chars().take_while(|&ch| horizontal(ch)) {
        let advance = if ch == '\t' { tab_width - column % tab_width } else { 1 };
        column = column.saturating_add(advance);
    }
    column
}

fn hanging_indent(indented: &[bool]) -> bool {
    if indented.len() < 2 || indented[0] {
        return false;
    }

    // Compare the average lengths of consecutive indented and baseline runs. Two indented runs provide evidence.
    let mut lengths = [0; 2];
    let mut runs = [0; 2];
    let mut previous = None;
    for &line in indented {
        let kind = usize::from(line);
        lengths[kind] += 1;
        runs[kind] += usize::from(previous != Some(line));
        previous = Some(line);
    }
    runs[1] >= 2 && lengths[1] as u128 * runs[0] as u128 >= lengths[0] as u128 * runs[1] as u128
}

fn is_opener(ch: char) -> bool {
    matches!(ch, '“' | '‘' | '«' | '"' | '\'' | '(' | '[' | '{')
}

fn is_terminal(line: &str) -> bool {
    line.trim_end_matches(['”', '’', '»', '"', '\'', ')', ']', '}']).ends_with(['.', '!', '?', '…'])
}

fn is_split(rule: &str) -> bool {
    matches!(
        rule,
        "P_BLANK"
            | "P_INDENT"
            | "P_INDENT_CHANGE"
            | "P_HANGING"
            | "P_PREFIX"
            | "P_HEADING"
            | "P_PROTECTED_BLOCK"
            | "P_MARKDOWN_BLOCK"
    ) || FLOWED_PETALS.contains(&rule)
}

/// The byte length of a Markdown line's lead: indentation, then quotation markers «>», each with the spaces after it.
fn markdown_lead(line: &str) -> usize {
    let mut end = line.len() - line.trim_start_matches([' ', '\t']).len();
    while line[end..].starts_with('>') {
        end += 1;
        end += line[end..].len() - line[end..].trim_start_matches([' ', '\t']).len();
    }
    end
}

/// The width of a Markdown list marker and its space at the start of normalised text: 2 for «- », «* », «+ », 4 for
/// «12. » or «12) », and 0 for anything else, «-5» or «*emphasis*» included.
/// Markdown: which characters of a line, by character index, lie inside a code span opened and closed on that line.
/// A run of backticks opens a span that the next run of the same length closes; a run without such a partner is
/// literal text (CommonMark §6.1). A span continued on the next line is rejoined with one space, as Markdown renders
/// its line break anyway.
fn code_span_interiors(line: &str) -> Vec<bool> {
    let characters: Vec<char> = line.chars().collect();
    let mut inside = vec![false; characters.len()];
    let run_at = |start: usize| characters[start..].iter().take_while(|&&ch| ch == '`').count();
    let mut index = 0;
    while index < characters.len() {
        if characters[index] != '`' {
            index += 1;
            continue;
        }
        let opening = run_at(index);
        let content = index + opening;
        // Look for the next run of exactly the same length; longer or shorter runs belong to the content.
        let mut search = content;
        let mut closing = None;
        while search < characters.len() {
            if characters[search] != '`' {
                search += 1;
                continue;
            }
            let run = run_at(search);
            if run == opening {
                closing = Some(search);
                break;
            }
            search += run;
        }
        match closing {
            Some(close) => {
                for flag in &mut inside[content..close] {
                    *flag = true;
                }
                index = close + opening;
            }
            None => index = content,
        }
    }
    inside
}

pub(crate) fn list_marker_width(text: &str) -> usize {
    let bytes = text.as_bytes();
    let digits = bytes.iter().take_while(|byte| byte.is_ascii_digit()).count();
    let marker = match (digits, bytes.get(digits)) {
        (0, Some(b'-' | b'+' | b'*')) => 1,
        (1..=9, Some(b'.' | b')')) => digits + 1,
        _ => return 0,
    };
    if bytes.get(marker).is_none_or(|&byte| byte == b' ') { marker + 1 } else { 0 }
}

/// Whether a Markdown line starts a list item that may begin a new paragraph. A numbered item interrupts ordinary
/// prose only when it is numbered 1 (as in CommonMark), so that «in\n1984. Then» stays one paragraph; within a list
/// any number continues it.
fn starts_list_item(text: &str, in_list: bool) -> bool {
    let width = list_marker_width(text);
    width > 0 && (in_list || !text.as_bytes()[0].is_ascii_digit() || text.starts_with("1.") || text.starts_with("1)"))
}

fn head(text: &str, count: usize) -> &str {
    &text[..text.char_indices().nth(count).map_or(text.len(), |(i, _)| i)]
}

fn tail(text: &str, count: usize) -> &str {
    &text[text.char_indices().nth_back(count - 1).map_or(0, |(i, _)| i)..]
}

fn truth(value: bool) -> &'static str {
    if value { "TRUE" } else { "FALSE" }
}

fn fmt_margin_boundaries(rules: &mut [&str], indents: &[usize], mode: FmtMargins, locked: &[bool]) {
    let mut body = None;
    for (i, rule) in rules.iter_mut().enumerate() {
        let (previous, current) = (indents[i], indents[i + 1]);
        // The second line of a crown or tagged paragraph sets its body indent. A tagged first line
        // must differ from its continuation, so equal margins leave the first line on its own.
        if rule.is_empty() && !locked[i] {
            let split = match (mode, body) {
                (FmtMargins::Uniform, _) => previous != current,
                (_, Some(expected)) => expected != current,
                (FmtMargins::Tagged, None) => previous == current,
                _ => false,
            };
            if split {
                *rule = "P_INDENT_CHANGE";
            }
        }
        if is_split(rule) {
            body = None;
        } else if body.is_none() {
            body = Some(current);
        }
    }
}

pub(crate) fn group(
    lines: &[Line],
    options: &Options,
    petals: &Petals,
    audit: &mut Audit,
    wraps: Option<&WrapPlan>,
) -> Result<Grouping, String> {
    let ids: Vec<_> = (0..lines.len())
        .filter(|&i| !lines[i].removed && (!lines[i].text.is_empty() || lines[i].literal.is_some()))
        .collect();
    let inspect = INDENT_PETALS.iter().any(|rule| petals.has(rule));
    // Flowed text already gives the sender's boundary instructions. Margin inference is for ordinary text.
    let use_fmt = !options.flowed && options.fmt_margins != FmtMargins::Legacy && petals.has("P_INDENT_CHANGE");
    let indents: Vec<_> =
        if inspect { ids.iter().map(|&id| indent(&lines[id].raw, options.tab_width)).collect() } else { Vec::new() };
    let baseline = inspect.then(|| options.indent_base.unwrap_or(indents.iter().min().copied().unwrap_or(0) as f64));
    let Some(&first) = ids.first() else {
        return Ok(Grouping { groups: Vec::new(), baseline, review_lines: Vec::new() });
    };

    // Resolve explicit source structure first. Only the first applicable rule claims a boundary.
    let blank = petals.has("P_BLANK");
    let prefix = options.prefix.is_some() && petals.has("P_PREFIX");
    let signature = options.flowed && petals.has("P_SIGNATURE");
    let quote_depth = options.flowed && petals.has("P_QUOTE_DEPTH");
    let flowed = options.flowed && petals.has("P_FLOWED");
    let markdown = options.markdown && petals.has("P_MARKDOWN_BLOCK");
    // Markdown: whether the current paragraph is a list item, so that the next item may carry any number.
    let mut in_list = list_marker_width(&lines[first].text) > 0;
    let mut rules = Vec::with_capacity(ids.len() - 1);
    let mut locked = Vec::with_capacity(ids.len() - 1);
    let mut blank_gaps = Vec::with_capacity(ids.len() - 1);
    for pair in ids.windows(2) {
        let (previous, following) = (pair[0], pair[1]);
        let (left, right) = (&lines[previous], &lines[following]);
        let literal = left.literal.is_some() || right.literal.is_some();
        let inside_block = literal && left.literal == right.literal;
        let gap = lines[previous + 1..following].iter().any(|line| !line.removed && line.text.is_empty());
        let bridged = wraps.is_some_and(|plan| plan.bridges_blank(previous, following));
        locked.push(inside_block || wraps.is_some_and(|plan| plan.contains_boundary(previous, following)));
        blank_gaps.push(gap);
        let rule = if inside_block {
            ""
        } else if literal {
            "P_PROTECTED_BLOCK"
        } else if blank && gap && !bridged {
            "P_BLANK"
        } else if markdown
            && (left.hard
                || left.text.ends_with('\\')
                || left.depth != right.depth
                || starts_list_item(&right.text, in_list))
        {
            "P_MARKDOWN_BLOCK"
        } else if prefix && left.prefixed != right.prefixed {
            "P_PREFIX"
        } else if signature && (left.signature || right.signature) {
            "P_SIGNATURE"
        } else if quote_depth && left.depth != right.depth {
            "P_QUOTE_DEPTH"
        } else if flowed && !left.soft {
            "P_FLOWED"
        } else if left.heading || right.heading {
            "P_HEADING"
        } else {
            ""
        };
        if !rule.is_empty() {
            in_list = list_marker_width(&right.text) > 0;
        }
        rules.push(rule);
    }

    // Calculate these flags once to reuse them both for decision-making and for the final evidence.
    let mut capitals = Vec::new();
    let mut terminals = Vec::new();
    let mut page_gaps = Vec::new();
    let mut hanging = false;
    if let Some(margin) = baseline.filter(|_| ids.len() > 1) {
        let indented: Vec<_> = indents.iter().map(|&i| i as f64 - margin >= options.indent_min).collect();
        let first_indent = petals.has("P_INDENT");
        let case_gate = petals.has("P_INDENT_CASE");
        for (i, pair) in ids.windows(2).enumerate() {
            let capital = CAPITAL.is_match(lines[pair[1]].text.trim_start_matches(is_opener));
            let terminal = is_terminal(&lines[pair[0]].text);
            capitals.push(capital);
            terminals.push(terminal);
            let allowed = match options.indent_capital {
                IndentCapital::Prefer => capital || terminal,
                IndentCapital::Required => capital,
                IndentCapital::Ignore => true,
            };

            // Apply the original first-line indentation policies only where no earlier rule took precedence.
            if !use_fmt && rules[i].is_empty() && !locked[i] && indented[i + 1] {
                if first_indent && (allowed || !case_gate) {
                    rules[i] = "P_INDENT";
                } else if case_gate && !allowed {
                    rules[i] = "P_INDENT_CASE";
                }
            }
        }

        // A hanging layout reverses just the first-line indentation decisions, preserving explicit boundaries.
        hanging = !use_fmt && petals.has("P_HANGING") && hanging_indent(&indented);
        if hanging {
            for (i, rule) in rules.iter_mut().enumerate() {
                if matches!(*rule, "P_INDENT" | "P_INDENT_CASE") {
                    *rule = "";
                }
                if rule.is_empty() && !locked[i] && !indented[i + 1] {
                    *rule = "P_HANGING";
                }
            }
        }

        // A form feed belongs to the gap if it follows the previous visible line and is at or before the next.
        let keep_page_gap = petals.has("P_PAGE_GAP");
        for (i, pair) in ids.windows(2).enumerate() {
            let gap = lines[pair[0] + 1..=pair[1]].iter().any(|line| line.raw.contains('\x0c'));
            page_gaps.push(gap);
            if keep_page_gap && rules[i].is_empty() && !locked[i] && (blank_gaps[i] || gap) {
                rules[i] = "P_PAGE_GAP";
            }
        }

        // Adopt the second line's indentation as the body margin. An established split resets the reference.
        if use_fmt {
            fmt_margin_boundaries(&mut rules, &indents, options.fmt_margins, &locked);
        } else if petals.has("P_INDENT_CHANGE") {
            let mut body: Option<usize> = None;
            for (i, rule) in rules.iter_mut().enumerate() {
                let current = indents[i + 1];
                if is_split(rule) {
                    body = None;
                } else if let Some(expected) = body {
                    if rule.is_empty() && !locked[i] && current.abs_diff(expected) as f64 >= options.indent_min {
                        *rule = "P_INDENT_CHANGE";
                        body = None;
                    }
                } else {
                    body = Some(current);
                }
            }
        }
    }

    // Settle overrides before numbering paragraphs, while giving the audit the original choice to record.
    let mut groups = vec![vec![first]];
    let mut review_lines = Vec::new();
    for (i, &rule) in rules.iter().enumerate() {
        let (previous, following) = (ids[i], ids[i + 1]);
        let (left, right) = (&lines[previous], &lines[following]);
        if !rule.is_empty() {
            let source = right.map.first().and_then(|item| *item).unwrap_or(Source { line: following + 1, column: 1 });
            let (decision, context) = if rule == "P_BLANK" {
                (
                    Decision::new(
                        "paragraph",
                        rule,
                        "split",
                        "",
                        false,
                        "Blank-line separator; paragraph boundary is mandatory.",
                    ),
                    head(&right.text, 70).to_owned(),
                )
            } else if rule == "P_PROTECTED_BLOCK" || rule == "P_HEADING" {
                let heading = rule == "P_HEADING";
                if heading {
                    review_lines.push(previous + 1);
                }
                let reason =
                    if heading { "A standalone title-like line" } else { "A boundary of protected source text" };
                let choices = if heading { "keep" } else { "" };
                (Decision::new("paragraph", rule, "split", choices, heading, reason), head(&right.text, 70).to_owned())
            } else if rule == "P_MARKDOWN_BLOCK" {
                let cause = if left.hard || left.text.ends_with('\\') {
                    "a hard line break ends the previous line".to_owned()
                } else if left.depth != right.depth {
                    format!("quotation level previous={}, current={}", left.depth, right.depth)
                } else {
                    "a list item begins".to_owned()
                };
                let decision = Decision::new("paragraph", rule, "split", "keep", false, format!("Markdown: {cause}"));
                (decision, head(&right.text, 70).to_owned())
            } else if FLOWED_PETALS.contains(&rule) {
                let signature = if left.signature || right.signature { "; signature separator" } else { "" };
                let ending = if left.soft { "flowed" } else { "fixed" };
                let evidence = format!(
                    "format=flowed; quote depth previous={}, current={}; previous line {ending}{signature}",
                    left.depth, right.depth,
                );
                (Decision::new("paragraph", rule, "split", "keep", false, evidence), head(&right.text, 70).into())
            } else {
                let mut evidence = baseline.map_or_else(String::new, |margin| {
                    let layout = if hanging { "; hanging-indent layout" } else { "" };
                    format!(
                        concat!(
                            "indent={}; baseline={}; threshold={}; capital={}; ",
                            "previous-terminal={}; blank-gap={}; form-feed={}{}"
                        ),
                        indents[i + 1],
                        margin,
                        options.indent_min,
                        truth(capitals[i]),
                        truth(terminals[i]),
                        truth(blank_gaps[i]),
                        truth(page_gaps[i]),
                        layout,
                    )
                });
                if use_fmt && rule == "P_INDENT_CHANGE" {
                    evidence =
                        format!("fmt margin={:?}; previous-indent={}; {evidence}", options.fmt_margins, indents[i]);
                }
                if rule == "P_PREFIX" {
                    let joiner = if evidence.is_empty() { "" } else { "; " };
                    evidence = format!(
                        "prefixed previous={}; prefixed current={}{joiner}{evidence}",
                        truth(left.prefixed),
                        truth(right.prefixed),
                    );
                }
                review_lines.push(previous + 1);
                let choices = if is_split(rule) { ("split", "keep") } else { ("keep", "split") };
                (
                    Decision::new("paragraph", rule, choices.0, choices.1, true, evidence),
                    format!("{} ⏎ {}", tail(&left.text, 65), head(&right.text, 65)),
                )
            };
            let split = audit.resolve(source, &decision)? == "split";
            let number = groups.len() + usize::from(split);
            audit.record(number, source, decision, context)?;
            if split {
                groups.push(Vec::new());
            }
        }
        groups.last_mut().expect("first paragraph was allocated").push(following);
    }
    Ok(Grouping { groups, baseline, review_lines })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{AuditRow, ParagraphMode};

    fn decisions(text: &str, options: Options) -> (Grouping, Vec<AuditRow>) {
        let (_, lines) = prepare(text, &options);
        let mut audit = Audit::new(&options.overrides).unwrap();
        let grouping = group(&lines, &options, &Petals::from_options(&options).unwrap(), &mut audit, None).unwrap();
        (grouping, audit.finish().unwrap())
    }

    #[test]
    fn blank_lines_precede_flowed_rules_and_signatures_precede_quote_depth() {
        let text = "Reply.\n\n> Quoted.\n>> -- \n> Goodbye.";
        let (group, audit) = decisions(text, Options { flowed: true, ..Options::default() });
        assert_eq!(group.groups, [vec![0], vec![2], vec![3], vec![4]]);
        assert!(group.review_lines.is_empty());
        assert_eq!(audit.iter().map(|row| row.rule).collect::<Vec<_>>(), ["P_BLANK", "P_SIGNATURE", "P_SIGNATURE"]);
    }

    #[test]
    fn page_gaps_keep_the_line_together_before_testing_body_indent() {
        let text =
            "The rose addressed the room\nwith recognisable dignity\n\x0c\n    while the iris considered its reply.";
        let options = Options {
            paragraphs: ParagraphMode::Indent,
            indent_capital: IndentCapital::Required,
            ..Options::default()
        };
        let (group, audit) = decisions(text, options.clone());
        assert_eq!(group.groups, [vec![0, 1, 3]]);
        assert_eq!(group.review_lines, [2]);
        assert_eq!((audit[0].rule, audit[0].choice), ("P_INDENT_CASE", "keep"));

        // With the ordinary indentation pair inactive, the page-gap keep still wins over body-indent drift.
        let options = Options { exclude: vec!["P_INDENT".into(), "P_INDENT_CASE".into()], ..options };
        let (group, audit) = decisions(text, options);
        assert_eq!(group.groups, [vec![0, 1, 3]]);
        assert_eq!((audit[0].rule, audit[0].choice), ("P_PAGE_GAP", "keep"));
    }

    #[test]
    fn an_override_keeps_an_indented_line_in_the_preceding_paragraph() {
        let text = "The rose addressed the room.\n    The iris replied.";
        let options = Options {
            paragraphs: ParagraphMode::Indent,
            overrides: vec![("2:5:paragraph".into(), "keep".into())],
            ..Options::default()
        };
        let (group, audit) = decisions(text, options);
        assert_eq!(group.groups, [vec![0, 1]]);
        assert_eq!(group.review_lines, [1]);
        assert_eq!((audit[0].rule, audit[0].choice, audit[0].paragraph), ("OVERRIDE", "keep", 1));
    }

    #[test]
    fn hanging_indents_require_two_sustained_runs_after_a_baseline() {
        assert!(hanging_indent(&[false, true, true, false, true]));
        assert!(!hanging_indent(&[true, false, false, true, false]));
        assert!(!hanging_indent(&[false, true]));
        assert!(!hanging_indent(&[false, true, false, false, false, true, false, false]));
    }

    #[test]
    fn prefix_masking_preserves_original_character_columns() {
        let options = Options { prefix: Some("# ".into()), ..Options::default() };
        let (original, lines) = prepare("  # Églantine flourishes.\n#", &options);
        assert_eq!(original, ["  # Églantine flourishes.", "#"]);
        assert_eq!(lines[0].text, "Églantine flourishes.");
        assert_eq!(lines[0].map[0].map(|p| (p.line, p.column)), Some((1, 5)));
        assert!(lines[1].prefixed && lines[1].text.is_empty());
    }

    #[test]
    fn flowed_preparation_detects_quote_depth_and_signature_before_trimming() {
        let options = Options { flowed: true, ..Options::default() };
        let (_, lines) = prepare(">> Élan \r\n>> -- \r\n> Fin.", &options);
        assert_eq!((lines[0].depth, lines[0].soft), (2, true));
        assert_eq!(lines[0].map[0].map(|p| p.column), Some(4));
        assert!(lines[1].signature && !lines[1].soft);
        assert_eq!(lines[2].depth, 1);
    }
}
