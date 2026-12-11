//! Language profiles: the word lists that the reflow rules consult, kept as data in `data/languages/<code>.tsv`.
//!
//! The rules themselves are written over Unicode classes; what changes from one language to another is the
//! vocabulary behind them: which capitalised words usually open a sentence, which abbreviations precede a name or a
//! number, which conjunction follows a suspended hyphen, and which word parts keep their hyphen. `profile` returns the
//! profile of a `Language`, parsed once. `Petals` carries the profile of the run, so that every pass reaches it beside
//! the rule policy; `Abbreviations::for_language` builds the editable abbreviation classes from it.
//!
//! The lists serve reflow decisions only: paragraphs, word joins, and sentence boundaries. Nothing here corrects
//! punctuation or typography (spaces before `;:!?`, quotation marks, dashes), which belongs to Schik. The `Generic`
//! language has an empty profile: only language-neutral evidence (punctuation, numbers, layout) applies, so doubtful
//! cases are left to that evidence or marked ambiguous rather than decided from another language's words.
//!
//! File format: one row per form, `class<TAB>form`; `#` starts a comment line. Classes:
//!
//! | class            | used by                                   | case                |
//! |------------------|-------------------------------------------|---------------------|
//! | `starter`        | sentence evidence (`sentences.rs`)        | as written          |
//! | `strong_starter` | `S_MISSING_TERMINAL` (`roadmap.rs`)       | as written          |
//! | `connector`      | `S_MISSING_TERMINAL` (`roadmap.rs`)       | lower case          |
//! | `suspension`     | `H_SUSPENDED` (`hyphens.rs`)              | lower case          |
//! | `suffix`         | `H_SUFFIX` (`hyphens.rs`)                 | lower case          |
//! | `hyphen_prefix`  | `H_COMPOUND` (`hyphens.rs`)               | lower case          |
//! | `hyphen_suffix`  | `H_COMPOUND` (`hyphens.rs`)               | lower case          |
//! | `title`, `reference`, `connective`, `flexible`, `month` | `Abbreviations` | lower case, no final stop |
//! | `clause_word`, `clause_ending` | `P_HEADING`, `S_MISSING_TERMINAL` (`roadmap.rs`) | lower case |
//! | `reporting_verb`, `reporting_subject` | `S_DIALOGUE_TAG` (`sentences.rs`) | as written |
//!
//! `Abbreviations` is defined in `sentences/sentence_abbreviations.rs`.

use crate::Language;
use regex::Regex;
use std::sync::LazyLock;

/// The word lists of one language. Every list may be empty; see the module documentation for the classes.
#[derive(Debug, Default)]
pub(crate) struct LanguageProfile {
    pub(crate) starters: Vec<String>,
    pub(crate) strong_starters: Vec<String>,
    pub(crate) connectors: Vec<String>,
    pub(crate) suspensions: Vec<String>,
    pub(crate) suffixes: Vec<String>,
    /// Left word parts that keep their hyphen before any word, such as Russian «кое-» in «кое-где».
    pub(crate) hyphen_prefixes: Vec<String>,
    /// Right word parts that keep their hyphen after any word, such as Russian «-нибудь» in «кто-нибудь».
    pub(crate) hyphen_suffixes: Vec<String>,
    pub(crate) titles: Vec<String>,
    pub(crate) references: Vec<String>,
    pub(crate) connectives: Vec<String>,
    pub(crate) flexible: Vec<String>,
    pub(crate) months: Vec<String>,
    /// Finite verbs that mark a line as clause-like, such as English «was» or Russian «был».
    pub(crate) clause_words: Vec<String>,
    /// Verb endings that mark a word of more than four letters as a finite verb, such as English «-ed».
    pub(crate) clause_endings: Vec<String>,
    /// Verbs that report speech after a closing quotation mark, such as «said» or «спросила».
    pub(crate) reporting_verbs: Vec<String>,
    /// Pronouns that may stand before a reporting verb, such as «she» or «он».
    pub(crate) reporting_subjects: Vec<String>,
}

