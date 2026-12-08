//! The decision audit: one source-addressed row for every paragraph, layout, hyphen, join, sentence, or OCR decision.
//!
//! A pass describes each decision as a `Decision` (kind, rule ID, choice, alternative, ambiguity, evidence), asks
//! `Audit::resolve` whether a caller override replaces the choice, and then calls `Audit::record` with its one-based
//! source line and column. `Audit::finish` rejects unused overrides and returns the `AuditRow`s in reading order.
//! Which rules apply is decided by `petals`; this module only validates and stores outcomes.

use crate::Source;
use std::collections::{HashMap, HashSet};

/// One source-addressed decision, in the same reading order and coordinate system as the R audit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AuditRow {
    pub id: String,
    pub paragraph: usize,
    pub line: usize,
    pub column: usize,
    pub kind: &'static str,
    pub rule: &'static str,
    pub choice: &'static str,
    pub alternative: String,
    pub ambiguous: bool,
    pub evidence: String,
    pub context: String,
}

pub(crate) struct Decision {
    pub kind: &'static str,
    pub rule: &'static str,
    pub choice: &'static str,
    pub alternative: String,
    pub ambiguous: bool,
    pub evidence: String,
}

impl Decision {
    pub(crate) fn new(
        kind: &'static str,
        rule: &'static str,
        choice: &'static str,
        alternative: impl Into<String>,
        ambiguous: bool,
        evidence: impl Into<String>,
    ) -> Self {
        Self { kind, rule, choice, alternative: alternative.into(), ambiguous, evidence: evidence.into() }
    }
}

fn choices(kind: &str) -> &'static [&'static str] {
    match kind {
        "paragraph" | "layout" | "sentence" => &["split", "keep"],
        "hyphen" => &["drop", "retain", "space"],
        "join" => &["retain", "space"],
        "structure" => &["reflow"],
        "literal" => &["keep"],
        "ocr" => &["keep"],
        "noise" => &["omit", "keep"],
        _ => &[],
    }
}

pub(crate) struct Audit {
    overrides: Vec<String>,
    by_id: HashMap<String, &'static str>,
    used: HashSet<String>,
    rows: Vec<AuditRow>,
}

impl Audit {
    pub(crate) fn new(overrides: &[(String, String)]) -> Result<Self, String> {
        let mut audit = Self { overrides: Vec::new(), by_id: HashMap::new(), used: HashSet::new(), rows: Vec::new() };
        for (id, value) in overrides {
            // Validate coordinate syntax before a pass uses it. Keep the input order for error messages.
            let parts: Vec<_> = id.split(':').collect();
            if parts.len() != 3
                || parts[..2].iter().any(|s| s.is_empty() || !s.bytes().all(|b| b.is_ascii_digit()))
                || parts[2].is_empty()
                || !parts[2].bytes().all(|b| b.is_ascii_lowercase())
            {
                return Err(format!("Malformed override IDs: {id}"));
            }
            if audit.by_id.contains_key(id) {
                return Err(format!("Duplicated override IDs: {id}"));
            }
            let allowed = choices(parts[2]);
            if allowed.is_empty() {
                return Err(format!("Unknown decision kind in overrides: {}", parts[2]));
            }
            let Some(choice) = allowed.iter().copied().find(|candidate| *candidate == value) else {
                return Err(format!("Invalid override choices: {id} = {value} (allowed: {})", allowed.join("/")));
            };
            audit.by_id.insert(id.clone(), choice);
            audit.overrides.push(id.clone());
        }
        Ok(audit)
    }

    fn id(source: Source, kind: &str) -> String {
        format!("{}:{}:{kind}", source.line, source.column)
    }

    pub(crate) fn resolve(&mut self, source: Source, decision: &Decision) -> Result<&'static str, String> {
        if self.by_id.is_empty() {
            return Ok(decision.choice);
        }
        let id = Self::id(source, decision.kind);
        let Some(&wanted) = self.by_id.get(&id) else { return Ok(decision.choice) };
        // A structural ending, an explicit blank line, and an orphan hyphen have only one permitted choice.
        let only = match decision.rule {
            "P_BLANK" | "P_PROTECTED_BLOCK" | "S_PARAGRAPH_END" => Some("split"),
            "H_ORPHAN" => Some("keep"),
            _ => None,
        };
        if let Some(allowed) = only.filter(|allowed| *allowed != wanted) {
            return Err(format!(
                "Override {id} = {wanted} is not allowed for rule {} (allowed: {allowed}).",
                decision.rule
            ));
        }
        self.used.insert(id);
        Ok(wanted)
    }

    pub(crate) fn record(
        &mut self,
        paragraph: usize,
        source: Source,
        mut decision: Decision,
        context: String,
    ) -> Result<&'static str, String> {
        let final_choice = self.resolve(source, &decision)?;
        let id = Self::id(source, decision.kind);
        if self.by_id.contains_key(&id) {
            // Preserve the original decision in evidence when an override replaces its label.
            decision.evidence = format!(
                "Override of {}: {} -> {}; {}",
                decision.rule, decision.choice, final_choice, decision.evidence
            );
            if final_choice != decision.choice {
                decision.alternative = choices(decision.kind)
                    .iter()
                    .copied()
                    .filter(|choice| *choice != final_choice)
                    .collect::<Vec<_>>()
                    .join(" | ");
            }
            decision.rule = "OVERRIDE";
        }
        self.rows.push(AuditRow {
            id,
            paragraph,
            line: source.line,
            column: source.column,
            kind: decision.kind,
            rule: decision.rule,
            choice: final_choice,
            alternative: decision.alternative,
            ambiguous: decision.ambiguous,
            evidence: decision.evidence,
            context,
        });
        Ok(final_choice)
    }

    pub(crate) fn finish(mut self) -> Result<Vec<AuditRow>, String> {
        let unused: Vec<_> = self.overrides.iter().filter(|id| !self.used.contains(*id)).cloned().collect();
        if !unused.is_empty() {
            return Err(format!(
                "Unknown or obsolete override IDs: {}. Inspect a fresh audit of the original input.",
                unused.join(", ")
            ));
        }
        // The passes emit records at different times. Present them in reading order, with kind breaking ties.
        self.rows.sort_by_key(|row| (row.line, row.column, row.kind));
        Ok(self.rows)
    }
}
