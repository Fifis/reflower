//! The browser boundary: typed options in, plain text or JSON out.
//!
//! `ReflowOptions` wraps `Options` and the selected `Lexicon` for wasm-bindgen, with one setter per control
//! (`set_flag`, `set_language`, `set_paragraphs`, `set_fmt_margins`, and so on). `reflow_text`, `reflow_result`, and
//! `reflow_detailed` run the engine and return the text or hand-escaped JSON with the text, audit, and warnings.
//! `catalogue` serialises the rule catalogue for `rule_metadata`, and `ReflowOptions::active_rules` the rules that the
//! options activate, for the page's rule checkboxes; `analyse_spelling` and `learn_abbreviations` expose
//! `lexicon` and `sentences` helpers. No serialisation framework is used: this module owns all JSON escaping.

use crate::{
    Abbreviations, AuditRow, Dictionary, FmtMargins, IndentCapital, Language, Layout, Lexicon, NoDictionary, Options,
    ParagraphMode, ReflowOutput, ReflowResult, RuleInfo, SpellingAnalysis, SpellingEvidence, WarningCode, WordList,
    all_rules, reflow_with_lexicon, reflow_with_options,
};
use crate::petals::Petals;
use std::fmt::Write;
use wasm_bindgen::prelude::*;

/// Typed browser options. JavaScript supplies strings, numbers, and arrays through wasm-bindgen.
#[wasm_bindgen]
#[derive(Default)]
pub struct ReflowOptions {
    options: Options,
    dictionary: Option<Box<dyn Lexicon>>,
}

#[wasm_bindgen]
impl ReflowOptions {
    #[wasm_bindgen(constructor)]
    pub fn new() -> Self {
        Self::default()
    }

    pub fn set_flag(&mut self, name: &str, value: bool) -> Result<(), JsValue> {
        let target = match name {
            "aggressive" => &mut self.options.aggressive,
            "extended" => &mut self.options.extended,
            "mark" => &mut self.options.mark,
            "ambiguous_only" => &mut self.options.ambiguous_only,
            "repair_unmarked" => &mut self.options.repair_unmarked,
            "group_quotes" => &mut self.options.group_quotes,
            "warn" => &mut self.options.warn,
            "flowed" => &mut self.options.flowed,
            "delsp" => &mut self.options.delsp,
            "book" => &mut self.options.book,
            "double_space" => &mut self.options.double_space,
            "markdown" => &mut self.options.markdown,
            "html" => &mut self.options.html,
            "latex" => &mut self.options.latex,
            _ => return Err(js_error(format!("Unknown flag: {name}"))),
        };
        *target = value;
        Ok(())
    }

    /// Choose the language of the text: its rule word lists, its abbreviation classes (which replace any set
    /// earlier through `set_abbreviations`), and, for English, the bundled dictionary.
    pub fn set_language(&mut self, language: &str) -> Result<(), JsValue> {
        let language = parse_language(language)?;
        self.options.language = language;
        self.options.abbreviations = Abbreviations::for_language(language);
        Ok(())
    }

    pub fn set_max_empty_lines(&mut self, limit: u32) {
        self.options.max_empty_lines = limit as usize;
    }

    pub fn set_paragraphs(&mut self, mode: &str) -> Result<(), JsValue> {
        self.options.paragraphs = match mode {
            "blank" => ParagraphMode::Blank,
            "indent" => ParagraphMode::Indent,
            "both" => ParagraphMode::Both,
            _ => return Err(js_error("Paragraph mode must be blank, indent, or both.")),
        };
        Ok(())
    }

    pub fn set_fmt_margins(&mut self, mode: &str) -> Result<(), JsValue> {
        self.options.fmt_margins = match mode {
            "legacy" => FmtMargins::Legacy,
            "uniform" => FmtMargins::Uniform,
            "crown" => FmtMargins::Crown,
            "tagged" => FmtMargins::Tagged,
            _ => return Err(js_error("Margin mode must be legacy, uniform, crown, or tagged.")),
        };
        Ok(())
    }

    pub fn set_indentation(
        &mut self,
        minimum: f64,
        baseline: Option<f64>,
        capital: &str,
        tab_width: u32,
    ) -> Result<(), JsValue> {
        self.options.indent_capital = match capital {
            "prefer" => IndentCapital::Prefer,
            "required" => IndentCapital::Required,
            "ignore" => IndentCapital::Ignore,
            _ => return Err(js_error("Indentation capital policy must be prefer, required, or ignore.")),
        };
        self.options.indent_min = minimum;
        self.options.indent_base = baseline;
        self.options.tab_width = tab_width as usize;
        Ok(())
    }

    pub fn set_layout(&mut self, layout: &str) -> Result<(), JsValue> {
        self.options.layout = match layout {
            "audit" => Layout::Audit,
            "johnflux" => Layout::Johnflux,
            "ignore" => Layout::Ignore,
            _ => return Err(js_error("Layout must be audit, johnflux, or ignore.")),
        };
        Ok(())
    }

