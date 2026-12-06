use crate::{
    IndentCapital, Language, Layout, Options, ParagraphMode, ReflowResult, RuleInfo, WordList, reflow_with_lexicon,
    reflow_with_options,
};
use std::fmt::Write;
use wasm_bindgen::prelude::*;

/// Typed browser options. JavaScript supplies strings, numbers, and arrays through wasm-bindgen.
#[wasm_bindgen]
#[derive(Default)]
pub struct ReflowOptions {
    options: Options,
    dictionary: Option<WordList>,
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
            "mark" => &mut self.options.mark,
            "ambiguous_only" => &mut self.options.ambiguous_only,
            "repair_unmarked" => &mut self.options.repair_unmarked,
            "group_quotes" => &mut self.options.group_quotes,
            "warn" => &mut self.options.warn,
            "flowed" => &mut self.options.flowed,
            "delsp" => &mut self.options.delsp,
            _ => return Err(js_error(format!("Unknown flag: {name}"))),
        };
        *target = value;
        Ok(())
    }

    pub fn set_language(&mut self, language: &str) -> Result<(), JsValue> {
        self.options.language = match language {
            "UK" | "GB" | "EN" => Language::Uk,
            "USA" => Language::Usa,
            _ => return Err(js_error("Language must be UK, GB, EN, or USA.")),
        };
        Ok(())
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
        self.dictionary = Some(WordList::new(words, ignore_case, (!unknown_words).then_some(false)));
    }

    pub fn use_bundled_dictionary(&mut self) {
        self.dictionary = None;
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

impl ReflowOptions {
    fn run(&self, input: &str) -> Result<ReflowResult, String> {
        if let Some(dictionary) = &self.dictionary {
            reflow_with_lexicon(input, &self.options, dictionary)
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

pub fn detailed_json(result: &ReflowResult) -> String {
    let mut out = String::from("{\"text\":");
    strings(&mut out, &result.text);
    out.push_str(",\"paragraphs\":");
    strings(&mut out, &result.paragraphs);
    out.push_str(",\"input\":");
    strings(&mut out, &result.input);
    out.push_str(",\"warnings\":");
    strings(&mut out, &result.warnings);
    out.push_str(",\"audit\":[");
    for (i, row) in result.audit.iter().enumerate() {
        if i != 0 {
            out.push(',');
        }
        out.push_str("{\"id\":");
        string(&mut out, &row.id);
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
            string(&mut out, value);
        }
        out.push('}');
    }

    // Numeric vectors use the same bracket and comma syntax as their Rust debug representation.
    let s = &result.summary;
    write!(
        out,
        "],\"summary\":{{\"paragraphs\":{},\"sentences\":{},\"decisions\":{},\"ambiguous\":{},",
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
    #[test]
    fn json_string_escapes_control_characters_and_quotes() {
        let mut output = String::new();
        super::string(&mut output, "é\r\n\t\"\\\u{0}\u{1f}");
        assert_eq!(output, "\"é\\r\\n\\t\\\"\\\\\\u0000\\u001f\"");
    }
}
