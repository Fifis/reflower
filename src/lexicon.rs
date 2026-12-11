//! Spelling evidence for hyphen, join, and OCR decisions.
//!
//! The `Lexicon` trait distinguishes an accepted, a rejected, and an unknown spelling. `Dictionary` is a Hunspell
//! recogniser over the bundled en_GB and en_US pairs in `data/` or supplied pairs; `WordList` is a fixed vocabulary.
//! `Dictionary::analyse` explains a verdict as a `SpellingAnalysis`. `CachedLexicon` memoises queries for one reflow
//! call. Consumers: `hyphens`, `joins`, and `roadmap` (glyph confusions); `wire` exposes the selection to the browser.

use crate::Language;
use crate::case::lowercase_spelling;
use regex::Regex;
use std::borrow::Cow;
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet, hash_map::Entry};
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

/// No spelling evidence at all, for texts in a language without a bundled dictionary (the International page).
/// Being unavailable, it is never consulted: visible hyphens are decided by layout and pattern evidence alone and
/// marked as such (`H_UNKNOWN`, one warning per run), and unmarked splits are left as they stand. Paragraphs,
/// sentences, and every other rule work as with a dictionary.
pub struct NoDictionary;

impl Lexicon for NoDictionary {
    fn lookup(&self, _word: &str) -> Option<bool> {
        None
    }

    fn available(&self) -> bool {
        false
    }
}

/// A witness for an accepted spelling under the supported Hunspell rules.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SpellingEvidence {
    Extra,
    Entry { stem: String },
    Affixed { stem: String, prefix: Option<char>, suffix: Option<char> },
    Compound { parts: Vec<String> },
    Number,
}

/// The verdict and its first witness, including the dialect if a bundled dictionary supplied it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SpellingAnalysis {
    pub accepted: bool,
    pub language: Option<Language>,
    pub evidence: Option<SpellingEvidence>,
}

/// Select the bundled spellings, or combine several English vocabularies with additional terms.
pub struct Dictionary {
    languages: Vec<Language>,
    local: Vec<DictionaryData>,
    extras: HashSet<String>,
    other: Option<Language>,
    checked: Cell<bool>,
    cache: Option<RefCell<HashMap<String, Option<bool>>>>,
}

impl Dictionary {
    /// The bundled dictionary of an English variant, which also consults the other variant to explain dialect
    /// differences. A language without a bundled pair recognises only what `add_hunspell` later adds to it.
    pub fn bundled(language: Language) -> Self {
        let other = match language {
            Language::Uk => Some(Language::Usa),
            Language::Usa => Some(Language::Uk),
            Language::French | Language::Russian | Language::Ukrainian | Language::Generic => None,
        };
        let languages = if language.bundled_pair().is_some() { vec![language] } else { Vec::new() };
        Self {
            languages,
            local: Vec::new(),
            extras: HashSet::new(),
            other,
            checked: Cell::new(false),
            cache: None,
        }
    }

    /// Combine bundled English vocabularies (languages without a bundled pair are skipped) with additional terms.
    pub fn combined(languages: &[Language], extra: impl IntoIterator<Item = impl AsRef<str>>) -> Self {
        Self {
            languages: languages.iter().copied().filter(|language| language.bundled_pair().is_some()).collect(),
            local: Vec::new(),
            extras: extra.into_iter().map(|word| lowercase_spelling(word.as_ref())).collect(),
            other: None,
            checked: Cell::new(true),
            cache: Some(RefCell::default()),
        }
    }

    /// Add a supplied UTF-8 Hunspell pair using the affix and compound rules supported by this recogniser.
    pub fn add_hunspell(&mut self, dictionary: &str, affixes: &str) -> Result<(), String> {
        let data = DictionaryData::read(dictionary, affixes)?;
        // The added vocabulary invalidates cached verdicts and the automatic dialect comparison.
        self.local.push(data);
        self.other = None;
        self.cache.get_or_insert_with(RefCell::default).get_mut().clear();
        Ok(())
    }

