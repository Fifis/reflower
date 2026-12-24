//! Reflower engine: options, results, and the orchestration of the reflow cascade.
//!
//! `run` prepares source lines and document evidence (`paragraphs::prepare`, `roadmap::prepare`), plans joins and
//! paragraph grouping (`joins::WrapPlan`, `paragraphs::group`), collects sentence evidence (`sentences::evidence`),
//! then joins (`joins::join`) and segments (`sentences::segment`) each group. Review markers are rendered only after
//! the `audit` has recorded every decision. Entry points: `reflow_with_options`, `reflow_with_lexicon`, and
//! `reflow_result`; `reflow` and `rule_metadata` serve the browser, and `wire` adds its typed options.
//! ALTO, corpus, and evaluation facilities are compiled only for native targets.

#[cfg(not(target_arch = "wasm32"))]
mod alto;
mod audit;
mod case;
#[cfg(not(target_arch = "wasm32"))]
mod corpora;
#[cfg(not(target_arch = "wasm32"))]
pub mod evaluation;
pub mod formats;
mod hardwrap;
mod hyphens;
mod joins;
mod languages;
mod lexicon;
mod paragraphs;
mod petals;
mod profile;
mod roadmap;
mod sentences;
mod wire;

#[cfg(not(target_arch = "wasm32"))]
pub use alto::{AltoInput, read_alto, read_alto_file};
pub use audit::AuditRow;
#[cfg(not(target_arch = "wasm32"))]
pub use corpora::{CorpusInput, CorpusSummary, test_corpora};
pub use hardwrap::{HardWrapOptions, HardWrapped, HyphenKind, WrappedHyphen, hard_wrap};
pub use lexicon::{Dictionary, Lexicon, NoDictionary, SpellingAnalysis, SpellingEvidence, WordList};
pub use petals::{RuleInfo, all_rules};
pub use profile::{WrapProfile, wrap_profile};
pub use sentences::{AbbreviationCandidate, Abbreviations, learn_abbreviations};
pub use wire::{ReflowOptions, analyse_spelling, detailed_json, reflow_detailed, reflow_result_json, reflow_text};

use audit::{Audit, Decision};
use paragraphs::indent;
use petals::Petals;
use std::collections::{BTreeMap, HashSet};
use wasm_bindgen::prelude::*;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ParagraphMode {
    #[default]
    Blank,
    Indent,
    Both,
}

/// Optional margin policies modelled on GNU fmt's input paragraph detection.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FmtMargins {
    #[default]
    Legacy,
    Uniform,
    Crown,
    Tagged,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum IndentCapital {
    #[default]
    Prefer,
    Required,
    Ignore,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Layout {
    #[default]
    Audit,
    Johnflux,
    Ignore,
}
/// The language of the text. It chooses the word lists of the rules (`data/languages/`) and, for the two English
/// variants, the bundled spelling dictionary. French, Russian, and Ukrainian have no bundled dictionary: supply one
/// through `reflow_with_lexicon` (the browser fetches it as a pack), or they are processed without spelling evidence.
/// `Generic` uses no word lists at all. After changing the language of an `Options`, set its `abbreviations` from
/// `Abbreviations::for_language` as well; the browser's `set_language` does both.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Language {
    /// British English (`en-GB`).
    #[default]
    Uk,
    /// American English (`en-US`).
    Usa,
    /// French (`fr-FR`).
    French,
    /// Russian (`ru-RU`).
    Russian,
    /// Ukrainian (`uk-UA`).
    Ukrainian,
    /// Any other language (`und`): no word lists and no dictionary.
    Generic,
}

impl Language {
    /// The Hunspell name of the bundled dictionary, which exists only for the two English variants.
    pub fn bundled_pair(self) -> Option<&'static str> {
        match self {
            Language::Uk => Some("en_GB"),
            Language::Usa => Some("en_US"),
            Language::French | Language::Russian | Language::Ukrainian | Language::Generic => None,
        }
    }

    /// The BCP 47 tag used at the browser boundary.
    pub fn tag(self) -> &'static str {
        match self {
            Language::Uk => "en-GB",
            Language::Usa => "en-US",
            Language::French => "fr-FR",
            Language::Russian => "ru-RU",
            Language::Ukrainian => "uk-UA",
            Language::Generic => "und",
        }
    }
}

