use reflower::{
    Abbreviations, Language, Layout, Lexicon, Options, ParagraphMode, ReflowResult, WordList, all_rules,
    reflow_with_lexicon,
};
use std::collections::BTreeSet;

/// The browser's test text, loaded by its test button, and the expected answers.
const FIXTURE: &str = include_str!("../web/static/test.txt");
const FIXTURE_PARAGON: &str = include_str!("../web/static/test-paragon.txt");

/// The test text of the French, Russian, and Ukrainian pages, with answers: translations of the English text, sample
/// for sample and in the same order, so that each takes the configuration of the English sample at its position.
const TRANSLATIONS: &[(Language, &str, &str)] = &[
    (Language::French, include_str!("../web/static/test-fr.txt"), include_str!("../web/static/test-paragon-fr.txt")),
    (Language::Russian, include_str!("../web/static/test-ru.txt"), include_str!("../web/static/test-paragon-ru.txt")),
    (Language::Ukrainian, include_str!("../web/static/test-uk.txt"), include_str!("../web/static/test-paragon-uk.txt")),
];

/// Passages are separated by two empty lines (three line feeds). Only the final file terminator is removed, so that
/// format=flowed trailing spaces and the single empty lines within a passage remain part of it.
fn split_samples(source: &'static str) -> std::str::Split<'static, &'static str> {
    source.strip_suffix('\n').unwrap().split("\n\n\n")
}

// Each entry accompanies the input and R-derived answer at the same position in the two static files.
const PETALS_BY_SAMPLE: &[&str] = &[
    "P_BLANK S_PARAGRAPH_END",
    "P_INDENT",
    "P_INDENT_CASE",
    "P_HANGING",
    "P_PAGE_GAP",
    "P_INDENT_CHANGE",
    "P_PREFIX",
    "P_SIGNATURE P_QUOTE_DEPTH P_FLOWED J_FLOWED",
    "H_ALTO",
    "H_NUMBER_RANGE",
    "H_DASH",
    "H_BEFORE_PUNCT",
    "H_NONLEXICAL",
    "H_SOFT",
    "H_NONBREAKING",
    "H_EXACT_ENTRY H_JOIN_UNKNOWN_HYPHEN H_JOIN_UNKNOWN_HYPHEN_DROP",
    "H_DIALECTS",
    "H_SUSPENDED",
    "H_ATTESTED_JOIN",
    "H_ATTESTED_HYPHEN",
    "H_BOTH_ATTESTED",
    "H_BOTH_ATTESTED_PREFER_JOINED",
    "H_CAPITAL",
    "H_JOIN_ONLY",
    "H_JOIN_FRAGMENT",
    "H_BOTH_VALID",
    "H_HYPHEN_VALID",
    "H_JOIN_UNKNOWN_HYPHEN",
    "H_COMPOUND",
    "H_PATTERN",
    "H_SUFFIX",
    "H_UNKNOWN",
    "H_ORPHAN M_REVIEW_MARKERS",
    "J_PUNCT",
    "J_UNMARKED_WORD J_UNMARKED_WORD_FUSE",
    "J_LIST_LINES",
    "J_JOHNFLUX J_JOHNFLUX_SPLIT",
    "J_STRUCTURE",
    "S_URL_EMAIL",
    "S_DOI",
    "S_DECIMAL",
    "S_FOLLOWING_PUNCT S_SEPARATED_CLOSER",
    "S_DOTTED_INITIAL",
    "S_ABBREVIATION_INTERNAL S_CONNECTIVE",
    "S_EMBEDDED_DOT",
    "S_DOUBLE_SPACE",
    "S_ORTHOGRAPHIC S_DOTTED",
    "S_DIALOGUE_TAG",
    "S_ELLIPSIS",
    "S_ELLIPSIS_BEFORE_CAPITAL",
    "S_TITLE",
    "S_REFERENCE",
    "S_SCIENTIFIC_ABBREVIATION",
    "S_MONTH",
    "S_MONTH_BEFORE_CAPITAL",
    "S_DEGREE_END",
    "S_INITIAL",
    "S_ABBREVIATION",
    "S_LIST_LABEL",
    "S_NUMBER_OR_LIST",
    "S_NUMBER_OR_LIST_WEAK",
    "S_LOWERCASE S_CHKTEX_12",
    "S_LOWERCASE_AT_WRAP",
    "S_MISSING_SPACE S_MISSING_SPACE_BEFORE_CAPITAL",
    "S_EXCLAMATION_QUESTION",
    "S_CAPITAL_END S_CHKTEX_13",
    "S_NEXT_NUMBER",
    "S_CLOSING_MARK",
    "S_SHORT_WORD",
    "S_DEFAULT",
    "S_NEXT_NOT_CAPITAL",
    "S_PARENTHETICAL",
    "S_QUOTE_GROUP",
];