    /// Add a locally installed UTF-8 Hunspell pair. The arguments are the `.dic` and `.aff` paths, respectively.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn add_hunspell_files(
        &mut self,
        dictionary: &std::path::Path,
        affixes: &std::path::Path,
    ) -> Result<(), String> {
        let read =
            |file: &std::path::Path| std::fs::read_to_string(file).map_err(|e| format!("{}: {e}", file.display()));
        self.add_hunspell(&read(dictionary)?, &read(affixes)?)
    }

    fn sources(&self) -> impl Iterator<Item = (Option<Language>, &DictionaryData)> {
        self.languages
            .iter()
            .filter_map(|&code| Some((Some(code), dictionary_data(code)?)))
            .chain(self.local.iter().map(|d| (None, d)))
    }

    /// Explain the same spelling verdict as `lookup`, showing a dictionary stem or productive split.
    pub fn analyse(&self, word: &str) -> SpellingAnalysis {
        self.checked.set(true);
        if self.has_extra(word) {
            return SpellingAnalysis { accepted: true, language: None, evidence: Some(SpellingEvidence::Extra) };
        }

        // As in lookup, check dialects in their supplied order and use the first one that accepts the word.
        for (language, dictionary) in self.sources() {
            if let Some(evidence) = dictionary.analyse(word) {
                return SpellingAnalysis { accepted: true, language, evidence: Some(evidence) };
            }
        }
        SpellingAnalysis { accepted: false, language: None, evidence: None }
    }

    fn has_extra(&self, word: &str) -> bool {
        !self.extras.is_empty() && self.extras.contains(lowercase(word).as_ref())
    }
}

impl Lexicon for Dictionary {
    fn lookup(&self, word: &str) -> Option<bool> {
        self.checked.set(true);
        let query = || Some(self.has_extra(word) || self.sources().any(|(_, dictionary)| dictionary.accepts(word)));
        if let Some(cache) = &self.cache { cached(cache, word, query) } else { query() }
    }

    fn exact_hyphenated(&self, word: &str) -> Option<bool> {
        Some(self.has_extra(word) || self.sources().any(|(_, dictionary)| dictionary.has_hyphenated_stem(word)))
    }

    fn alternate(&self, word: &str) -> Option<bool> {
        self.other.and_then(dictionary_data).map(|dictionary| dictionary.accepts(word))
    }

    fn alternate_language(&self) -> Option<&'static str> {
        self.other.and_then(Language::bundled_pair)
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

static BRITISH: LazyLock<DictionaryData> = LazyLock::new(|| {
    DictionaryData::read(include_str!("../data/en_GB.dic"), include_str!("../data/en_GB.aff")).expect("bundled GB pair")
});
static AMERICAN: LazyLock<DictionaryData> = LazyLock::new(|| {
    DictionaryData::read(include_str!("../data/en_US.dic"), include_str!("../data/en_US.aff")).expect("bundled US pair")
});

fn dictionary_data(language: Language) -> Option<&'static DictionaryData> {
    match language {
        Language::Uk => Some(&BRITISH),
        Language::Usa => Some(&AMERICAN),
        Language::French | Language::Russian | Language::Ukrainian | Language::Generic => None,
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
    mixed_case: HashMap<String, String>,
    prefixes: Affixes,
    suffixes: Affixes,
    conversions: Vec<(String, String)>,
    /// Characters removed from a word before lookup (`IGNORE`), such as the Ukrainian combining stress mark.
    ignored: Vec<char>,
    separators: Vec<char>,
    only_in_compound: Option<char>,
    /// A stem carrying this flag (`NEEDAFFIX`) is a word only with an affix, never on its own.
    need_affix: Option<char>,
}

/// The regular expression for a Hunspell affix condition. Hunspell's own syntax (literal characters, `.`, and bracket
/// classes) is a subset of the `regex` crate's, and the Ukrainian pair goes further, writing conditions as regular
/// expressions such as `(^|[^о])стертися`, which are read as written. The one construct `regex` lacks is look-around:
/// that pair's `(?<!і)[з]ватися` is rewritten to the equivalent `(?:^|[^і])[з]ватися`, the form its neighbouring rows
/// use. A negative look-behind of single characters is the only look-around rewritten; anything else is left for
/// `Regex::new` to refuse with a clear message.
fn condition_pattern(condition: &str) -> String {
    let mut pattern = String::new();
    let mut rest = condition;
    while let Some(start) = rest.find("(?<!") {
        let inner = &rest[start + 4..];
        let Some(end) = inner.find(')') else { break };
        let excluded = &inner[..end];
        if excluded.is_empty() || excluded.contains(['[', ']', '(', '|', '\\', '^', '.']) {
            break;
        }
        pattern.push_str(&rest[..start]);
        pattern.push_str(&format!("(?:^|[^{excluded}])"));
        rest = &inner[end + 1..];
    }
    pattern.push_str(rest);
    pattern
}

/// Reads Hunspell flags as one character each. Single-character flags (the default and `FLAG UTF-8`) are kept as
/// they are. Under `FLAG long`, as in the French pair, every flag is two characters; each distinct one is interned
/// once as a character from the Unicode Private Use Area, so that stem flag sets, affix rows, and the flags reported
/// by `SpellingEvidence::Affixed` keep one character per flag. `FLAG num` and `AF` aliases are not supported.
struct FlagReader {
    long: bool,
    interned: HashMap<String, char>,
}

impl FlagReader {
    const FIRST_PRIVATE: u32 = 0xE000;
    const LAST_PRIVATE: u32 = 0xF8FF;