    pub fn set_marker(&mut self, marker: String) {
        self.options.marker = marker;
    }

    pub fn set_prefix(&mut self, prefix: Option<String>) {
        self.options.prefix = prefix;
    }

    pub fn set_petals(&mut self, include: Vec<String>, exclude: Vec<String>) {
        self.options.include = include;
        self.options.exclude = exclude;
    }

    /// The IDs of the rules these options activate, the reader's `set_petals` choices included, in catalogue order,
    /// as a JSON array. The page ticks its rule checkboxes from it, once with empty choices for the defaults and once
    /// with the reader's, so that the policies, prerequisites, and required rule of `data/rules.tsv` are interpreted by
    /// `petals.rs` alone.
    pub fn active_rules(&self) -> Result<String, JsValue> {
        active_rules_json(&self.options).map_err(js_error)
    }

    pub fn set_overrides(&mut self, ids: Vec<String>, choices: Vec<String>) -> Result<(), JsValue> {
        if ids.len() != choices.len() {
            return Err(js_error("Each override ID needs a choice."));
        }
        self.options.overrides = ids.into_iter().zip(choices).collect();
        Ok(())
    }

    pub fn set_abbreviations(&mut self, class: &str, words: Vec<String>) -> Result<(), JsValue> {
        let target = match class {
            "title" => &mut self.options.abbreviations.title,
            "reference" => &mut self.options.abbreviations.reference,
            "connective" => &mut self.options.abbreviations.connective,
            "flexible" => &mut self.options.abbreviations.flexible,
            _ => return Err(js_error(format!("Unknown abbreviation class: {class}"))),
        };
        *target = words;
        Ok(())
    }

    pub fn set_wordlist(&mut self, words: Vec<String>, ignore_case: bool, unknown_words: bool) {
        self.dictionary = Some(Box::new(WordList::new(words, ignore_case, (!unknown_words).then_some(false))));
    }

    pub fn set_hunspell_dictionary(
        &mut self,
        dictionary: &str,
        affixes: &str,
        extra: Vec<String>,
    ) -> Result<(), JsValue> {
        let mut lexicon = Dictionary::combined(&[], extra);
        lexicon.add_hunspell(dictionary, affixes).map_err(js_error)?;
        self.dictionary = Some(Box::new(lexicon));
        Ok(())
    }

    pub fn use_bundled_dictionary(&mut self) {
        self.dictionary = None;
    }

    /// Process without spelling evidence, for a language that has no dictionary here (see `NoDictionary`).
    pub fn use_no_dictionary(&mut self) {
        self.dictionary = Some(Box::new(NoDictionary));
    }

    pub fn set_alto(&mut self, source_lines: Vec<u32>, complete_words: Vec<String>) -> Result<(), JsValue> {
        if source_lines.len() != complete_words.len() || source_lines.contains(&0) {
            return Err(js_error("Each complete ALTO word needs a one-based physical line."));
        }
        self.options.alto = source_lines.into_iter().map(|line| line as usize).zip(complete_words).collect();
        Ok(())
    }

    pub fn set_hyphenation(&mut self, patterns: Option<String>) {
        self.options.hyphenation = patterns;
    }
}

fn js_error(error: impl AsRef<str>) -> JsValue {
    JsValue::from_str(error.as_ref())
}

/// Read the text's language from the browser. The BCP 47 tags `en-GB`, `en-US`, `fr-FR`, `ru-RU`, and `uk-UA` are the
/// names at this boundary (UNIFY.md §5.1, step D1), with `und` or the browser's `NONE` for the generic choice; plain
/// `en` means British English, as on the language pages. The earlier `UK`, `GB`, `EN`, and `USA` remain accepted as
/// aliases. Matching is exact: a bare `uk` or `fr` is refused, so that `uk` is never read as British English.
fn parse_language(language: &str) -> Result<Language, JsValue> {
    language_from_tag(language)
        .ok_or_else(|| js_error("Language must be en-GB, en-US, fr-FR, ru-RU, uk-UA, or und (or NONE)."))
}

/// The matching of `parse_language`, kept free of `JsValue` so that native tests can check what is refused.
fn language_from_tag(language: &str) -> Option<Language> {
    match language {
        "en-GB" | "en" | "UK" | "GB" | "EN" => Some(Language::Uk),
        "en-US" | "USA" => Some(Language::Usa),
        "fr-FR" => Some(Language::French),
        "ru-RU" => Some(Language::Russian),
        "uk-UA" => Some(Language::Ukrainian),
        "und" | "NONE" => Some(Language::Generic),
        _ => None,
    }
}

impl ReflowOptions {
    fn run(&self, input: &str) -> Result<ReflowResult, String> {
        if let Some(dictionary) = &self.dictionary {
            reflow_with_lexicon(input, &self.options, dictionary.as_ref())
        } else {
            reflow_with_options(input, &self.options)
        }
    }
}

