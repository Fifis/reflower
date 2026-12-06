use crate::Language;
use crate::case::lowercase_spelling;
use regex::Regex;
use std::borrow::Cow;
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, LazyLock};

/// A spelling source that distinguishes a rejection from an unknown spelling.
pub trait Lexicon {
    fn lookup(&self, word: &str) -> Option<bool>;

    fn exact_hyphenated(&self, _word: &str) -> Option<bool> {
        None
    }

    fn alternate(&self, _word: &str) -> Option<bool> {
        None
    }

    fn alternate_language(&self) -> Option<&'static str> {
        None
    }

    fn available(&self) -> bool {
        true
    }

    fn checked(&self) -> bool {
        self.available()
    }
}

/// A fixed vocabulary for specialist texts and reproducible decisions.
pub struct WordList {
    known: HashSet<String>,
    ignore_case: bool,
    unknown: Option<bool>,
}

impl WordList {
    pub fn new(words: impl IntoIterator<Item = impl AsRef<str>>, ignore_case: bool, unknown: Option<bool>) -> Self {
        let known = words
            .into_iter()
            .map(|word| if ignore_case { lowercase_spelling(word.as_ref()) } else { word.as_ref().to_owned() })
            .collect();
        Self { known, ignore_case, unknown }
    }
}

impl Lexicon for WordList {
    fn lookup(&self, word: &str) -> Option<bool> {
        let found =
            if self.ignore_case { self.known.contains(lowercase(word).as_ref()) } else { self.known.contains(word) };
        if found { Some(true) } else { self.unknown }
    }
}

/// Select the bundled spellings, or combine several English vocabularies with additional terms.
pub struct Dictionary {
    languages: Vec<Language>,
    extras: HashSet<String>,
    other: Option<Language>,
    checked: Cell<bool>,
}

impl Dictionary {
    pub fn bundled(language: Language) -> Self {
        let other = match language {
            Language::Uk => Language::Usa,
            Language::Usa => Language::Uk,
        };
        Self { languages: vec![language], extras: HashSet::new(), other: Some(other), checked: Cell::new(false) }
    }

    pub fn combined(languages: &[Language], extra: impl IntoIterator<Item = impl AsRef<str>>) -> Self {
        Self {
            languages: languages.to_vec(),
            extras: extra.into_iter().map(|word| lowercase_spelling(word.as_ref())).collect(),
            other: None,
            checked: Cell::new(true),
        }
    }
}

impl Lexicon for Dictionary {
    fn lookup(&self, word: &str) -> Option<bool> {
        self.checked.set(true);
        Some(
            (!self.extras.is_empty() && self.extras.contains(lowercase(word).as_ref()))
                || self.languages.iter().any(|&language| dictionary_data(language).accepts(word)),
        )
    }

    fn exact_hyphenated(&self, word: &str) -> Option<bool> {
        Some(
            (!self.extras.is_empty() && self.extras.contains(lowercase(word).as_ref()))
                || self.languages.iter().any(|&language| dictionary_data(language).has_hyphenated_stem(word)),
        )
    }

    fn alternate(&self, word: &str) -> Option<bool> {
        self.other.map(|language| dictionary_data(language).accepts(word))
    }

    fn alternate_language(&self) -> Option<&'static str> {
        self.other.map(|language| match language {
            Language::Uk => "en_GB",
            Language::Usa => "en_US",
        })
    }

    fn checked(&self) -> bool {
        self.checked.get()
    }
}

/// Cache each distinct query for one reflow call, even when the caller provides its own recogniser.
pub(crate) struct CachedLexicon<'a> {
    inner: &'a dyn Lexicon,
    words: RefCell<HashMap<String, Option<bool>>>,
    other_words: RefCell<HashMap<String, Option<bool>>>,
}

impl<'a> CachedLexicon<'a> {
    pub(crate) fn new(inner: &'a dyn Lexicon) -> Self {
        Self { inner, words: RefCell::new(HashMap::new()), other_words: RefCell::new(HashMap::new()) }
    }
}