    /// Find the flag encoding before the dictionary is read: the `FLAG` directive is in the affix file.
    fn new(affixes: &str) -> Result<Self, String> {
        let mut long = false;
        for line in affixes.lines() {
            let fields: Vec<_> = line.split_ascii_whitespace().collect();
            if let ["FLAG", encoding] = fields.as_slice() {
                if encoding.eq_ignore_ascii_case("long") {
                    long = true;
                } else if !encoding.eq_ignore_ascii_case("UTF-8") {
                    return Err(format!(
                        "Unsupported Hunspell flag encoding {encoding}; use single-character or long flags."
                    ));
                }
            }
        }
        Ok(Self { long, interned: HashMap::new() })
    }

    /// A whole flag set, such as a dictionary entry's `S.()` under `FLAG long`, as one character per flag.
    fn set(&mut self, flags: &str) -> Result<String, String> {
        if !self.long {
            return Ok(flags.to_owned());
        }
        let characters: Vec<char> = flags.chars().collect();
        let mut set = String::new();
        for pair in characters.chunks(2) {
            let flag: String = pair.iter().collect();
            set.push(self.intern(&flag)?);
        }
        Ok(set)
    }

    /// One flag, as named in an affix header or a directive such as `NEEDAFFIX`.
    fn single(&mut self, flag: &str) -> Result<char, String> {
        if self.long {
            self.intern(flag)
        } else {
            flag.chars().next().ok_or_else(|| "Empty Hunspell flag.".to_owned())
        }
    }