/// Reflow with the full browser options and return only the display text.
#[wasm_bindgen]
pub fn reflow_text(input: &str, configuration: &ReflowOptions) -> Result<String, JsValue> {
    configuration.run(input).map(|result| result.output()).map_err(js_error)
}

/// Reflower's structured audit and results, encoded for JSON.parse in the browser.
#[wasm_bindgen]
pub fn reflow_detailed(input: &str, configuration: &ReflowOptions) -> Result<String, JsValue> {
    configuration.run(input).map(|value| detailed_json(&value)).map_err(js_error)
}

/// Return JSON containing the text, audit, and warnings, with optional diagnostic details.
#[wasm_bindgen(js_name = reflow_result)]
pub fn reflow_result_json(input: &str, configuration: &ReflowOptions, details: bool) -> Result<String, JsValue> {
    let result = configuration.run(input).map_err(js_error)?;
    Ok(result_json(&ReflowOutput::from_result(result, details)))
}

/// Explain how the selected bundled dictionary accepts a word, if it does.
#[wasm_bindgen]
pub fn analyse_spelling(word: &str, language: &str) -> Result<String, JsValue> {
    let analysis = Dictionary::bundled(parse_language(language)?).analyse(word);
    Ok(spelling_json(&analysis))
}

/// Suggest, without applying, abbreviation forms from the document's physical lines.
#[wasm_bindgen(js_name = learn_abbreviations)]
pub fn suggest_abbreviations(lines: Vec<String>, min_count: f64, min_ratio: f64) -> Result<String, JsValue> {
    let candidates = crate::learn_abbreviations(&lines, min_count, min_ratio).map_err(js_error)?;
    let mut out = String::from("[");
    for (i, candidate) in candidates.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        out.push_str("{\"form\":");
        string(&mut out, &candidate.form);
        write!(out, ",\"count\":{},\"total\":{},\"ratio\":{}}}", candidate.count, candidate.total, candidate.ratio)
            .unwrap();
    }
    out.push(']');
    Ok(out)
}

// Only output travels through JSON. Options arrive as typed values, so the browser needs no Rust JSON parser.
fn string(out: &mut String, text: &str) {
    out.push('"');
    for symbol in text.chars() {
        match symbol {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\0'..='\u{1f}' => write!(out, "\\u{:04x}", symbol as u32).unwrap(),
            other => out.push(other),
        }
    }
    out.push('"');
}

fn strings(out: &mut String, values: &[String]) {
    out.push('[');
    for (i, value) in values.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        string(out, value);
    }
    out.push(']');
}

fn spelling_json(analysis: &SpellingAnalysis) -> String {
    let mut out = format!("{{\"accepted\":{},\"language\":", analysis.accepted);
    // Only a bundled dictionary names its language; a supplied pair or an extra term gives null.
    match analysis.language.and_then(Language::bundled_pair) {
        Some(pair) => string(&mut out, pair),
        None => out.push_str("null"),
    }
    out.push_str(",\"evidence\":");
    // Keep word and stem strings in the shared JSON encoder, with explicit nulls for missing evidence or flags.
    match &analysis.evidence {
        None => out.push_str("null"),
        Some(SpellingEvidence::Extra) => out.push_str("{\"kind\":\"extra\"}"),
        Some(SpellingEvidence::Number) => out.push_str("{\"kind\":\"number\"}"),
        Some(SpellingEvidence::Entry { stem }) => {
            out.push_str("{\"kind\":\"entry\",\"stem\":");
            string(&mut out, stem);
            out.push('}');
        }
        Some(SpellingEvidence::Affixed { stem, prefix, suffix }) => {
            out.push_str("{\"kind\":\"affixed\",\"stem\":");
            string(&mut out, stem);
            for (name, flag) in [("prefix", prefix), ("suffix", suffix)] {
                write!(out, ",\"{name}\":").unwrap();
                if let Some(flag) = flag {
                    string(&mut out, flag.encode_utf8(&mut [0; 4]));
                } else {
                    out.push_str("null");
                }
            }
            out.push('}');
        }
        Some(SpellingEvidence::Compound { parts }) => {
            out.push_str("{\"kind\":\"compound\",\"parts\":");
            strings(&mut out, parts);
            out.push('}');
        }
    }
    out.push('}');
    out
}

fn counts(out: &mut String, values: &std::collections::BTreeMap<&str, usize>) {
    out.push('{');
    for (i, (kind, count)) in values.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        string(out, kind);
        write!(out, ":{count}").unwrap();
    }
    out.push('}');
}

/// The JSON array behind `ReflowOptions::active_rules`.
fn active_rules_json(options: &Options) -> Result<String, String> {
    let petals = Petals::from_options(options)?;
    let mut out = String::from("[");
    for rule in all_rules().iter().filter(|rule| petals.has(rule.id)) {
        if out.len() > 1 {
            out.push(',');
        }
        string(&mut out, rule.id);
    }
    out.push(']');
    Ok(out)
}