/// The reflow controls, independent of the browser and the R package.
#[derive(Clone, Debug)]
pub struct Options {
    pub abbreviations: Abbreviations,
    pub language: Language,
    pub aggressive: bool,
    /// Enable the extended reflow rules in addition to the R-reference presets.
    pub extended: bool,
    /// Maximum consecutive empty physical lines a confirmed broken word may bridge.
    pub max_empty_lines: usize,
    pub mark: bool,
    pub marker: String,
    pub ambiguous_only: bool,
    pub paragraphs: ParagraphMode,
    pub fmt_margins: FmtMargins,
    pub indent_min: f64,
    pub indent_base: Option<f64>,
    pub indent_capital: IndentCapital,
    pub tab_width: usize,
    pub repair_unmarked: bool,
    pub layout: Layout,
    pub group_quotes: bool,
    pub include: Vec<String>,
    pub exclude: Vec<String>,
    pub overrides: Vec<(String, String)>,
    pub warn: bool,
    pub prefix: Option<String>,
    pub flowed: bool,
    pub delsp: bool,
    /// Book flow: write each paragraph's sentences on one line, separated by a space (two with `double_space`), and
    /// separate paragraphs by a line break instead of an empty line. Literal blocks and Markdown keep their layout.
    pub book: bool,
    pub double_space: bool,
    /// Read the input as Markdown: its blocks (list items, quotations, headings, code, tables) keep their structure
    /// and only paragraphs and list items are rejoined (`P_MARKDOWN_BLOCK`, `F_MARKDOWN_LITERAL`).
    pub markdown: bool,
    /// Read the input as HTML: preformatted text, scripts, styles, tables, and comments keep their lines
    /// (`F_HTML_LITERAL`); tags and entities stay as written, and `formats::convert` writes the result in another
    /// format.
    pub html: bool,
    /// Read the input as LaTeX: the preamble, literal environments, comment lines, and structural commands keep their
    /// lines (`F_LATEX_LITERAL`), and inline formulae and TeX spacing count as sentence evidence.
    pub latex: bool,
    /// Complete ALTO words keyed by the one-based physical line containing the first fragment.
    pub alto: Vec<(usize, String)>,
    /// Optional Liang pattern file contents for the selected dialect.
    pub hyphenation: Option<String>,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            abbreviations: Abbreviations::default(),
            language: Language::Uk,
            aggressive: true,
            extended: false,
            max_empty_lines: 0,
            mark: false,
            marker: "!CHECK!".into(),
            ambiguous_only: false,
            paragraphs: ParagraphMode::Blank,
            fmt_margins: FmtMargins::Legacy,
            indent_min: 2.0,
            indent_base: None,
            indent_capital: IndentCapital::Prefer,
            tab_width: 8,
            repair_unmarked: true,
            layout: Layout::Audit,
            group_quotes: false,
            include: Vec::new(),
            exclude: Vec::new(),
            overrides: Vec::new(),
            warn: false,
            prefix: None,
            flowed: false,
            delsp: false,
            book: false,
            double_space: false,
            markdown: false,
            html: false,
            latex: false,
            alto: Vec::new(),
            hyphenation: None,
        }
    }
}