    fn intern(&mut self, flag: &str) -> Result<char, String> {
        if let Some(&character) = self.interned.get(flag) {
            return Ok(character);
        }
        let code = Self::FIRST_PRIVATE + self.interned.len() as u32;
        if code > Self::LAST_PRIVATE {
            return Err("The Hunspell pair declares more long flags than this reader can hold.".into());
        }
        let character = char::from_u32(code).expect("Private Use Area character");
        self.interned.insert(flag.to_owned(), character);
        Ok(character)
    }
}

// Lookup carries dictionary-owned stems and flags without allocating an owned explanation for every query.
enum SpellingMatch<'a> {
    Stem { stem: &'a str, prefix: Option<char>, suffix: Option<char> },
    Compound,
    Number,
}

impl DictionaryData {
    fn read(dictionary: &str, affixes: &str) -> Result<Self, String> {
        let mut lines = dictionary.trim_start_matches('\u{feff}').lines();
        if lines.next().and_then(|line| line.trim().parse::<usize>().ok()).is_none() {
            return Err("The Hunspell dictionary must start with an entry count.".into());
        }
        let mut data = Self {
            stems: HashMap::new(),
            exact: HashSet::new(),
            mixed_case: HashMap::new(),
            prefixes: Affixes::default(),
            suffixes: Affixes::default(),
            conversions: Vec::new(),
            ignored: Vec::new(),
            separators: Vec::new(),
            only_in_compound: None,
            need_affix: None,
        };
        let mut flag_reader = FlagReader::new(affixes)?;

        // Index stems and their flag sets. A slash escaped with a backslash is part of the word.
        // Leave the physical dictionary intact so its bundled attribution and source remain clear.
        for line in lines.filter(|line| !line.is_empty()) {
            let line = line.split_once('\t').map_or(line, |(stem, _)| stem);
            let flags = line.match_indices('/').find(|(i, _)| !line[..*i].ends_with('\\')).map(|(i, _)| i);
            let (stem, flags) = flags.map_or((line, ""), |i| (&line[..i], &line[i + 1..]));
            let stem = stem.replace("\\/", "/");
            if stem.contains('-') {
                data.exact.insert(lowercase_spelling(&stem));
            }
            // Mixed-case names such as BioNTech can also be printed in capitals.
            if stem.chars().skip(1).any(char::is_uppercase) && stem.chars().any(char::is_lowercase) {
                data.mixed_case.entry(stem.to_uppercase()).or_insert_with(|| stem.clone());
            }
            let flags = flag_reader.set(flags)?;
            data.stems.entry(stem).or_default().push(flags);
        }

        // Affixes apply in one step, with cross-products where a prefix and suffix can co-exist. Other directives
        // supply spelling suggestions or output typography, neither of which affects a wrap repair. The flag
        // encoding was settled by FlagReader before the dictionary was read.
        let mut crossing = HashMap::new();
        let mut conditions = HashMap::new();
        let mut declared_breaks = false;
        for line in affixes.trim_start_matches('\u{feff}').lines() {
            let fields: Vec<_> = line.split_ascii_whitespace().collect();
            match *fields.as_slice() {
                ["SET", encoding] if !encoding.eq_ignore_ascii_case("UTF-8") => {
                    return Err(format!("Expected a UTF-8 Hunspell pair, found {encoding}."));
                }
                ["ICONV", from, to, ..] => data.conversions.push((from.to_owned(), to.to_owned())),
                ["IGNORE", characters] => data.ignored.extend(characters.chars()),
                ["NEEDAFFIX", flag] => data.need_affix = Some(flag_reader.single(flag)?),
                ["BREAK", count] if count.bytes().all(|ch| ch.is_ascii_digit()) => declared_breaks = true,
                ["BREAK", sep] if !sep.bytes().all(|ch| ch.is_ascii_digit()) => {
                    data.separators.extend(sep.chars());
                }
                ["ONLYINCOMPOUND", flag] => data.only_in_compound = Some(flag_reader.single(flag)?),
                [kind @ ("PFX" | "SFX"), flag, cross @ ("Y" | "N"), _] => {
                    crossing.insert((kind, flag), cross == "Y");
                }
                [kind @ ("PFX" | "SFX"), flag, strip, add, condition, ..] => {
                    let prefix = kind == "PFX";
                    let set = if prefix { &mut data.prefixes } else { &mut data.suffixes };
                    let pattern = condition_pattern(condition);
                    let anchor = if prefix { format!("^(?:{pattern})") } else { format!("(?:{pattern})$") };
                    let condition = match conditions.entry(anchor) {
                        Entry::Occupied(entry) => Arc::clone(entry.get()),
                        Entry::Vacant(entry) => {
                            let regex = Regex::new(entry.key()).map_err(|e| format!("Invalid affix condition: {e}"))?;
                            Arc::clone(entry.insert(Arc::new(regex)))
                        }
                    };
                    // A continuation class after a slash (`0/L'D'Q'` in the French pair) would allow a second affix
                    // on the affixed form. This reader applies one step only, so it is set aside: such two-step forms
                    // stay unrecognised rather than being misread with the class as part of the affix.
                    let add = add.split_once('/').map_or(add, |(add, _)| add);
                    let add = if add == "0" { "" } else { add };
                    set.longest = set.longest.max(add.len());
                    set.by_edge.entry(add.to_owned()).or_default().push(Affix {
                        flag: flag_reader.single(flag)?,
                        cross: crossing.get(&(kind, flag)).copied().unwrap_or(false),
                        strip: if strip == "0" { String::new() } else { strip.to_owned() },
                        condition,
                    });
                }
                _ => {}
            }
        }
        // American English has no explicit BREAK directives and uses Hunspell's hyphen defaults.
        if !declared_breaks && data.separators.is_empty() {
            data.separators.push('-');
        }
        Ok(data)
    }