pub(crate) fn catalogue(rules: &[RuleInfo]) -> String {
    let mut out = String::from("[");
    for (i, rule) in rules.iter().enumerate() {
        if i != 0 {
            out.push(',');
        }
        out.push_str("{\"id\":");
        string(&mut out, rule.id);
        for (key, value) in [
            ("label", rule.id),
            ("description", rule.description),
            ("pass", rule.pass),
            ("policy", rule.policy),
            ("requires", rule.requires),
            ("audit", rule.audit),
        ] {
            write!(out, ",\"{key}\":").unwrap();
            string(&mut out, value);
        }
        write!(out, ",\"default\":{},\"required\":{}}}", rule.default, rule.required).unwrap();
    }
    out.push(']');
    out
}

fn audit_json(out: &mut String, audit: &[AuditRow]) {
    out.push('[');
    for (i, row) in audit.iter().enumerate() {
        if i != 0 {
            out.push(',');
        }
        out.push_str("{\"id\":");
        string(out, &row.id);
        write!(
            out,
            ",\"paragraph\":{},\"line\":{},\"column\":{},\"ambiguous\":{}",
            row.paragraph, row.line, row.column, row.ambiguous
        )
        .unwrap();
        for (key, value) in [
            ("kind", row.kind),
            ("rule", row.rule),
            ("choice", row.choice),
            ("alternative", row.alternative.as_str()),
            ("evidence", row.evidence.as_str()),
            ("context", row.context.as_str()),
        ] {
            write!(out, ",\"{key}\":").unwrap();
            string(out, value);
        }
        out.push('}');
    }
    out.push(']');
}

/// `[{"code":"…","params":{"name":value,…}},…]`, parallel to "warnings". A value of decimal digits only is a count
/// and is written as a number, so that the page can choose its plural form; any other value is a string.
fn warning_codes_json(out: &mut String, codes: &[WarningCode]) {
    out.push('[');
    for (index, warning) in codes.iter().enumerate() {
        if index > 0 {
            out.push(',');
        }
        out.push_str("{\"code\":");
        string(out, warning.code);
        out.push_str(",\"params\":{");
        for (position, (name, value)) in warning.params.iter().enumerate() {
            if position > 0 {
                out.push(',');
            }
            string(out, name);
            out.push(':');
            if !value.is_empty() && value.bytes().all(|byte| byte.is_ascii_digit()) {
                out.push_str(value);
            } else {
                string(out, value);
            }
        }
        out.push_str("}}");
    }
    out.push(']');
}

fn result_json(result: &ReflowOutput) -> String {
    if let ReflowOutput::Detailed(result) = result {
        return detailed_json(result);
    }
    let mut out = String::from("{\"text\":");
    strings(&mut out, result.text());
    out.push_str(",\"warnings\":");
    strings(&mut out, result.warnings());
    out.push_str(",\"warning_codes\":");
    warning_codes_json(&mut out, result.warning_codes());
    out.push_str(",\"audit\":");
    audit_json(&mut out, result.audit());
    out.push('}');
    out
}