fn cached(
    words: &RefCell<HashMap<String, Option<bool>>>,
    word: &str,
    query: impl FnOnce() -> Option<bool>,
) -> Option<bool> {
    if let Some(&known) = words.borrow().get(word) {
        return known;
    }
    let known = query();
    words.borrow_mut().insert(word.to_owned(), known);
    known
}

impl Lexicon for CachedLexicon<'_> {
    fn lookup(&self, word: &str) -> Option<bool> {
        cached(&self.words, word, || self.inner.lookup(word))
    }

    fn exact_hyphenated(&self, word: &str) -> Option<bool> {
        self.inner.exact_hyphenated(word)
    }

    fn alternate(&self, word: &str) -> Option<bool> {
        cached(&self.other_words, word, || self.inner.alternate(word))
    }

    fn alternate_language(&self) -> Option<&'static str> {
        self.inner.alternate_language()
    }

    fn available(&self) -> bool {
        self.inner.available()
    }

    fn checked(&self) -> bool {
        self.inner.checked()
    }
}

static BRITISH: LazyLock<DictionaryData> =
    LazyLock::new(|| DictionaryData::read(include_str!("../data/en_GB.dic"), include_str!("../data/en_GB.aff")));
static AMERICAN: LazyLock<DictionaryData> =
    LazyLock::new(|| DictionaryData::read(include_str!("../data/en_US.dic"), include_str!("../data/en_US.aff")));

fn dictionary_data(language: Language) -> &'static DictionaryData {
    match language {
        Language::Uk => &BRITISH,
        Language::Usa => &AMERICAN,
    }
}

// Each row reverses one affix operation. The condition anchors at the same end as the affix.
struct Affix {
    flag: char,
    cross: bool,
    strip: String,
    condition: Arc<Regex>,
}

#[derive(Default)]
struct Affixes {
    by_edge: HashMap<String, Vec<Affix>>,
    longest: usize,
}

impl Affixes {
    fn matches<'a>(&'a self, word: &'a str, prefix: bool) -> impl Iterator<Item = (Cow<'a, str>, &'a Affix)> {
        let edges = (0..=self.longest.min(word.len())).filter_map(move |n| {
            if prefix {
                Some((word.get(..n)?, word.get(n..)?))
            } else {
                Some((word.get(word.len() - n..)?, word.get(..word.len() - n)?))
            }
        });
        edges.flat_map(move |(edge, rest)| {
            self.by_edge.get(edge).into_iter().flatten().map(move |affix| {
                let restored = if affix.strip.is_empty() {
                    Cow::Borrowed(rest)
                } else if prefix {
                    Cow::Owned(format!("{}{rest}", affix.strip))
                } else {
                    Cow::Owned(format!("{rest}{}", affix.strip))
                };
                (restored, affix)
            })
        })
    }
}

struct DictionaryData {
    stems: HashMap<String, Vec<String>>,
    exact: HashSet<String>,
    mixed_case: HashSet<String>,
    prefixes: Affixes,
    suffixes: Affixes,
    conversions: Vec<(String, String)>,
    separators: Vec<char>,
    only_in_compound: Option<char>,
}