    fn converted<'a>(&self, word: &'a str) -> Cow<'a, str> {
        let mut converted = Cow::Borrowed(word);
        if converted.contains(self.ignored.as_slice()) {
            converted = Cow::Owned(converted.chars().filter(|character| !self.ignored.contains(character)).collect());
        }
        for (from, to) in &self.conversions {
            if converted.contains(from) {
                converted = Cow::Owned(converted.replace(from, to));
            }
        }
        converted
    }

    fn match_stem(&self, word: &str, flags: &[&Affix], hyphenated: bool) -> Option<&str> {
        if hyphenated && !word.contains('-') {
            return None;
        }
        let (stem, entries) = self.stems.get_key_value(word)?;
        entries
            .iter()
            .any(|entry| {
                !self.only_in_compound.is_some_and(|flag| entry.contains(flag))
                    && !(flags.is_empty() && self.need_affix.is_some_and(|flag| entry.contains(flag)))
                    && flags.iter().all(|affix| entry.contains(affix.flag) && affix.condition.is_match(stem))
            })
            .then_some(stem)
    }

    fn stem_or_affix(&self, word: &str, hyphenated: bool) -> Option<SpellingMatch<'_>> {
        // Try the whole entry, then suffixes. A witness keeps the dictionary's own spelling of the stem.
        if let Some(stem) = self.match_stem(word, &[], hyphenated) {
            return Some(SpellingMatch::Stem { stem, prefix: None, suffix: None });
        }
        for (base, suffix) in self.suffixes.matches(word, false) {
            if let Some(stem) = self.match_stem(&base, &[suffix], hyphenated) {
                return Some(SpellingMatch::Stem { stem, prefix: None, suffix: Some(suffix.flag) });
            }
        }

        // If a prefix permits crossing, reverse an eligible suffix too and check both against the final stem.
        for (base, prefix) in self.prefixes.matches(word, true) {
            if let Some(stem) = self.match_stem(&base, &[prefix], hyphenated) {
                return Some(SpellingMatch::Stem { stem, prefix: Some(prefix.flag), suffix: None });
            }
            if prefix.cross {
                for (base, suffix) in self.suffixes.matches(&base, false).filter(|(_, suffix)| suffix.cross) {
                    if let Some(stem) = self.match_stem(&base, &[prefix, suffix], hyphenated) {
                        return Some(SpellingMatch::Stem {
                            stem,
                            prefix: Some(prefix.flag),
                            suffix: Some(suffix.flag),
                        });
                    }
                }
            }
        }
        None
    }

    fn has_hyphenated_stem(&self, word: &str) -> bool {
        let input = self.converted(word);
        let lower = lowercase(&input);
        self.exact.contains(lower.as_ref())
            || self.stem_or_affix(&input, true).is_some()
            || input != lower && self.stem_or_affix(&lower, true).is_some()
    }

    fn match_whole(&self, word: &str) -> Option<SpellingMatch<'_>> {
        if word.is_empty() {
            return None;
        }
        let lower = lowercase(word);
        if let Some(witness) = self.stem_or_affix(word, false) {
            return Some(witness);
        }
        if word != lower
            && let Some(witness) = self.stem_or_affix(&lower, false)
        {
            return Some(witness);
        }

        // Hunspell also allows all capitals for an entry that begins with a capital.
        if word != lower && !word.chars().any(char::is_lowercase) {
            if let Some(stem) = self.mixed_case.get(word) {
                return Some(SpellingMatch::Stem { stem, prefix: None, suffix: None });
            }
            if let Some(witness) = self.stem_or_affix(&initial_capital(&lower), false) {
                return Some(witness);
            }
        }
        ordinal_or_number(&lower).then_some(SpellingMatch::Number)
    }

    fn accepts(&self, word: &str) -> bool {
        self.match_word(word, None).is_some()
    }

    fn analyse(&self, word: &str) -> Option<SpellingEvidence> {
        let mut parts = Vec::new();
        Some(match self.match_word(word, Some(&mut parts))? {
            SpellingMatch::Stem { stem, prefix: None, suffix: None } => SpellingEvidence::Entry { stem: stem.into() },
            SpellingMatch::Stem { stem, prefix, suffix } => {
                SpellingEvidence::Affixed { stem: stem.into(), prefix, suffix }
            }
            SpellingMatch::Compound => SpellingEvidence::Compound { parts },
            SpellingMatch::Number => SpellingEvidence::Number,
        })
    }

    fn match_word(&self, word: &str, parts: Option<&mut Vec<String>>) -> Option<SpellingMatch<'_>> {
        let word = self.converted(word);
        if let Some(witness) = self.match_whole(&word) {
            return Some(witness);
        }

        // After testing an all-capitals word intact, Hunspell looks for breaks in its initial-capital form.
        // An unlisted compound of two abbreviations therefore need not be recognised just because each is listed.
        let word = if !word.chars().any(char::is_lowercase) && word.chars().any(char::is_uppercase) {
            Cow::Owned(initial_capital(&lowercase(&word)))
        } else {
            word
        };
        self.match_compound(&word, parts).then_some(SpellingMatch::Compound)
    }

    fn match_compound(&self, word: &str, parts: Option<&mut Vec<String>>) -> bool {
        // Hunspell can accept a productive compound on its parts. Mark character positions reached
        // by recognised segments, keeping an intact compound eligible as a segment in its own right.
        // American English also strips hyphens at segment edges, so a run of dashes can form a break.
        // Both dialects reject excessive break counts, and a run of dashes alone contains no word.
        let default_breaks = self.separators == ['-'];
        let breaks: Vec<_> = word.char_indices().filter(|(_, ch)| self.separators.contains(ch)).take(10).collect();
        if breaks.is_empty() || breaks.len() == 10 || (default_breaks && breaks.len() == word.len()) {
            return false;
        }
        // At most nine breaks were accepted above. Keep one predecessor for each position, on the stack.
        // Ordinary lookup uses this only to check reachability. Analysis can also follow the chosen path back.
        let mut predecessors = [None; 10];
        predecessors[0] = Some(0);
        for (i, start) in std::iter::once(0).chain(breaks.iter().map(|&(at, ch)| at + ch.len_utf8())).enumerate() {
            if predecessors[i].is_none() {
                continue;
            }
            for (j, end) in breaks.iter().map(|&(at, _)| at).chain(std::iter::once(word.len())).enumerate().skip(i) {
                if (default_breaks && start == end) || self.match_whole(&word[start..end]).is_some() {
                    if j == breaks.len() {
                        if let Some(parts) = parts {
                            let mut edge = i;
                            let mut end = word.len();
                            loop {
                                let start =
                                    if edge == 0 { 0 } else { breaks[edge - 1].0 + breaks[edge - 1].1.len_utf8() };
                                if start < end {
                                    parts.push(word[start..end].into());
                                }
                                if edge == 0 {
                                    break;
                                }
                                end = breaks[edge - 1].0;
                                edge = predecessors[edge].expect("reachable compound segment");
                            }
                            parts.reverse();
                        }
                        return true;
                    }
                    predecessors[j + 1].get_or_insert(i);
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
    use super::{
        CachedLexicon, Dictionary, DictionaryData, Language, Lexicon, SpellingAnalysis, SpellingEvidence, WordList,
    };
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
    fn supplied_pairs_update_cached_verdicts_and_preserve_affix_evidence() {
        let mut lexicon = Dictionary::combined(&[], ["hedgecraft"]);
        // The compound must stay rejected even though both parts are listed, because BREAK 0 disables splitting.
        assert_eq!(lexicon.lookup("rosebuds"), Some(false));
        let dictionary = "\u{feff}3\nrosebud/S\nrose\nbud";
        let affixes = "SET UTF-8\nBREAK 0\nSFX S Y 1\nSFX S 0 s .";
        lexicon.add_hunspell(dictionary, affixes).unwrap();
        assert_eq!(lexicon.lookup("rosebuds"), Some(true));
        assert_eq!(lexicon.lookup("rose-bud"), Some(false));
        assert_eq!(lexicon.lookup("hedgecraft"), Some(true));
        assert_eq!(
            lexicon.analyse("rosebuds").evidence,
            Some(SpellingEvidence::Affixed { stem: "rosebud".into(), prefix: None, suffix: Some('S') })
        );

        // An unsuccessful addition does not change the active vocabulary.
        for (dictionary, affixes) in [
            ("<html>", "SET UTF-8"),
            ("1\na", "SET ISO8859-1"),
            ("1\na", "FLAG num"),
            ("1\na/S", "SFX S Y 1\nSFX S 0 s ["),
        ] {
            assert!(lexicon.add_hunspell(dictionary, affixes).is_err());
        }
        assert_eq!(lexicon.lookup("rosebuds"), Some(true));
        assert_eq!(lexicon.lookup("a"), Some(false));
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn native_callers_can_open_a_local_hunspell_pair() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("data");
        let mut lexicon = Dictionary::combined(&[], std::iter::empty::<String>());
        lexicon.add_hunspell_files(&path.join("en_GB.dic"), &path.join("en_GB.aff")).unwrap();
        assert_eq!(lexicon.lookup("colourful"), Some(true));
        assert!(lexicon.add_hunspell_files(&path.join("missing.dic"), &path.join("en_GB.aff")).is_err());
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
        let data = DictionaryData::read("1\nΟΣ-İ", "").unwrap();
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

    #[test]
    fn spelling_analysis_distinguishes_listed_hyphens_from_productive_splits() {
        let dictionary = Dictionary::bundled(Language::Uk);
        assert!(!dictionary.checked());

        // A listed hyphenated word and its inflection both have an intact stem. A productive compound
        // may pass lookup too, but its witness consists of independently accepted parts.
        assert_eq!(
            dictionary.analyse("CO-OPERATE"),
            SpellingAnalysis {
                accepted: true,
                language: Some(Language::Uk),
                evidence: Some(SpellingEvidence::Entry { stem: "co-operate".into() }),
            }
        );
        assert_eq!(
            dictionary.analyse("co-operates").evidence,
            Some(SpellingEvidence::Affixed { stem: "co-operate".into(), prefix: None, suffix: Some('S') })
        );
        assert_eq!(
            dictionary.analyse("inter-national").evidence,
            Some(SpellingEvidence::Compound { parts: vec!["inter".into(), "national".into()] })
        );
        assert_eq!(dictionary.exact_hyphenated("co-operates"), Some(true));
        assert_eq!(dictionary.exact_hyphenated("inter-national"), Some(false));
        assert!(dictionary.checked());
    }

    #[test]
    fn spelling_analysis_reports_other_verdicts_and_keeps_lookup_in_agreement() {
        let dictionary = Dictionary::combined(&[Language::Uk, Language::Usa], ["Thistle-powered"]);
        assert_eq!(
            dictionary.analyse("THISTLE-POWERED"),
            SpellingAnalysis { accepted: true, language: None, evidence: Some(SpellingEvidence::Extra) }
        );
        assert_eq!(dictionary.analyse("colorful").language, Some(Language::Usa));
        assert_eq!(dictionary.analyse("BIONTECH").evidence, Some(SpellingEvidence::Entry { stem: "BioNTech".into() }));
        assert_eq!(dictionary.analyse("21ST").evidence, Some(SpellingEvidence::Number));
        assert_eq!(dictionary.analyse("nqqqvmt"), SpellingAnalysis { accepted: false, language: None, evidence: None });

        // American break rules discard empty edge fragments. Keep the actual word in the witness.
        assert_eq!(
            dictionary.analyse("--cool--").evidence,
            Some(SpellingEvidence::Compound { parts: vec!["cool".into()] })
        );
        for word in ["", "dahlia", "co-operates", "inter-national", "---", "21st", "colorful", "THISTLE-POWERED"] {
            assert_eq!(Some(dictionary.analyse(word).accepted), dictionary.lookup(word), "{word}");
        }
    }

    #[test]
    fn spelling_analysis_shows_the_prefix_and_suffix_used_to_restore_a_stem() {
        // A small fixed affix table makes the crossing and individual flags unambiguous.
        let data = DictionaryData::read("1\nroot/PS", "PFX P Y 1\nPFX P 0 un .\nSFX S Y 1\nSFX S 0 s .").unwrap();
        assert_eq!(
            data.analyse("unroots"),
            Some(SpellingEvidence::Affixed { stem: "root".into(), prefix: Some('P'), suffix: Some('S') })
        );
        assert_eq!(
            data.analyse("unroot"),
            Some(SpellingEvidence::Affixed { stem: "root".into(), prefix: Some('P'), suffix: None })
        );
    }

    #[test]
    fn long_flags_continuation_classes_need_affix_and_ignore() {
        // FLAG long, as in the French pair: two-character flags, one interned character each. The continuation
        // class after the slash is set aside, so `chats` is recognised through the single suffix step.
        let affixes =
            "SET UTF-8\nFLAG long\nNEEDAFFIX ()\nSFX S. Y 1\nSFX S. 0 s/L'D' [^sxz]\nPFX L' Y 1\nPFX L' 0 l' .";
        let data = DictionaryData::read("3\nchat/S.L'\nchien/S.\nbase/()S.", affixes).unwrap();
        let chats = data.analyse("chats");
        let Some(SpellingEvidence::Affixed { stem, prefix: None, suffix: Some(suffix) }) = &chats else {
            panic!("a long suffix flag was not applied: {chats:?}");
        };
        assert_eq!((stem.as_str(), u32::from(*suffix) >= 0xE000), ("chat", true));
        assert!(data.analyse("l'chat").is_some(), "a long prefix flag was not applied");
        assert_eq!(data.analyse("l'chien"), None, "a prefix flag was taken from a neighbouring pair of characters");
        // A NEEDAFFIX stem is a word only with an affix.
        assert_eq!(data.analyse("base"), None);
        assert!(data.analyse("bases").is_some());
        // An unsupported flag encoding is refused rather than misread.
        assert!(DictionaryData::read("1\nchat/S.", "FLAG num\n").is_err());

        // The Ukrainian pair writes conditions as regular expressions. Alternation is read as written, and a negative
        // look-behind, which `regex` lacks, is rewritten: «зовуся» comes from «зватися» but not from «ізватися».
        let affixes = "SET UTF-8\nSFX Z Y 2\nSFX Z ватися овуся (?<!і)[з]ватися\nSFX Z ти в (^|[^о])нести";
        let data = DictionaryData::read("3\nзватися/Z\nізватися/Z\nнести/Z", affixes).unwrap();
        assert!(data.analyse("зовуся").is_some());
        assert_eq!(data.analyse("ізовуся"), None);
        assert!(data.analyse("несв").is_some());
        assert_eq!(super::condition_pattern("(?<!і)[з]ватися"), "(?:^|[^і])[з]ватися");
        assert_eq!(super::condition_pattern("(^|[^о])x"), "(^|[^о])x");

        // IGNORE removes the Ukrainian combining stress mark before lookup.
        let data = DictionaryData::read("1\nмолоко", "SET UTF-8\nIGNORE \u{301}\n").unwrap();
        assert!(data.analyse("моло\u{301}ко").is_some());
    }
}