// Appended browser examples use independently written answers. Each runs with just its target petals
// enabled so other extended heuristics cannot accidentally make the expected output pass.
const EXTENDED_PETALS_BY_SAMPLE: &[&str] = &[
    "H_MULTILINE",
    "J_MULTILINE",
    "J_WRAP_NUMBER",
    "J_WRAP_URL",
    "S_LIST_MARKER",
    "S_BIBLIOGRAPHY",
    "S_PROPER_NAME",
    "S_TECHNICAL",
    "P_HEADING",
    "S_MISSING_TERMINAL",
    "O_CONFUSION",
    "O_PAGE_HEAD",
    "O_COLUMN_LAYOUT",
    "S_OCR_STOP",
    "F_LITERAL_BLOCK P_PROTECTED_BLOCK",
    "S_FORMAT_MATH",
    "S_TEX_SPACE",
    "S_TEX_STOP",
    "P_MARKDOWN_BLOCK F_MARKDOWN_LITERAL",
    "F_HTML_LITERAL",
    "F_LATEX_LITERAL",
];

// Keep spelling results deterministic. A few lexical petals need an entry or a second dialect in addition
// to the primary vocabulary, so those two sources are supplied only in their respective scenarios.
struct SampleLexicon {
    primary: WordList,
    exact: Option<bool>,
    american: Option<WordList>,
}

impl Lexicon for SampleLexicon {
    fn lookup(&self, word: &str) -> Option<bool> {
        self.primary.lookup(word)
    }

    fn exact_hyphenated(&self, _word: &str) -> Option<bool> {
        self.exact
    }

    fn alternate(&self, word: &str) -> Option<bool> {
        self.american.as_ref().and_then(|words| words.lookup(word))
    }

    fn alternate_language(&self) -> Option<&'static str> {
        self.american.as_ref().map(|_| "en_US")
    }
}

fn configuration(focus: &str, language: Language) -> (Options, SampleLexicon) {
    // The sample passages stay plain text for the browser. Activate special input formats here only
    // for the fixtures that exercise those formats, as when running the R oracle over each case.
    let abbreviations = Abbreviations::for_language(language);
    let mut options = Options { language, abbreviations, ..Options::default() };
    match focus {
        "P_INDENT" | "P_INDENT_CASE" | "P_HANGING" | "P_PAGE_GAP" => options.paragraphs = ParagraphMode::Indent,
        "P_PREFIX" => options.prefix = Some("> ".into()),
        "P_SIGNATURE" => {
            options.flowed = true;
            options.delsp = true;
        }
        // Supply the complete word directly to test the lexical rule without loading an XML file.
        "H_ALTO" => options.alto.push((1, translated("sunflower", language).into())),
        "H_JOIN_UNKNOWN_HYPHEN" => options.aggressive = false,
        "H_PATTERN" => {
            let pattern = translated("petal3o", language);
            options.hyphenation = Some(format!("UTF-8\nLEFTHYPHENMIN 2\nRIGHTHYPHENMIN 3\n{pattern}"));
        }
        "H_ORPHAN" => options.mark = true,
        "J_JOHNFLUX" => options.layout = Layout::Johnflux,
        "S_QUOTE_GROUP" => options.group_quotes = true,
        "P_MARKDOWN_BLOCK" => options.markdown = true,
        "F_HTML_LITERAL" => options.html = true,
        "F_LATEX_LITERAL" => options.latex = true,
        "H_MULTILINE" => options.max_empty_lines = 1,
        _ => {}
    }

    // A word outside the small fixture vocabulary counts as rejected unless that scenario needs an unknown result.
    let (words, rejected) = match focus {
        "H_EXACT_ENTRY" => ("sunflower sun-flower sun flower", Some(false)),
        "H_DIALECTS" => ("colourful colour ful", Some(false)),
        "H_JOIN_ONLY" => ("dandelion", Some(false)),
        "H_JOIN_FRAGMENT" => ("chrysanthemum", None),
        "H_BOTH_VALID" => ("waterlily water-lily water lily", Some(false)),
        "H_HYPHEN_VALID" => ("rose-bud rose bud", Some(false)),
        "H_JOIN_UNKNOWN_HYPHEN" => ("buttercup butter cup", None),
        "H_COMPOUND" => ("leek parade", Some(false)),
        "J_UNMARKED_WORD" | "H_MULTILINE" => ("chrysanthemum", Some(false)),
        "J_MULTILINE" => ("rhododendron", Some(false)),
        "O_CONFUSION" => ("modern lilies", Some(false)),
        _ => ("", Some(false)),
    };
    // Only English has a second dialect to disagree with.
    let dialects = focus == "H_DIALECTS" && language == Language::Uk;
    let lexicon = SampleLexicon {
        primary: WordList::new(translated(words, language).split_whitespace(), true, rejected),
        exact: (focus == "H_EXACT_ENTRY").then_some(false),
        american: dialects.then(|| WordList::new(["colorful", "color", "ful"], true, Some(false))),
    };
    (options, lexicon)
}