impl DictionaryData {
    fn read(dictionary: &str, affixes: &str) -> Self {
        let mut data = Self {
            stems: HashMap::new(),
            exact: HashSet::new(),
            mixed_case: HashSet::new(),
            prefixes: Affixes::default(),
            suffixes: Affixes::default(),
            conversions: Vec::new(),
            separators: Vec::new(),
            only_in_compound: None,
        };

        // Index stems and their flag sets. A slash escaped with a backslash is part of the word.
        // Leave the physical dictionary intact so its bundled attribution and source remain clear.
        for line in dictionary.lines().skip(1) {
            let line = line.split_once('\t').map_or(line, |(stem, _)| stem);
            let flags = line.match_indices('/').find(|(i, _)| !line[..*i].ends_with('\\')).map(|(i, _)| i);
            let (stem, flags) = flags.map_or((line, ""), |i| (&line[..i], &line[i + 1..]));
            let stem = stem.replace("\\/", "/");
            if stem.contains('-') {
                data.exact.insert(lowercase_spelling(&stem));
            }
            // Mixed-case names such as BioNTech can also be printed in capitals.
            if stem.chars().skip(1).any(char::is_uppercase) && stem.chars().any(char::is_lowercase) {
                data.mixed_case.insert(stem.to_uppercase());
            }
            data.stems.entry(stem).or_default().push(flags.to_owned());
        }

        // The bundled Hunspell files use single-character flags and one-step affixes, with
        // cross-products where a prefix and suffix can co-exist. Other directives supply spelling
        // suggestions or output typography, neither of which affects a wrap repair.
        let mut crossing = HashMap::new();
        let mut conditions = HashMap::new();
        for line in affixes.lines() {
            let fields: Vec<_> = line.split_ascii_whitespace().collect();
            match *fields.as_slice() {
                ["ICONV", from, to, ..] => data.conversions.push((from.to_owned(), to.to_owned())),
                ["BREAK", sep] if !sep.bytes().all(|ch| ch.is_ascii_digit()) => {
                    data.separators.extend(sep.chars());
                }
                ["ONLYINCOMPOUND", flag] => data.only_in_compound = flag.chars().next(),
                [kind @ ("PFX" | "SFX"), flag, cross @ ("Y" | "N"), _] => {
                    crossing.insert((kind, flag), cross == "Y");
                }
                [kind @ ("PFX" | "SFX"), flag, strip, add, condition, ..] => {
                    let prefix = kind == "PFX";
                    let set = if prefix { &mut data.prefixes } else { &mut data.suffixes };
                    let anchor = if prefix { format!("^(?:{condition})") } else { format!("(?:{condition})$") };
                    let add = if add == "0" { "" } else { add };
                    set.longest = set.longest.max(add.len());
                    set.by_edge.entry(add.to_owned()).or_default().push(Affix {
                        flag: flag.chars().next().expect("dictionary flag"),
                        cross: crossing.get(&(kind, flag)).copied().unwrap_or(false),
                        strip: if strip == "0" { String::new() } else { strip.to_owned() },
                        condition: Arc::clone(conditions.entry(anchor).or_insert_with_key(|expression| {
                            Arc::new(Regex::new(expression).expect("bundled dictionary affix condition"))
                        })),
                    });
                }
                _ => {}
            }
        }
        // American English has no explicit BREAK directives and uses Hunspell's hyphen defaults.
        if data.separators.is_empty() {
            data.separators.push('-');
        }
        data
    }