impl LanguageProfile {
    /// Read a profile file. An unknown class or a row without a tab is an error, so that a misspelt class name cannot
    /// silently disable a list.
    pub(crate) fn parse(text: &str) -> Result<Self, String> {
        let mut profile = Self::default();
        for (index, line) in text.lines().enumerate() {
            if line.trim().is_empty() || line.starts_with('#') {
                continue;
            }
            let Some((class, form)) = line.split_once('\t') else {
                return Err(format!("line {}: expected class<TAB>form", index + 1));
            };
            let list = match class {
                "starter" => &mut profile.starters,
                "strong_starter" => &mut profile.strong_starters,
                "connector" => &mut profile.connectors,
                "suspension" => &mut profile.suspensions,
                "suffix" => &mut profile.suffixes,
                "hyphen_prefix" => &mut profile.hyphen_prefixes,
                "hyphen_suffix" => &mut profile.hyphen_suffixes,
                "title" => &mut profile.titles,
                "reference" => &mut profile.references,
                "connective" => &mut profile.connectives,
                "flexible" => &mut profile.flexible,
                "month" => &mut profile.months,
                "clause_word" => &mut profile.clause_words,
                "clause_ending" => &mut profile.clause_endings,
                "reporting_verb" => &mut profile.reporting_verbs,
                "reporting_subject" => &mut profile.reporting_subjects,
                _ => return Err(format!("line {}: unknown class {class}", index + 1)),
            };
            list.push(form.to_owned());
        }
        Ok(profile)
    }

    pub(crate) fn is_starter(&self, word: &str) -> bool {
        self.starters.iter().any(|starter| starter == word)
    }

    pub(crate) fn is_strong_starter(&self, word: &str) -> bool {
        self.strong_starters.iter().any(|starter| starter == word)
    }

    /// `word` must already be in lower case, as for the remaining predicates.
    pub(crate) fn is_connector(&self, word: &str) -> bool {
        self.connectors.iter().any(|connector| connector == word)
    }

    pub(crate) fn is_suspension(&self, word: &str) -> bool {
        self.suspensions.iter().any(|conjunction| conjunction == word)
    }

    pub(crate) fn is_suffix(&self, ending: &str) -> bool {
        self.suffixes.iter().any(|suffix| suffix == ending)
    }

    pub(crate) fn is_month(&self, word: &str) -> bool {
        self.months.iter().any(|month| month == word)
    }

    /// Whether a lower-case word is probably a finite verb: a listed clause word, or a word of more than four letters
    /// with a listed verb ending.
    pub(crate) fn is_clause_word(&self, word: &str) -> bool {
        self.clause_words.iter().any(|verb| verb == word)
            || word.chars().count() > 4 && self.clause_endings.iter().any(|ending| word.ends_with(ending.as_str()))
    }

    /// Whether the text after a closing quotation mark opens with a dialogue tag: a reporting verb, alone or after a
    /// listed pronoun or a capitalised name («she asked», «спросила она», «demanda-t-elle»).
    pub(crate) fn is_dialogue_tag(&self, after: &str) -> bool {
        if self.starts_with_reporting_verb(after) {
            return true;
        }
        let Some((subject, rest)) = after.split_once(' ') else { return false };
        // A capitalised name: an upper-case letter followed by letters or combining marks.
        static NAME: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\p{Lu}[\p{L}\p{M}]+$").unwrap());
        (NAME.is_match(subject) || self.reporting_subjects.iter().any(|pronoun| pronoun == subject))
            && self.starts_with_reporting_verb(rest.trim_start_matches(' '))
    }

    /// Whether the text opens with a listed reporting verb that ends there as a word.
    fn starts_with_reporting_verb(&self, text: &str) -> bool {
        self.reporting_verbs.iter().any(|verb| {
            text.strip_prefix(verb.as_str())
                .is_some_and(|rest| !rest.starts_with(|ch: char| ch.is_alphanumeric() || ch == '_'))
        })
    }