/// The sample words, ALTO word, or hyphenation pattern of an English sample in the language of its translation.
/// A translation of the dialect sample needs only the joined spelling, since no other language has a second dialect.
fn translated(english: &'static str, language: Language) -> &'static str {
    match (english, language) {
        ("sunflower", Language::French) => "tournesol",
        ("sunflower", Language::Russian) => "подсолнух",
        ("sunflower", Language::Ukrainian) => "соняшник",
        ("petal3o", Language::French) => "talo3lo",
        ("petal3o", Language::Russian | Language::Ukrainian) => "ко3ло",
        ("sunflower sun-flower sun flower", Language::French) => "tournesol tourne-sol tourne sol",
        ("sunflower sun-flower sun flower", Language::Russian) => "подсолнух подсол-нух подсол нух",
        ("sunflower sun-flower sun flower", Language::Ukrainian) => "соняшник соняш-ник соняш ник",
        ("colourful colour ful", Language::French) => "multicolore",
        ("colourful colour ful", Language::Russian) => "разноцветная",
        ("colourful colour ful", Language::Ukrainian) => "різнобарвна",
        ("dandelion", Language::French) => "pissenlit",
        ("dandelion", Language::Russian) => "одуванчик",
        ("dandelion", Language::Ukrainian) => "кульбаба",
        ("chrysanthemum", Language::French) => "chrysanthème",
        ("chrysanthemum", Language::Russian | Language::Ukrainian) => "хризантема",
        ("waterlily water-lily water lily", Language::French) => "laurierrose laurier-rose laurier rose",
        ("waterlily water-lily water lily", Language::Russian) => "водолилия водо-лилия водо лилия",
        ("waterlily water-lily water lily", Language::Ukrainian) => "водолілія водо-лілія водо лілія",
        ("rose-bud rose bud", Language::French) => "rose-thé rose thé",
        ("rose-bud rose bud", Language::Russian) => "роза-бутон роза бутон",
        ("rose-bud rose bud", Language::Ukrainian) => "троянда-бутон троянда бутон",
        ("buttercup butter cup", Language::French) => "beurrefleur beurre fleur",
        ("buttercup butter cup", Language::Russian) => "маслоцвет масло цвет",
        ("buttercup butter cup", Language::Ukrainian) => "маслоцвіт масло цвіт",
        ("leek parade", Language::French) => "poireau défilé",
        ("leek parade", Language::Russian) => "лук парад",
        ("leek parade", Language::Ukrainian) => "цибуля парад",
        ("rhododendron", Language::Russian | Language::Ukrainian) => "рододендрон",
        ("modern lilies", Language::French) => "modernes lys",
        ("modern lilies", Language::Russian) => "современные лилии",
        ("modern lilies", Language::Ukrainian) => "сучасні лілії",
        _ => english,
    }
}

fn triggered(result: &ReflowResult, output: &str, petal: &str) -> bool {
    // Refinements often share their parent’s audit label. Evidence flags and rendered markers
    // show that the named refinement acted, rather than merely being enabled by the preset.
    if petal == "M_REVIEW_MARKERS" {
        return output.contains("!CHECK!");
    }
    let marker = match petal {
        "H_EXACT_ENTRY" => "hyphenated-entry=FALSE".into(),
        "H_DIALECTS" => "dialects-disagree".into(),
        "S_CHKTEX_12" => "CHK12-like".into(),
        "S_CHKTEX_13" => "CHK13-like".into(),
        _ => format!("petal={petal}"),
    };
    result.audit.iter().any(|row| row.rule == petal || row.evidence.contains(&marker))
}

#[test]
fn floral_samples_match_their_paragon_and_exercise_every_petal() {
    let samples: Vec<_> = split_samples(FIXTURE).collect();
    let paragon: Vec<_> = split_samples(FIXTURE_PARAGON).collect();
    let expected_count = PETALS_BY_SAMPLE.len() + EXTENDED_PETALS_BY_SAMPLE.len();
    assert_eq!(samples.len(), expected_count);
    assert_eq!(paragon.len(), expected_count);

    // Compare the entire output as well as a positive trace of each target. Collect failures so a change
    // to precedence reveals all affected cases in one test run.
    let mut covered = BTreeSet::new();
    let mut mismatches = Vec::new();
    let cases = PETALS_BY_SAMPLE.iter().chain(EXTENDED_PETALS_BY_SAMPLE);
    for (index, ((input, expected), targets)) in samples.into_iter().zip(paragon).zip(cases).enumerate() {
        let mut petals = targets.split_whitespace();
        let focus = petals.next().unwrap();
        let (mut options, dictionary) = configuration(focus, Language::Uk);
        if index >= PETALS_BY_SAMPLE.len() {
            options.include.extend(targets.split_whitespace().map(str::to_owned));
        }
        let result = reflow_with_lexicon(input, &options, &dictionary).unwrap();
        let output = result.output();
        if output != expected {
            mismatches.push(format!("Sample {} ({focus}): {output:?} != {expected:?}", index + 1));
        }
        for petal in std::iter::once(focus).chain(petals) {
            if triggered(&result, &output, petal) {
                covered.insert(petal);
            } else {
                mismatches.push(format!("Sample {} did not trigger {petal}", index + 1));
            }
        }
    }
    let catalogue: BTreeSet<_> = all_rules().iter().map(|item| item.id).collect();
    assert!(mismatches.is_empty(), "{} floral mismatches:\n{}", mismatches.len(), mismatches.join("\n"));
    assert_eq!(covered, catalogue);
}

/// The French, Russian, and Ukrainian test texts give their answers. Each sample runs with the options of the English
/// sample at its position and with its own language's word lists and sample words. Rules whose evidence is still
/// bound to English (the OCR false stop, Title Case headings, dialects) need not act in a translation, so this test
/// compares outputs only; the English test above covers every rule.
#[test]
fn translated_samples_match_their_paragon() {
    let cases: Vec<&str> = PETALS_BY_SAMPLE.iter().chain(EXTENDED_PETALS_BY_SAMPLE).copied().collect();
    let mut mismatches = Vec::new();
    for &(language, text, answers) in TRANSLATIONS {
        let samples: Vec<_> = split_samples(text).collect();
        let paragon: Vec<_> = split_samples(answers).collect();
        assert_eq!((samples.len(), paragon.len()), (cases.len(), cases.len()), "{language:?}: sample count");
        for (index, ((input, expected), targets)) in samples.iter().zip(&paragon).zip(&cases).enumerate() {
            let focus = targets.split_whitespace().next().unwrap();
            let (mut options, dictionary) = configuration(focus, language);
            if index >= PETALS_BY_SAMPLE.len() {
                options.include.extend(targets.split_whitespace().map(str::to_owned));
            }
            let output = reflow_with_lexicon(input, &options, &dictionary).unwrap().output();
            if output != *expected {
                mismatches.push(format!("{language:?} sample {} ({focus}): {output:?} != {expected:?}", index + 1));
            }
        }
    }
    assert!(mismatches.is_empty(), "{} translated mismatches:\n{}", mismatches.len(), mismatches.join("\n"));
}
