//! Rule policy: which petals (named rules of `data/rules.tsv`) are active for a given `Options`.
//!
//! `all_rules` parses the ordered catalogue once into `RuleInfo` (ID, pass, default, required, policy, prerequisite,
//! audit label, description). `Petals::from_options` activates each rule whose policy the options satisfy (standard,
//! aggressive, extended, paragraph mode, flowed, and so on), adds the prerequisites of included rules, applies
//! `include` and `exclude` by rule ID or pass, and refuses to exclude a required rule. Every pass asks `Petals::has`
//! before applying a rule; `wire` serialises the catalogue for the browser. `Petals` also carries the word lists of
//! the run's language (`languages::profile`), so that each rule reaches its language's vocabulary through `profile`.

use crate::languages::{LanguageProfile, profile};
use crate::{Layout, Options, ParagraphMode};
use std::collections::HashSet;
use std::sync::LazyLock;

/// One named rule or refinement from the R catalogue.
#[derive(Debug)]
pub struct RuleInfo {
    pub id: &'static str,
    pub pass: &'static str,
    pub default: bool,
    pub required: bool,
    pub policy: &'static str,
    pub requires: &'static str,
    pub audit: &'static str,
    pub description: &'static str,
}

// Keep the catalogue in the original order. Parsing this built-in table once avoids repeating its strings
// in the policy layer and browser metadata.
pub fn all_rules() -> &'static [RuleInfo] {
    static RULES: LazyLock<Vec<RuleInfo>> = LazyLock::new(|| {
        include_str!("../data/rules.tsv")
            .lines()
            .skip(1)
            .map(|row| {
                let columns: Vec<_> = row.split('\t').collect();
                RuleInfo {
                    id: columns[0],
                    pass: columns[1],
                    default: columns[2] == "TRUE",
                    required: columns[3] == "TRUE",
                    policy: columns[4],
                    requires: columns[5],
                    audit: columns[6],
                    description: columns[7],
                }
            })
            .collect()
    });
    &RULES
}

pub(crate) struct Petals {
    active: HashSet<&'static str>,
    profile: &'static LanguageProfile,
}

impl Petals {
    pub(crate) fn has(&self, id: &str) -> bool {
        self.active.contains(id)
    }

    pub(crate) fn has_discretionary_sentences(&self) -> bool {
        self.active.iter().any(|id| id.starts_with("S_") && *id != "S_PARAGRAPH_END")
    }

    pub(crate) fn from_options(options: &Options) -> Result<Self, String> {
        let rules = all_rules();
        let expand = |values: &[String], name: &str| -> Result<HashSet<&'static str>, String> {
            let mut selected = HashSet::new();
            for value in values {
                let mut matched = false;
                for rule in rules.iter().filter(|rule| *value == rule.id || *value == rule.pass) {
                    if name == "exclude" && rule.required && *value == rule.id {
                        return Err(format!(
                            "Required petal {} cannot be excluded. Exclude its pass instead.",
                            rule.id
                        ));
                    }
                    selected.insert(rule.id);
                    matched = true;
                }
                if !matched {
                    return Err(format!("Unknown petal or pass in {name}: {value}"));
                }
            }
            Ok(selected)
        };
        let mut included = expand(&options.include, "include")?;
        let mut excluded = expand(&options.exclude, "exclude")?;
        for rule in rules.iter().filter(|rule| rule.required) {
            excluded.remove(rule.id);
        }

        // Walk refinements backwards when adding prerequisites, then forwards when applying exclusions.
        // This lets a parent prerequisite be resolved before its child becomes active.
        for rule in rules.iter().rev() {
            if !rule.requires.is_empty() && included.contains(rule.id) && !excluded.contains(rule.id) {
                included.insert(rule.requires);
            }
        }
        // Markdown, HTML, and LaTeX input mark their structure explicitly, so indentation heuristics give way to it.
        let markup = options.markdown || options.html || options.latex;
        let mut active = HashSet::new();
        for rule in rules {
            let preset = match rule.policy {
                "standard" => true,
                "aggressive" => options.aggressive,
                "extended" => options.extended,
                "extended or markup" => options.extended || markup,
                "not markup" => !markup,
                "markdown" => options.markdown,
                "html" => options.html,
                "latex" => options.latex,
                // LaTeX input: its inline formulae and TeX spacing are evidence even without the extended rules.
                "extended or latex" => options.extended || options.latex,
                "extended aggressive" => options.extended && options.aggressive,
                "blank or both paragraphs" => options.paragraphs != ParagraphMode::Indent,
                "indent or both paragraphs" => options.paragraphs != ParagraphMode::Blank,
                "indent paragraphs" => options.paragraphs == ParagraphMode::Indent,
                "repair.unmarked" => options.repair_unmarked,
                "audit or johnflux layout" => options.layout != Layout::Ignore,
                "johnflux layout" => options.layout == Layout::Johnflux,
                "group.quotes" => options.group_quotes,
                "mark" => options.mark,
                "prefix" => options.prefix.is_some(),
                "flowed" => options.flowed,
                policy => return Err(format!("Unknown catalogue policy: {policy}")),
            };
            if !excluded.contains(rule.id)
                && (preset || included.contains(rule.id))
                && (rule.requires.is_empty() || active.contains(rule.requires))
            {
                active.insert(rule.id);
            }
        }
        Ok(Self { active, profile: profile(options.language) })
    }

    /// The word lists of the run's language.
    pub(crate) fn profile(&self) -> &'static LanguageProfile {
        self.profile
    }
}