pub fn detailed_json(result: &ReflowResult) -> String {
    let mut out = String::from("{\"text\":");
    strings(&mut out, &result.text);
    out.push_str(",\"paragraphs\":");
    strings(&mut out, &result.paragraphs);
    out.push_str(",\"input\":");
    strings(&mut out, &result.input);
    write!(out, ",\"source_lines\":{:?}", result.source_lines).unwrap();
    out.push_str(",\"warnings\":");
    strings(&mut out, &result.warnings);
    out.push_str(",\"warning_codes\":");
    warning_codes_json(&mut out, &result.warning_codes);
    out.push_str(",\"audit\":");
    audit_json(&mut out, &result.audit);

    // Numeric vectors use the same bracket and comma syntax as their Rust debug representation.
    let s = &result.summary;
    write!(
        out,
        ",\"summary\":{{\"paragraphs\":{},\"sentences\":{},\"decisions\":{},\"ambiguous\":{},",
        s.paragraphs, s.sentences, s.decisions, s.ambiguous
    )
    .unwrap();
    write!(
        out,
        "\"dictionary_loaded\":{},\"double_space\":{},\"paragraph_end_lines\":{:?},",
        s.dictionary_loaded, s.double_space, s.paragraph_end_lines
    )
    .unwrap();
    out.push_str("\"dictionary_language\":");
    string(&mut out, s.dictionary_language);
    out.push_str(",\"paragraph_mode\":");
    string(
        &mut out,
        match s.paragraph_mode {
            ParagraphMode::Blank => "blank",
            ParagraphMode::Indent => "indent",
            ParagraphMode::Both => "both",
        },
    );
    out.push_str(",\"indent_baseline\":");
    if let Some(baseline) = s.indent_baseline {
        write!(out, "{baseline}").unwrap();
    } else {
        out.push_str("null");
    }
    out.push_str(",\"by_kind\":");
    counts(&mut out, &s.by_kind);
    out.push_str(",\"by_rule\":");
    counts(&mut out, &s.by_rule);

    let p = &result.wrap_profile;
    write!(
        out,
        "}},\"wrap_profile\":{{\"lines\":{},\"nonblank\":{},\"paragraphs\":{},\"interior_lines\":{},",
        p.lines, p.nonblank, p.paragraphs, p.interior_lines
    )
    .unwrap();
    write!(
        out,
        "\"line_end_hyphens\":{},\"paragraph_end_lines\":{:?},\"hyphen_lines\":{:?},\"widths\":{:?},",
        p.line_end_hyphens, p.paragraph_end_lines, p.hyphen_lines, p.widths
    )
    .unwrap();
    out.push_str("\"width_quantiles\":[");
    for (i, value) in p.width_quantiles.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        if let Some(value) = value {
            write!(out, "{value}").unwrap();
        } else {
            out.push_str("null");
        }
    }
    out.push_str("],\"modal_widths\":[");
    for (i, (width, count)) in p.modal_widths.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        write!(out, "{{\"width\":{width},\"count\":{count}}}").unwrap();
    }
    out.push_str("]}}");
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The defaults follow the options' policies; the reader's choices add and remove rules, an included child brings
    /// its prerequisite, an excluded parent silences its child, and the required rule stays; unknown IDs are refused.
    #[test]
    fn active_rules_follow_policies_and_choices() {
        let ids = |options: &Options| -> Vec<String> {
            let json = active_rules_json(options).unwrap();
            let inner = json.strip_prefix('[').unwrap().strip_suffix(']').unwrap();
            inner.split(',').map(|id| id.trim_matches('"').to_owned()).collect()
        };
        let has = |list: &[String], id: &str| list.iter().any(|entry| entry == id);
        let mut options = Options::default();
        let defaults = ids(&options);
        assert!(has(&defaults, "P_BLANK") && has(&defaults, "S_PARAGRAPH_END") && !has(&defaults, "P_HEADING"));
        let order: Vec<&str> = all_rules().iter().map(|rule| rule.id).filter(|id| has(&defaults, id)).collect();
        assert_eq!(defaults, order, "catalogue order");
        options.extended = true;
        assert!(has(&ids(&options), "P_HEADING"));

        let mut options = Options::default();
        options.include = vec!["J_JOHNFLUX_SPLIT".to_owned()];
        options.exclude = vec!["P_BLANK".to_owned(), "S_MONTH".to_owned()];
        let chosen = ids(&options);
        assert!(has(&chosen, "J_JOHNFLUX_SPLIT") && has(&chosen, "J_JOHNFLUX"), "a child brings its prerequisite");
        assert!(!has(&chosen, "P_BLANK"));
        assert!(!has(&chosen, "S_MONTH") && !has(&chosen, "S_MONTH_BEFORE_CAPITAL"), "an excluded parent");
        options.exclude = vec!["S_PARAGRAPH_END".to_owned()];
        assert!(active_rules_json(&options).is_err(), "the required rule cannot be excluded");
        options.exclude = vec!["NO_SUCH_RULE".to_owned()];
        assert!(active_rules_json(&options).is_err());
    }

    #[test]
    fn compact_and_detailed_results_share_audit_ids_and_warnings() {
        let mut configuration = ReflowOptions::new();
        configuration.set_flag("warn", true).unwrap();
        configuration.set_fmt_margins("uniform").unwrap();
        let input = "The iris met Dr. Rose.\n  Another bed bloomed.";
        let compact = reflow_result_json(input, &configuration, false).unwrap();
        let detailed = reflow_result_json(input, &configuration, true).unwrap();
        assert!(compact.contains("\"text\":[\"The iris met Dr. Rose.\",\"\",\"Another bed bloomed.\"]"));
        assert!(compact.contains("\"id\":\"1:16:sentence\""));
        assert!(compact.contains("ambiguous decisions"));
        // The warning's code and parameters accompany its English text, identically in both forms (C3).
        let codes = |json: &str| {
            let after = json.split_once(",\"warning_codes\":").unwrap().1;
            after.split_once(",\"audit\":").unwrap().0.to_owned()
        };
        let expected = r#"[{"code":"audit.ambiguous","params":{"count":2,"rules":"P_INDENT_CHANGE: 1, S_TITLE: 1"}}]"#;
        assert_eq!(codes(&compact), expected);
        assert_eq!(codes(&compact), codes(&detailed));
        assert!(!compact.contains("\"summary\":"));
        assert!(detailed.contains("\"summary\":"));
        assert!(detailed.contains("\"input\":"));
        // The detailed form alone maps each output line to the source line on which it begins (here a paragraph
        // split by indentation: the inserted empty line and the second paragraph both point to line 2).
        assert!(detailed.contains("\"source_lines\":[1, 2, 2],"));
        assert!(!compact.contains("\"source_lines\":"));
        let audit = compact.split_once("\"audit\":").unwrap().1.strip_suffix('}').unwrap();
        assert_eq!(audit, detailed.split_once("\"audit\":").unwrap().1.split_once(",\"summary\":").unwrap().0);
    }

    #[test]
    fn bundled_spelling_analysis_json_distinguishes_entries_affixes_and_compounds() {
        let entry = analyse_spelling("co-operate", "GB").unwrap();
        let affixed = analyse_spelling("co-operates", "GB").unwrap();
        let compound = analyse_spelling("inter-national", "USA").unwrap();
        assert!(entry.contains("\"kind\":\"entry\",\"stem\":\"co-operate\""));
        assert!(affixed.contains("\"kind\":\"affixed\",\"stem\":\"co-operate\",\"prefix\":null,\"suffix\":"));
        assert!(compound.contains("\"language\":\"en_US\",\"evidence\":{\"kind\":\"compound\""));
        assert!(analyse_spelling("29th", "GB").unwrap().contains("\"kind\":\"number\""));
        assert_eq!(
            analyse_spelling("qzqxqzqx", "GB").unwrap(),
            "{\"accepted\":false,\"language\":null,\"evidence\":null}"
        );
        let custom = Dictionary::combined(&[], ["thistle-powered"]).analyse("thistle-powered");
        assert!(spelling_json(&custom).contains("\"kind\":\"extra\""));
    }

    #[test]
    fn supplied_hunspell_pair_controls_reflow_through_the_binding() {
        let mut configuration = ReflowOptions::new();
        configuration.set_hunspell_dictionary("1\nflorivorax", "SET UTF-8", vec![]).unwrap();
        let input = "A florivo-\nrax bowed.";
        assert_eq!(reflow_text(input, &configuration).unwrap(), "A florivorax bowed.");
        configuration.use_bundled_dictionary();
        assert_eq!(reflow_text(input, &configuration).unwrap(), "A florivo-rax bowed.");
    }

    /// Without a dictionary (the International page) only spelling evidence is lost: a visible hyphen is kept and
    /// marked unknown with one warning, an unmarked split stays, and paragraphs and sentences are found as before.
    #[test]
    fn no_dictionary_keeps_layout_decisions_and_marks_hyphens_unknown() {
        let mut configuration = ReflowOptions::new();
        let input = "Der Sonnen-\nschein kam. Es war\nwarm.\n\nNeuer Absatz.";
        configuration.use_no_dictionary();
        let result = configuration.run(input).unwrap();
        assert_eq!(result.output(), "Der Sonnen-schein kam.\nEs war warm.\n\nNeuer Absatz.");
        let hyphen = result.audit.iter().find(|row| row.kind == "hyphen").unwrap();
        assert_eq!((hyphen.id.as_str(), hyphen.rule, hyphen.choice), ("1:11:hyphen", "H_UNKNOWN", "retain"));
        assert_eq!(result.warnings.len(), 1);
        assert_eq!(result.warning_codes, [WarningCode { code: "dictionary.unavailable", params: vec![] }]);
        let json = reflow_result_json(input, &configuration, false).unwrap();
        assert!(json.contains(",\"warning_codes\":[{\"code\":\"dictionary.unavailable\",\"params\":{}}],"));
        assert!(!result.summary.dictionary_loaded);
        assert_eq!(reflow_text("They will set\ntle disputes.", &configuration).unwrap(), "They will set tle disputes.");
        configuration.use_bundled_dictionary();
        assert_eq!(reflow_text("They will set\ntle disputes.", &configuration).unwrap(), "They will settle disputes.");
    }

    /// Markdown input: list items, a quotation, and a hard line break start paragraphs (`P_MARKDOWN_BLOCK`), a heading
    /// and indented code are kept (`F_MARKDOWN_LITERAL`), and only prose is rejoined; blank lines appear only where the
    /// source has them, quotation markers and indentation are repeated, and an item's sentences stay in the item.
    /// Audit IDs keep source coordinates, the quotation's column counting its «> ». The same text as plain prose loses
    /// that structure; an override joins an item back; contradictory options are refused.
    #[test]
    fn markdown_keeps_its_blocks_and_rejoins_its_prose() {
        let input = "# Garden\n- Tulips open in\n  April. Roses follow.\n- Asters\nwait.\n> Lilies bloom\n> in June.\n\
            Hard break  \nhere.\n\n    code  stays\n";
        let mut configuration = ReflowOptions::new();
        configuration.set_flag("markdown", true).unwrap();
        let result = configuration.run(input).unwrap();
        assert_eq!(
            result.output(),
            "# Garden\n- Tulips open in April.\n  Roses follow.\n- Asters wait.\n> Lilies bloom in June.\n\
             Hard break  \nhere.\n\n    code  stays"
        );
        let rows: Vec<_> = result
            .audit
            .iter()
            .filter(|row| matches!(row.rule, "P_MARKDOWN_BLOCK" | "F_MARKDOWN_LITERAL"))
            .map(|row| (row.id.as_str(), row.line, row.column, row.rule, row.choice, row.ambiguous))
            .collect();
        assert_eq!(
            rows,
            [
                ("1:1:literal", 1, 1, "F_MARKDOWN_LITERAL", "keep", false),
                ("4:1:paragraph", 4, 1, "P_MARKDOWN_BLOCK", "split", false),
                ("6:3:paragraph", 6, 3, "P_MARKDOWN_BLOCK", "split", false),
                ("8:1:paragraph", 8, 1, "P_MARKDOWN_BLOCK", "split", false),
                ("9:1:paragraph", 9, 1, "P_MARKDOWN_BLOCK", "split", false),
                ("11:1:literal", 11, 1, "F_MARKDOWN_LITERAL", "keep", false),
            ]
        );
        let quotation = result.audit.iter().find(|row| row.id == "6:3:paragraph").unwrap();
        assert_eq!(quotation.evidence, "Markdown: quotation level previous=0, current=1");

        // The reviewer may keep the second item with the first: the override joins them as prose, so its marker
        // becomes ordinary text after a full stop and starts no sentence of its own.
        configuration.options.overrides = vec![("4:1:paragraph".into(), "keep".into())];
        let kept = configuration.run(input).unwrap().output().to_string();
        assert!(kept.starts_with("# Garden\n- Tulips open in April.\n  Roses follow. - Asters wait.\n> "), "{kept}");
        configuration.options.overrides.clear();

        // Plain text, the default: the same source is reflowed as prose, without Markdown's structure.
        configuration.set_flag("markdown", false).unwrap();
        let plain = configuration.run(input).unwrap();
        assert!(plain.audit.iter().all(|row| !row.rule.contains("MARKDOWN")));
        assert!(plain.output().contains("> in June."), "{}", plain.output());

        // Spaces inside a code span closed on its line are literal in Markdown; elsewhere, and in plain text, a run of
        // spaces is one space. An unpaired backtick opens no span.
        let spans = "Run `a  b` and ``c ` d  e``,\nnot `f  g\nor h  i.\n";
        assert_eq!(configuration.run(spans).unwrap().output(), "Run `a b` and ``c ` d e``, not `f g or h i.");
        configuration.set_flag("markdown", true).unwrap();
        let code = configuration.run(spans).unwrap();
        assert_eq!(code.output(), "Run `a  b` and ``c ` d  e``, not `f g or h i.");
        configuration.set_flag("markdown", false).unwrap();

        // Markdown carries its own quotation marks and paragraph rule.
        configuration.set_flag("markdown", true).unwrap();
        configuration.set_flag("flowed", true).unwrap();
        assert!(configuration.run(input).unwrap_err().starts_with("Markdown handles its own quotation marks"));
        configuration.set_flag("flowed", false).unwrap();
        configuration.options.paragraphs = crate::ParagraphMode::Indent;
        assert!(configuration.run(input).unwrap_err().starts_with("Markdown separates paragraphs by blank lines"));
    }

    /// HTML input (`F_HTML_LITERAL`): a `<pre>` element and a comment spanning lines keep their lines, prose with
    /// its tags is rejoined and segmented, and audit IDs keep source coordinates. As plain text the same source loses
    /// that protection; the output converts to Markdown with the tags removed; two input formats at once are refused.
    #[test]
    fn html_keeps_its_literal_elements_and_rejoins_its_prose() {
        let input = "<p>The garden lies quiet in the early\nmorning light. Birds sing in the old\ntrees.</p>\n<pre>\n\
            keep   this\n  layout\n</pre>\n<!-- a note\nspanning lines -->\n";
        let mut configuration = ReflowOptions::new();
        configuration.set_flag("html", true).unwrap();
        let result = configuration.run(input).unwrap();
        assert_eq!(
            result.output(),
            "<p>The garden lies quiet in the early morning light.\nBirds sing in the old trees.</p>\n<pre>\n\
             keep   this\n  layout\n</pre>\n<!-- a note\nspanning lines -->"
        );
        let rows: Vec<_> = result
            .audit
            .iter()
            .filter(|row| row.rule == "F_HTML_LITERAL")
            .map(|row| (row.id.as_str(), row.line, row.column, row.choice, row.ambiguous, row.evidence.as_str()))
            .collect();
        assert_eq!(
            rows,
            [
                ("4:1:literal", 4, 1, "keep", false, "HTML <pre> element; 4 lines"),
                ("8:1:literal", 8, 1, "keep", false, "HTML comment; 2 lines"),
            ]
        );
        let markdown = crate::convert_format(&result.output(), "html", "markdown");
        let prose = "The garden lies quiet in the early morning light.\nBirds sing in the old trees.\n";
        assert!(markdown.starts_with(prose), "{markdown}");
        assert!(markdown.contains("keep   this\n  layout") && !markdown.contains('<'), "{markdown}");

        configuration.set_flag("html", false).unwrap();
        let plain = configuration.run(input).unwrap();
        assert!(plain.audit.iter().all(|row| row.rule != "F_HTML_LITERAL"));
        assert!(!plain.output().contains("keep   this"), "{}", plain.output());

        configuration.set_flag("html", true).unwrap();
        configuration.set_flag("markdown", true).unwrap();
        assert!(configuration.run(input).unwrap_err().starts_with("Choose at most one input format"));
    }

    /// LaTeX input (`F_LATEX_LITERAL`, with `S_FORMAT_MATH` active without the extended rules): the preamble and
    /// ending, a sectioning command, a line holding a comment, and a verbatim environment keep their lines; prose is
    /// rejoined, a full stop inside `$…$` ends no sentence, and an escaped `\%` is no comment. As plain text the
    /// comment would swallow the next line's words.
    #[test]
    fn latex_keeps_its_structure_and_comments_and_rejoins_its_prose() {
        let input = "\\documentclass{article}\n\\begin{document}\n\\section{Garden}\nThe garden lies quiet in the \
            early\nmorning light; it costs 5\\% of\nthe price. Roses $a.\nb$ bloom. % a note\n\\begin{verbatim}\n\
            keep   this\n\\end{verbatim}\n\\end{document}\n";
        let mut configuration = ReflowOptions::new();
        configuration.set_flag("latex", true).unwrap();
        let result = configuration.run(input).unwrap();
        assert_eq!(
            result.output(),
            "\\documentclass{article}\n\\begin{document}\n\\section{Garden}\nThe garden lies quiet in the early \
             morning light; it costs 5\\% of the price.\nRoses $a.\nb$ bloom. % a note\n\\begin{verbatim}\n\
             keep   this\n\\end{verbatim}\n\\end{document}"
        );
        let rows: Vec<_> = result
            .audit
            .iter()
            .filter(|row| row.rule == "F_LATEX_LITERAL")
            .map(|row| (row.id.as_str(), row.line, row.column, row.evidence.as_str()))
            .collect();
        assert_eq!(
            rows,
            [
                ("1:1:literal", 1, 1, "LaTeX preamble; 2 lines"),
                ("3:1:literal", 3, 1, "LaTeX structural command; 1 lines"),
                ("7:1:literal", 7, 1, "LaTeX line with a comment; 1 lines"),
                ("8:1:literal", 8, 1, "LaTeX verbatim environment; 3 lines"),
                ("11:1:literal", 11, 1, "LaTeX document ending; 1 lines"),
            ]
        );
        let plain_text = crate::convert_format(&result.output(), "latex", "plain");
        assert!(plain_text.starts_with("\n\\section{Garden}\nThe garden lies quiet") && plain_text.contains("5\\%"));

        configuration.set_flag("latex", false).unwrap();
        let plain = configuration.run(input).unwrap();
        assert!(plain.output().contains("% a note \\begin{verbatim}"), "{}", plain.output());
    }

    /// The tags of step D1 and the older aliases choose the same bundled dictionary; a Ukrainian `uk` is refused.
    #[test]
    fn language_tags_and_their_aliases_choose_the_same_dictionary() {
        for (tags, language) in [(["en-GB", "en", "UK", "GB", "EN"].as_slice(), Language::Uk),
                                 (["en-US", "USA"].as_slice(), Language::Usa),
                                 (["fr-FR"].as_slice(), Language::French),
                                 (["ru-RU"].as_slice(), Language::Russian),
                                 (["uk-UA"].as_slice(), Language::Ukrainian),
                                 (["und", "NONE"].as_slice(), Language::Generic)] {
            for tag in tags {
                assert_eq!(language_from_tag(tag), Some(language), "{tag}");
            }
        }
        for tag in ["uk", "en-gb", "fr", ""] {
            assert_eq!(language_from_tag(tag), None, "{tag}");
        }
        let mut configuration = ReflowOptions::new();
        configuration.set_language("en-US").unwrap();
        assert_eq!(configuration.options.language, Language::Usa);
        assert!(analyse_spelling("colorful", "en-US").unwrap().contains("\"language\":\"en_US\""));
        // Choosing a language brings its abbreviation classes with it; the generic choice brings none.
        configuration.set_language("ru-RU").unwrap();
        assert_eq!(configuration.options.language, Language::Russian);
        assert!(configuration.options.abbreviations.title.contains(&"им".to_owned()));
        configuration.set_language("NONE").unwrap();
        assert!(configuration.options.abbreviations.title.is_empty());
    }

    #[test]
    fn json_string_escapes_control_characters_and_quotes() {
        let mut output = String::new();
        super::string(&mut output, "é\r\n\t\"\\\u{0}\u{1f}");
        assert_eq!(output, "\"é\\r\\n\\t\\\"\\\\\\u0000\\u001f\"");
    }
}