    fn converted<'a>(&self, word: &'a str) -> Cow<'a, str> {
        let mut converted = Cow::Borrowed(word);
        for (from, to) in &self.conversions {
            if converted.contains(from) {
                converted = Cow::Owned(converted.replace(from, to));
            }
        }
        converted
    }

    fn has_stem(&self, stem: &str, flags: &[&Affix], hyphenated: bool) -> bool {
        (!hyphenated || stem.contains('-'))
            && self.stems.get(stem).is_some_and(|entries| {
                entries.iter().any(|entry| {
                    !self.only_in_compound.is_some_and(|flag| entry.contains(flag))
                        && flags.iter().all(|affix| entry.contains(affix.flag) && affix.condition.is_match(stem))
                })
            })
    }

    fn stem_or_affix(&self, word: &str, hyphenated: bool) -> bool {
        // A single affix applies first. If its flag permits crossing, try removing an affix at
        // the other end too, and check both conditions against the underlying stem.
        self.has_stem(word, &[], hyphenated)
            || self.suffixes.matches(word, false).any(|(stem, suffix)| self.has_stem(&stem, &[suffix], hyphenated))
            || self.prefixes.matches(word, true).any(|(stem, prefix)| {
                self.has_stem(&stem, &[prefix], hyphenated)
                    || prefix.cross
                        && self
                            .suffixes
                            .matches(&stem, false)
                            .any(|(base, suffix)| suffix.cross && self.has_stem(&base, &[prefix, suffix], hyphenated))
            })
    }

    fn has_hyphenated_stem(&self, word: &str) -> bool {
        let input = self.converted(word);
        let lower = lowercase(&input);
        self.exact.contains(lower.as_ref())
            || self.stem_or_affix(&input, true)
            || input != lower && self.stem_or_affix(&lower, true)
    }

    fn accepts_whole(&self, word: &str) -> bool {
        if word.is_empty() {
            return false;
        }
        let lower = lowercase(word);
        if self.stem_or_affix(word, false) || word != lower && self.stem_or_affix(&lower, false) {
            return true;
        }

        // Hunspell also allows all capitals for an entry that begins with a capital.
        if word != lower
            && !word.chars().any(char::is_lowercase)
            && (self.mixed_case.contains(word) || self.stem_or_affix(&initial_capital(&lower), false))
        {
            return true;
        }
        ordinal_or_number(&lower)
    }

    fn accepts(&self, word: &str) -> bool {
        let word = self.converted(word);
        if self.accepts_whole(&word) {
            return true;
        }

        // After testing an all-capitals word intact, Hunspell looks for breaks in its initial-capital form.
        // An unlisted compound of two abbreviations therefore need not be recognised just because each is listed.
        let word = if !word.chars().any(char::is_lowercase) && word.chars().any(char::is_uppercase) {
            Cow::Owned(initial_capital(&lowercase(&word)))
        } else {
            word
        };

        // Hunspell can accept a productive compound on its parts. Mark character positions reached
        // by recognised segments, keeping an intact compound eligible as a segment in its own right.
        // American English also strips hyphens at segment edges, so a run of dashes can form a break.
        // Both dialects reject excessive break counts, and a run of dashes alone contains no word.
        let default_breaks = self.separators == ['-'];
        let breaks: Vec<_> = word.char_indices().filter(|(_, ch)| self.separators.contains(ch)).take(10).collect();
        if breaks.is_empty() || breaks.len() == 10 || (default_breaks && breaks.len() == word.len()) {
            return false;
        }
        let mut reachable = vec![false; breaks.len() + 1];
        reachable[0] = true;
        for (i, start) in std::iter::once(0).chain(breaks.iter().map(|&(at, ch)| at + ch.len_utf8())).enumerate() {
            if !reachable[i] {
                continue;
            }
            for (j, end) in breaks.iter().map(|&(at, _)| at).chain(std::iter::once(word.len())).enumerate().skip(i) {
                if (default_breaks && start == end) || self.accepts_whole(&word[start..end]) {
                    if j == breaks.len() {
                        return true;
                    }
                    reachable[j + 1] = true;
                }
            }
        }
        false
    }
}

fn initial_capital(lower: &str) -> String {
    let mut chars = lower.chars();
    chars.next().into_iter().flat_map(char::to_uppercase).chain(chars).collect()
}

// Let matches on ordinary lowercase text borrow the original spelling, including inside compounds.
fn lowercase(word: &str) -> Cow<'_, str> {
    if word.bytes().all(|ch| ch.is_ascii() && !ch.is_ascii_uppercase()) {
        Cow::Borrowed(word)
    } else {
        Cow::Owned(lowercase_spelling(word))
    }
}

// Both bundled COMPOUNDRULE tables describe English ordinals, with a special ending in the teens.
fn ordinal_or_number(word: &str) -> bool {
    let digits: Vec<_> = word.bytes().take_while(u8::is_ascii_digit).collect();
    if digits.is_empty() {
        return false;
    }
    let ending = &word[digits.len()..];
    // Permit a decimal or thousands separator between digit groups, and a final full stop.
    let mut groups = word.trim_end_matches('.').split([',', '.']);
    if groups.all(|group| !group.is_empty() && group.bytes().all(|ch| ch.is_ascii_digit())) {
        return true;
    }
    let last = digits[digits.len() - 1];
    let teen = digits.iter().rev().nth(1) == Some(&b'1');
    ending.is_empty()
        || ending
            == match (teen, last) {
                (false, b'1') => "st",
                (false, b'2') => "nd",
                (false, b'3') => "rd",
                _ => "th",
            }
}

#[cfg(test)]
mod tests {
    use super::{CachedLexicon, Dictionary, DictionaryData, Language, Lexicon, WordList};
    use std::cell::Cell;