    /// Whether a hyphen between these two word parts belongs to the word: a listed left part (`кое-`) or right part
    /// (`-нибудь`). Both arguments are in lower case.
    pub(crate) fn keeps_hyphen(&self, left: &str, right: &str) -> bool {
        self.hyphen_prefixes.iter().any(|prefix| prefix == left)
            || self.hyphen_suffixes.iter().any(|suffix| suffix == right)
    }
}

/// The profile of a language, read once from its built-in file. Both English variants share one profile.
pub(crate) fn profile(language: Language) -> &'static LanguageProfile {
    fn read(code: &str, text: &str) -> LanguageProfile {
        LanguageProfile::parse(text).unwrap_or_else(|error| panic!("data/languages/{code}.tsv: {error}"))
    }
    static ENGLISH: LazyLock<LanguageProfile> = LazyLock::new(|| read("en", include_str!("../data/languages/en.tsv")));
    static FRENCH: LazyLock<LanguageProfile> = LazyLock::new(|| read("fr", include_str!("../data/languages/fr.tsv")));
    static RUSSIAN: LazyLock<LanguageProfile> = LazyLock::new(|| read("ru", include_str!("../data/languages/ru.tsv")));
    static UKRAINIAN: LazyLock<LanguageProfile> =
        LazyLock::new(|| read("uk", include_str!("../data/languages/uk.tsv")));
    static GENERIC: LazyLock<LanguageProfile> = LazyLock::new(LanguageProfile::default);
    match language {
        Language::Uk | Language::Usa => &ENGLISH,
        Language::French => &FRENCH,
        Language::Russian => &RUSSIAN,
        Language::Ukrainian => &UKRAINIAN,
        Language::Generic => &GENERIC,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every built-in profile parses; the English one carries the lists that were previously written in the code.
    #[test]
    fn built_in_profiles_parse() {
        for language in [Language::Uk, Language::French, Language::Russian, Language::Ukrainian, Language::Generic] {
            profile(language);
        }
        let english = profile(Language::Usa);
        assert!(english.is_starter("However") && english.is_month("sept") && english.is_suspension("and"));
        assert!(english.titles.contains(&"dr".to_owned()) && english.connectives.contains(&"et al".to_owned()));
        assert!(english.hyphen_prefixes.is_empty() && english.hyphen_suffixes.is_empty());
        let generic = profile(Language::Generic);
        assert!(generic.starters.is_empty() && generic.titles.is_empty() && !generic.is_suspension("and"));
    }

    /// Clause words and dialogue tags: English keeps the forms that were written in the code, the other languages
    /// recognise their own, and the generic profile recognises none.
    #[test]
    fn clause_words_and_dialogue_tags_follow_the_language() {
        let english = profile(Language::Uk);
        assert!(english.is_clause_word("began") && english.is_clause_word("watered") && !english.is_clause_word("red"));
        assert!(english.is_dialogue_tag("she asked. The dahlia") && english.is_dialogue_tag("Rose said"));
        assert!(!english.is_dialogue_tag("she asks") && !english.is_dialogue_tag("saidly"));
        let russian = profile(Language::Russian);
        assert!(russian.is_clause_word("полили") && russian.is_clause_word("был") && !russian.is_clause_word("мила"));
        assert!(russian.is_dialogue_tag("спросила она.") && russian.is_dialogue_tag("Роза сказала"));
        assert!(!russian.is_dialogue_tag("сказалась"), "a reporting verb must end as a word");
        assert!(profile(Language::Ukrainian).is_dialogue_tag("спитала вона."));
        let french = profile(Language::French);
        assert!(french.is_dialogue_tag("demanda-t-elle.") && french.is_clause_word("comptait"));
        let generic = profile(Language::Generic);
        assert!(!generic.is_clause_word("was") && !generic.is_dialogue_tag("she said"));
    }

    #[test]
    fn malformed_rows_are_refused() {
        assert!(LanguageProfile::parse("starter\tThe\n# comment\n\n").is_ok());
        assert!(LanguageProfile::parse("starter The").is_err());
        assert!(LanguageProfile::parse("starters\tThe").is_err());
    }
}
