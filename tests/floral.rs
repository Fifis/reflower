use reflower::{Layout, Lexicon, Options, ParagraphMode, ReflowResult, WordList, all_rules, reflow_with_lexicon};
use std::collections::BTreeSet;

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

fn configuration(focus: &str) -> (Options, SampleLexicon) {
    // The sample passages stay plain text for the browser. Activate special input formats here only
    // for the fixtures that exercise those formats, as when running the R oracle over each case.
    let mut options = Options::default();
    match focus {
        "P_INDENT" | "P_INDENT_CASE" | "P_HANGING" | "P_PAGE_GAP" => options.paragraphs = ParagraphMode::Indent,
        "P_PREFIX" => options.prefix = Some("> ".into()),
        "P_SIGNATURE" => {
            options.flowed = true;
            options.delsp = true;
        }
        // Supply the complete word directly to test the lexical rule without loading an XML file.
        "H_ALTO" => options.alto.push((1, "sunflower".into())),
        "H_JOIN_UNKNOWN_HYPHEN" => options.aggressive = false,
        "H_PATTERN" => options.hyphenation = Some("UTF-8\nLEFTHYPHENMIN 2\nRIGHTHYPHENMIN 3\npetal3o".into()),
        "H_ORPHAN" => options.mark = true,
        "J_JOHNFLUX" => options.layout = Layout::Johnflux,
        "S_QUOTE_GROUP" => options.group_quotes = true,
        "P_MARKDOWN_BLOCK" => options.markdown = true,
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
    let lexicon = SampleLexicon {
        primary: WordList::new(words.split_whitespace(), true, rejected),
        exact: (focus == "H_EXACT_ENTRY").then_some(false),
        american: (focus == "H_DIALECTS").then(|| WordList::new(["colorful", "color", "ful"], true, Some(false))),
    };
    (options, lexicon)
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
    // Six line feeds mean five empty lines. Remove just the final file terminator so format=flowed
    // trailing spaces and any single blank lines within a passage remain available to the test.
    let split_samples = |source: &'static str| source.strip_suffix('\n').unwrap().split("\n\n\n\n\n\n");
    let samples: Vec<_> = split_samples(include_str!("../web/static/test.txt")).collect();
    let paragon: Vec<_> = split_samples(include_str!("../web/static/test-paragon.txt")).collect();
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
        let (mut options, dictionary) = configuration(focus);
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