impl Options {
    fn validate(&self) -> Result<(), String> {
        if self.marker.is_empty() || self.marker.contains(['\n', '\r']) {
            return Err("marker must be a nonempty, single-line character string.".into());
        }
        if self.prefix.as_ref().is_some_and(|p| p.is_empty() || p.contains(['\n', '\r'])) {
            return Err("prefix must be a nonempty, single-line character string.".into());
        }
        if self.flowed && self.prefix.is_some() {
            return Err("Use either prefix or flowed: format=flowed text handles its own quote marks.".into());
        }
        if self.delsp && !self.flowed {
            return Err("delsp applies only to format=flowed text: set flowed = TRUE.".into());
        }
        if [self.markdown, self.html, self.latex].iter().filter(|&&chosen| chosen).count() > 1 {
            return Err("Choose at most one input format: markdown, html, or latex.".into());
        }
        if self.markdown && (self.flowed || self.prefix.is_some()) {
            return Err("Markdown handles its own quotation marks: use it without flowed or prefix.".into());
        }
        if self.markdown && self.paragraphs != ParagraphMode::Blank {
            return Err("Markdown separates paragraphs by blank lines: use paragraphs = blank.".into());
        }
        if !self.indent_min.is_finite() || self.indent_min < 1.0 {
            return Err("indent.min must be a number of at least one visual column.".into());
        }
        if self.indent_base.is_some_and(|base| !base.is_finite() || base < 0.0) {
            return Err("indent.base must be a non-negative number of visual columns.".into());
        }
        if self.tab_width == 0 {
            return Err("tab.width must be a positive whole number.".into());
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Source {
    pub line: usize,
    pub column: usize,
}

pub(crate) struct Line {
    pub raw: String,
    pub text: String,
    pub map: Vec<Option<Source>>,
    pub prefixed: bool,
    pub depth: usize,
    pub soft: bool,
    pub signature: bool,
    pub literal: Option<usize>,
    pub removed: bool,
    pub heading: bool,
    /// Markdown: the quotation markers and indentation before the content, as in the source («> », «  »).
    pub lead: String,
    /// Markdown: the line ends in a hard line break of two or more spaces.
    pub hard: bool,
}

/// A normalised paragraph and its source character map. Ends are exclusive Unicode character offsets.
pub(crate) struct Joined {
    pub text: String,
    pub map: Vec<Option<Source>>,
    pub layout_ends: Vec<usize>,
    pub review: Vec<usize>,
    pub protected_punctuation: Vec<(usize, &'static str)>,
}

pub(crate) struct Boundaries {
    pub ends: Vec<usize>,
    pub review: Vec<usize>,
}

#[derive(Debug)]
pub struct Summary {
    pub paragraphs: usize,
    pub sentences: usize,
    pub decisions: usize,
    pub ambiguous: usize,
    pub by_kind: BTreeMap<&'static str, usize>,
    pub by_rule: BTreeMap<&'static str, usize>,
    pub dictionary_language: &'static str,
    pub dictionary_loaded: bool,
    pub paragraph_mode: ParagraphMode,
    pub indent_baseline: Option<f64>,
    pub paragraph_end_lines: Vec<usize>,
    pub double_space: bool,
}

#[derive(Debug)]
pub struct ReflowResult {
    pub text: Vec<String>,
    /// The one-based source line on which each line of `text` begins, in the same order, so that an interface can
    /// align the two texts (as the browser's synchronised scrolling does): for a sentence, the line of its first
    /// character that has a source position; for a literal or source gap line, that line itself; for an inserted
    /// empty line between paragraphs, the line after the previous paragraph.
    pub source_lines: Vec<usize>,
    pub audit: Vec<AuditRow>,
    pub summary: Summary,
    pub paragraphs: Vec<String>,
    pub input: Vec<String>,
    pub wrap_profile: WrapProfile,
    pub warnings: Vec<String>,
    /// The code of each warning, in the same order (see `WarningCode`).
    pub warning_codes: Vec<WarningCode>,
}

/// The stable identity of a warning and its parameters, so that an interface can word it in its own language; the
/// English text in `warnings` is unchanged. Every code is listed in `WARNING_CODES`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WarningCode {
    pub code: &'static str,
    /// Names and values; a value of decimal digits only is a count, written to JSON as a number.
    pub params: Vec<(&'static str, String)>,
}

/// Every warning code: `dictionary.unavailable` (no parameters) and `audit.ambiguous` (`count`, and `rules`, the
/// commonest rules with their counts, as in the English text).
pub const WARNING_CODES: [&str; 2] = ["dictionary.unavailable", "audit.ambiguous"];

impl ReflowResult {
    pub fn output(&self) -> String {
        self.text.join("\n")
    }
}

/// The compact form retains audit IDs and warnings alongside the output lines.
#[derive(Debug)]
pub enum ReflowOutput {
    Plain { text: Vec<String>, audit: Vec<AuditRow>, warnings: Vec<String>, warning_codes: Vec<WarningCode> },
    Detailed(Box<ReflowResult>),
}

impl ReflowOutput {
    pub fn text(&self) -> &[String] {
        match self {
            Self::Plain { text, .. } => text,
            Self::Detailed(result) => &result.text,
        }
    }

    pub fn audit(&self) -> &[AuditRow] {
        match self {
            Self::Plain { audit, .. } => audit,
            Self::Detailed(result) => &result.audit,
        }
    }

    pub fn warnings(&self) -> &[String] {
        match self {
            Self::Plain { warnings, .. } => warnings,
            Self::Detailed(result) => &result.warnings,
        }
    }

    pub fn warning_codes(&self) -> &[WarningCode] {
        match self {
            Self::Plain { warning_codes, .. } => warning_codes,
            Self::Detailed(result) => &result.warning_codes,
        }
    }

    pub(crate) fn from_result(result: ReflowResult, details: bool) -> Self {
        if details {
            Self::Detailed(Box::new(result))
        } else {
            let ReflowResult { text, audit, warnings, warning_codes, .. } = result;
            Self::Plain { text, audit, warnings, warning_codes }
        }
    }
}

/// Choose the result form without changing the audit, warnings, or reflow decisions.
pub fn reflow_result(input: &str, options: &Options, details: bool) -> Result<ReflowOutput, String> {
    reflow_with_options(input, options).map(|result| ReflowOutput::from_result(result, details))
}

/// Choose the result form while supplying a custom spelling recogniser.
pub fn reflow_result_with_lexicon(
    input: &str,
    options: &Options,
    lexicon: &dyn Lexicon,
    details: bool,
) -> Result<ReflowOutput, String> {
    reflow_with_lexicon(input, options, lexicon).map(|result| ReflowOutput::from_result(result, details))
}

/// Run the full cascade with the bundled spelling recogniser. A language without a bundled dictionary is processed
/// without spelling evidence (`NoDictionary`), never with an English dictionary.
pub fn reflow_with_options(input: &str, options: &Options) -> Result<ReflowResult, String> {
    match options.language.bundled_pair() {
        Some(pair) => run(input, options, &Dictionary::bundled(options.language), pair),
        None => run(input, options, &NoDictionary, options.language.tag()),
    }
}

/// Run the same cascade with caller-supplied spelling evidence.
pub fn reflow_with_lexicon(input: &str, options: &Options, lexicon: &dyn Lexicon) -> Result<ReflowResult, String> {
    run(input, options, lexicon, "custom")
}

fn run(input: &str, options: &Options, lexicon: &dyn Lexicon, language: &'static str) -> Result<ReflowResult, String> {
    options.validate()?;
    let petals = Petals::from_options(options)?;
    let mut audit = Audit::new(&options.overrides)?;

    // The source map, paragraph groups, and document-wide evidence are fixed before word repairs begin.
    let (original, mut lines) = paragraphs::prepare(input, options);
    let lexicon = lexicon::CachedLexicon::new(lexicon);
    let notices = roadmap::prepare(&original, &mut lines, options, &petals, &lexicon, &mut audit)?;
    let wraps = joins::WrapPlan::new(&lines, options, &petals, &lexicon);
    let grouping = paragraphs::group(&lines, options, &petals, &mut audit, Some(&wraps))?;
    roadmap::record(notices, &grouping.groups, &mut audit)?;
    let evidence = sentences::evidence(&lines, &grouping.groups, &petals);
    let joins = joins::JoinEvidence::new(&lines, &grouping.groups, options, &petals, &wraps);
    let review_lines: HashSet<_> = grouping.review_lines.into_iter().collect();
    let mut output = Vec::new();
    let mut source_lines = Vec::new();
    let mut reconstructed = Vec::new();
    let mut sentence_count = 0;

    // Join and segment each paragraph. Render markers only after all decisions have been recorded.
    for (index, group) in grouping.groups.iter().enumerate() {
        // Literal spans keep original indentation and interior blank lines. At a boundary with
        // such a span, reproduce only the source gap rather than starting an extra blank paragraph.
        let literal = lines[group[0]].literal.is_some();
        if index > 0 {
            let previous = *grouping.groups[index - 1].last().expect("nonempty previous paragraph");
            if literal || lines[previous].literal.is_some() {
                for line in (previous + 1..group[0]).filter(|&line| !lines[line].removed) {
                    output.push(original[line].clone());
                    source_lines.push(line + 1);
                }
            } else if options.markdown {
                // Markdown: a blank line only where the source has one, so that a list stays tight, written as the
                // source's gap line without trailing spaces, so that a bare «>» keeps a quotation open.
                if let Some(gap) = (previous + 1..group[0]).find(|&line| !lines[line].removed) {
                    output.push(original[gap].trim_end().to_owned());
                    source_lines.push(gap + 1);
                }
            } else if !options.book {
                output.push(String::new());
                source_lines.push(previous + 2);
            }
        }
        if literal {
            output.extend(group.iter().map(|&line| original[line].clone()));
            source_lines.extend(group.iter().map(|&line| line + 1));
            reconstructed.push(group.iter().map(|&line| original[line].as_str()).collect::<Vec<_>>().join("\n"));
            continue;
        }
        let mut joined = joins::join(group, options, &petals, &lexicon, &joins, &mut audit, index + 1)?;
        joined.protected_punctuation = roadmap::punctuation_controls(&joined, &petals);
        let mut boundaries = sentences::segment(&joined, options, &petals, &evidence, &mut audit, index + 1)?;
        if petals.has("S_MISSING_TERMINAL") && !options.flowed {
            roadmap::missing_terminals(&joined, &lines, &mut boundaries, &mut audit, index + 1, &petals)?;
        }
        let mut positions = Vec::new();
        if petals.has("M_REVIEW_MARKERS") {
            positions.extend(joined.review.iter().chain(&boundaries.review).copied());
            // The paragraph marker belongs just after the earlier physical line's last surviving character.
            let mut seen = HashSet::new();
            for (at, source) in joined.map.iter().enumerate().rev() {
                if source.is_some_and(|s| review_lines.contains(&s.line) && seen.insert(s.line)) {
                    positions.push(at + 1);
                }
            }
        }
        // The source line on which each sentence begins: that of its first character with a source position (an
        // inserted separator has none), or else the paragraph's first line.
        let mut sentence_lines = Vec::with_capacity(boundaries.ends.len());
        let mut start = 0;
        for &end in &boundaries.ends {
            let first = joined.map.get(start..end).and_then(|map| map.iter().find_map(|source| *source));
            sentence_lines.push(first.map_or(group[0] + 1, |source| source.line));
            start = end;
        }
        let mut rendered = render(&joined.text, &boundaries.ends, &mut positions, &options.marker);
        sentence_count += rendered.len();
        if options.book && rendered.len() > 1 {
            rendered = vec![rendered.join(if options.double_space { "  " } else { " " })];
        }
        let first = &lines[group[0]];
        if first.prefixed
            && let Some(prefix) = &options.prefix
        {
            for line in &mut rendered {
                line.insert_str(0, prefix);
            }
        }
        if options.markdown {
            // Every output line opens with the first source line's quotation markers and indentation; after a list
            // item's first line the sentences are indented under its text, so that each stays in the item. A hard
            // line break at the paragraph's end keeps its two spaces (a backslash break is part of the text).
            let continuation = format!("{}{}", first.lead, " ".repeat(paragraphs::list_marker_width(&first.text)));
            for (number, line) in rendered.iter_mut().enumerate() {
                line.insert_str(0, if number == 0 { &first.lead } else { &continuation });
            }
            let last = &lines[*group.last().expect("nonempty paragraph")];
            if last.hard && let Some(line) = rendered.last_mut() {
                line.push_str("  ");
            }
        }
        if options.flowed {
            if group.len() == 1 && first.signature {
                rendered = vec!["-- ".into()];
            }
            if first.depth > 0 {
                let prefix = format!("{} ", ">".repeat(first.depth));
                for line in &mut rendered {
                    line.insert_str(0, &prefix);
                }
            }
        }
        // A format=flowed signature, or book flow, replaces the paragraph by one line, which begins on its first
        // line.
        if sentence_lines.len() != rendered.len() {
            sentence_lines = vec![group[0] + 1; rendered.len()];
        }
        source_lines.extend(sentence_lines);
        output.extend(rendered);
        reconstructed.push(joined.text);
    }

    // Count decisions before filtering, as the R result does. Warnings are data for the caller to display.
    let mut audit = audit.finish()?;
    let mut by_kind = BTreeMap::new();
    let mut by_rule = BTreeMap::new();
    let mut ambiguous_rules = BTreeMap::new();
    let mut ambiguous = 0;
    for row in &audit {
        *by_kind.entry(row.kind).or_default() += 1;
        *by_rule.entry(row.rule).or_default() += 1;
        if row.ambiguous {
            ambiguous += 1;
            *ambiguous_rules.entry(row.rule).or_insert(0usize) += 1;
        }
    }
    let summary = Summary {
        paragraphs: grouping.groups.len(),
        sentences: sentence_count,
        decisions: audit.len(),
        ambiguous,
        by_kind,
        by_rule,
        dictionary_language: language,
        dictionary_loaded: lexicon.checked(),
        paragraph_mode: options.paragraphs,
        indent_baseline: grouping.baseline,
        paragraph_end_lines: grouping.groups.iter().filter_map(|ids| ids.last().map(|id| id + 1)).collect(),
        double_space: evidence.double_space,
    };
    let mut warnings = Vec::new();
    let mut warning_codes = Vec::new();
    if joins.missing_lexicon() {
        warnings.push("No dictionary is available; lexical evidence at visible wrap hyphens is unknown.".into());
        warning_codes.push(WarningCode { code: "dictionary.unavailable", params: Vec::new() });
    }
    if options.warn && ambiguous > 0 {
        let mut rank: Vec<_> = ambiguous_rules.into_iter().collect();
        rank.sort_by_key(|(_, count)| std::cmp::Reverse(*count));
        let labels = rank.iter().take(3).map(|(rule, count)| format!("{rule}: {count}")).collect::<Vec<_>>().join(", ");
        let plural = if ambiguous == 1 { "" } else { "s" };
        let more = if rank.len() > 3 { ", ..." } else { "" };
        warnings
            .push(format!("reflow() made {ambiguous} ambiguous decision{plural} ({labels}{more}). Inspect the audit."));
        let params = vec![("count", ambiguous.to_string()), ("rules", format!("{labels}{more}"))];
        warning_codes.push(WarningCode { code: "audit.ambiguous", params });
    }
    if options.ambiguous_only {
        audit.retain(|row| row.ambiguous);
    }
    let wrap_profile = wrap_profile(&original);
    Ok(ReflowResult {
        text: output,
        source_lines,
        audit,
        summary,
        paragraphs: reconstructed,
        input: original,
        wrap_profile,
        warnings,
        warning_codes,
    })
}

fn render(text: &str, ends: &[usize], positions: &mut Vec<usize>, marker: &str) -> Vec<String> {
    // All decisions use character offsets. Build a byte index once for slicing the UTF-8 output.
    let bytes: Vec<_> = text.char_indices().map(|(index, _)| index).chain(std::iter::once(text.len())).collect();
    positions.sort_unstable();
    positions.dedup();
    let mut start = 0;
    let mut review = 0;
    let mut result = Vec::new();
    for &end in ends {
        let raw = &text[bytes[start]..bytes[end]];
        let trimmed = raw.trim();
        let leading_bytes = raw.len() - raw.trim_start().len();
        let first = start + raw[..leading_bytes].chars().count();
        let last = first + trimmed.chars().count();
        let mut line = String::new();
        let mut previous = first;
        let mut previous_marker = None;
        while review < positions.len() && positions[review] <= end {
            let at = positions[review].clamp(first, last);
            if !trimmed.is_empty() && previous_marker != Some(at) {
                line.push_str(&text[bytes[previous]..bytes[at]]);
                line.push_str(marker);
                previous = at;
                previous_marker = Some(at);
            }
            review += 1;
        }
        line.push_str(&text[bytes[previous]..bytes[last]]);
        result.push(line);
        start = end;
    }
    result
}

/// Browser compatibility entry point. The detailed API below exposes the same engine and audit.
#[wasm_bindgen]
pub fn reflow(input: &str, aggressive: bool) -> String {
    let options = Options { aggressive, ..Options::default() };
    reflow_with_options(input, &options).expect("default options have no overrides").output()
}

/// The processed text, written in the input format `from`, converted to the output format `to` (radio values:
/// plain, markdown, html, latex). The reflow itself runs on the input as written; see `formats`.
#[wasm_bindgen]
pub fn convert_format(text: &str, from: &str, to: &str) -> String {
    formats::convert(text, formats::Format::from_name(from), formats::Format::from_name(to))
}

/// Return the named rules in catalogue order for the browser to display.
#[wasm_bindgen]
pub fn rule_metadata() -> String {
    wire::catalogue(all_rules())
}
