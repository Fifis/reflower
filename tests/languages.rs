//! Language profiles (LANG-01): the French, Russian, and Ukrainian word lists change reflow decisions, the generic
//! language uses none, and the downloaded Hunspell pairs are readable. English behaviour is guarded by the floral,
//! parity, and reference tests, which run with the English profile unchanged.

use reflower::{
    Abbreviations, Dictionary, Language, Options, ReflowResult, WordList, reflow_with_lexicon, reflow_with_options,
};
use std::path::Path;

fn options(language: Language) -> Options {
    Options { language, abbreviations: Abbreviations::for_language(language), ..Options::default() }
}

/// A lexicon that knows exactly `words` and rejects everything else, so that a joined spelling is refused.
fn lexicon(words: &[&str]) -> WordList {
    WordList::new(words.iter().copied(), true, Some(false))
}

fn hyphen(result: &ReflowResult, id: &str) -> (&'static str, &'static str) {
    let row = result.audit.iter().find(|row| row.id == id).unwrap_or_else(|| panic!("no audit row {id}"));
    (row.rule, row.choice)
}

/// «кто-нибудь» and «хто-небудь» keep their hyphen through the particle lists, under H_COMPOUND; without a profile
/// the same evidence leaves the hyphen to H_UNKNOWN.
#[test]
fn particles_keep_their_hyphen_when_the_joined_spelling_is_rejected() {
    let input = "Пришёл кто-\nнибудь из соседей.";
    let words = lexicon(&["пришёл", "кто", "из", "соседей"]);
    let russian = reflow_with_lexicon(input, &options(Language::Russian), &words).unwrap();
    assert_eq!(russian.text, ["Пришёл кто-нибудь из соседей."]);
    assert_eq!(hyphen(&russian, "1:11:hyphen"), ("H_COMPOUND", "retain"));
    let generic = reflow_with_lexicon(input, &options(Language::Generic), &words).unwrap();
    assert_ne!(hyphen(&generic, "1:11:hyphen").0, "H_COMPOUND");

    let input = "Скажи хто-\nнебудь правду.";
    let words = lexicon(&["скажи", "хто", "правду"]);
    let ukrainian = reflow_with_lexicon(input, &options(Language::Ukrainian), &words).unwrap();
    assert_eq!(ukrainian.text, ["Скажи хто-небудь правду."]);
    assert_eq!(hyphen(&ukrainian, "1:10:hyphen"), ("H_COMPOUND", "retain"));
}

/// A particle never overrides a recognised joined spelling: «мес-то» is the word «место».
#[test]
fn a_recognised_joined_word_outranks_a_particle() {
    let words = lexicon(&["это", "место", "пустое"]);
    let result = reflow_with_lexicon("Это мес-\nто пустое.", &options(Language::Russian), &words).unwrap();
    assert_eq!(result.text, ["Это место пустое."]);
    assert_eq!(hyphen(&result, "1:8:hyphen"), ("H_JOIN_ONLY", "drop"));
}

/// The conjunction after a suspended hyphen comes from the language profile.
#[test]
fn suspended_hyphens_use_the_languages_conjunctions() {
    let input = "Это северо-\nи южноамериканский обычай.";
    let words = lexicon(&["это", "северо", "и", "южноамериканский", "обычай"]);
    let russian = reflow_with_lexicon(input, &options(Language::Russian), &words).unwrap();
    assert_eq!(russian.text, ["Это северо- и южноамериканский обычай."]);
    assert_eq!(hyphen(&russian, "1:11:hyphen"), ("H_SUSPENDED", "space"));
    let generic = reflow_with_lexicon(input, &options(Language::Generic), &words).unwrap();
    assert_ne!(hyphen(&generic, "1:11:hyphen").0, "H_SUSPENDED");
}

/// Title abbreviations of each language keep the name in the sentence; the following sentence still splits.
#[test]
fn title_abbreviations_do_not_end_sentences() {
    let cases = [
        (
            Language::Russian,
            "Мы шли по улице им. Пушкина. Затем стемнело.",
            ["Мы шли по улице им. Пушкина.", "Затем стемнело."],
        ),
        (
            Language::Ukrainian,
            "Вулиця ім. Шевченка була тиха. Потім пішов дощ.",
            ["Вулиця ім. Шевченка була тиха.", "Потім пішов дощ."],
        ),
        (
            Language::French,
            "Il a parlé à M. Dupont. Puis il est parti.",
            ["Il a parlé à M. Dupont.", "Puis il est parti."],
        ),
    ];
    for (language, input, expected) in cases {
        let result = reflow_with_options(input, &options(language)).unwrap();
        assert_eq!(result.text, expected, "{language:?}");
    }
    let russian = reflow_with_options(cases[0].1, &options(Language::Russian)).unwrap();
    assert!(russian.audit.iter().any(|row| row.kind == "sentence" && row.rule == "S_TITLE"), "S_TITLE did not act");
}

/// A language without a bundled dictionary is never processed with the English one.
#[test]
fn languages_without_a_bundled_dictionary_use_no_spelling_evidence() {
    let result = reflow_with_options("Это насе-\nкомое.", &options(Language::Russian)).unwrap();
    assert_eq!(result.text, ["Это насе-комое."]);
    assert_eq!(hyphen(&result, "1:9:hyphen").0, "H_UNKNOWN");
}

/// The abbreviation classes follow the language; the generic language has none.
#[test]
fn abbreviation_classes_follow_the_language() {
    assert_eq!(Abbreviations::for_language(Language::Uk).title, Abbreviations::default().title);
    assert!(Abbreviations::for_language(Language::Russian).title.contains(&"им".to_owned()));
    assert!(Abbreviations::for_language(Language::Ukrainian).flexible.contains(&"січ".to_owned()));
    let generic = Abbreviations::for_language(Language::Generic);
    assert!(generic.title.is_empty() && generic.reference.is_empty() && generic.flexible.is_empty());
}

/// The downloaded pairs are read by the recogniser: French with FLAG long, Ukrainian with IGNORE.
#[test]
fn downloaded_dictionaries_are_readable() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("data");
    let cases = [
        ("fr_FR", ["couverture", "chats"].as_slice()),
        ("ru_RU", ["одеяло", "насекомый"].as_slice()),
        ("uk_UA", ["ковдра", "ко\u{301}вдра"].as_slice()),
    ];
    for (stem, words) in cases {
        let mut dictionary = Dictionary::combined(&[], Vec::<String>::new());
        let (dic, aff) = (root.join(format!("{stem}.dic")), root.join(format!("{stem}.aff")));
        dictionary.add_hunspell_files(&dic, &aff).unwrap_or_else(|error| panic!("{stem}: {error}"));
        for word in words {
            assert!(dictionary.analyse(word).accepted, "{stem} does not recognise {word}");
        }
    }
}