    #[test]
    fn word_list_distinguishes_rejection_from_an_unknown_word() {
        let folded = WordList::new(["Aster"], true, None);
        let exact = WordList::new(["Aster"], false, Some(false));
        assert_eq!(folded.lookup("ASTER"), Some(true));
        assert_eq!(folded.lookup("Daisy"), None);
        assert_eq!(exact.lookup("aster"), Some(false));
    }

    #[test]
    fn dictionary_keys_use_the_same_simple_case_mapping_as_word_lists() {
        let list = WordList::new(["ΟΣ", "İ"], true, Some(false));
        assert_eq!(list.lookup("οσ"), Some(true));
        assert_eq!(list.lookup("ος"), Some(false));
        assert_eq!(list.lookup("i"), Some(true));
        assert_eq!(list.lookup("i\u{307}"), Some(false));

        // Extras and exact entries use the same lookup key in both directions.
        let combined = Dictionary::combined(&[Language::Uk], ["ΟΣ-İ"]);
        assert_eq!(combined.lookup("οσ-i"), Some(true));
        assert_eq!(combined.exact_hyphenated("οσ-i"), Some(true));
        let data = DictionaryData::read("1\nΟΣ-İ", "");
        assert!(data.has_hyphenated_stem("οσ-i"));
        assert!(!data.has_hyphenated_stem("ος-i"));
    }

    #[test]
    fn caches_each_spelling_even_when_its_verdict_is_unknown() {
        struct Count(Cell<usize>);
        impl Lexicon for Count {
            fn lookup(&self, _: &str) -> Option<bool> {
                self.0.set(self.0.get() + 1);
                None
            }
        }
        let dictionary = Count(Cell::new(0));
        let cache = CachedLexicon::new(&dictionary);
        for word in ["Aster", "aster", "Aster", "aster"] {
            assert_eq!(cache.lookup(word), None);
        }
        assert_eq!(dictionary.0.get(), 2);
    }

    #[test]
    fn recognises_dialects_affixes_and_listed_compounds() {
        let british = Dictionary::bundled(Language::Uk);
        assert!(!british.checked());
        assert_eq!(british.lookup("internationalisation"), Some(true));
        assert_eq!(british.lookup("colorful"), Some(false));
        assert_eq!(british.alternate("colorful"), Some(true));
        assert_eq!(british.lookup("inter-national"), Some(true));
        assert_eq!(british.exact_hyphenated("inter-national"), Some(false));
        assert_eq!(british.exact_hyphenated("co-operates"), Some(true));
        assert_eq!(british.lookup("21st"), Some(true));
        assert_eq!(british.lookup("2,345"), Some(true));
        assert_eq!(british.lookup("BIONTECH"), Some(true));
        assert!(british.checked());

        let combined = Dictionary::combined(&[Language::Uk, Language::Usa], ["Thistle-powered"]);
        assert_eq!(combined.lookup("COLORFUL"), Some(true));
        assert_eq!(combined.exact_hyphenated("thistle-powered"), Some(true));
        assert_eq!(combined.alternate("thistle-powered"), None);
    }

    #[test]
    fn compounds_use_hunspell_capitals_and_dialect_breaks() {
        let british = Dictionary::bundled(Language::Uk);
        let american = Dictionary::bundled(Language::Usa);
        for dictionary in [&british, &american] {
            assert_eq!(dictionary.lookup("NBS"), Some(true));
            assert_eq!(dictionary.lookup("NATO"), Some(true));
            assert_eq!(dictionary.lookup("NBS-NATO"), Some(false));
            assert_eq!(dictionary.lookup("HELLO-WORLD"), Some(true));
            assert_eq!(dictionary.lookup("---"), Some(false));
            assert_eq!(dictionary.lookup("super----------cool"), Some(false));
        }
        assert_eq!(british.lookup("super--cool"), Some(false));
        assert_eq!(american.lookup("super--cool"), Some(true));
        assert_eq!(american.lookup("--cool--"), Some(true));
        assert_eq!(american.lookup("--qzxvbn--"), Some(false));
    }
}
