use reflower::{Layout, Lexicon, Options, WordList, reflow_with_lexicon, reflow_with_options};

#[test]
fn lexical_cascade_applies_repairs_and_preserves_audit_coordinates() {
    let lexicon = WordList::new(
        ["international", "internationalisation", "cooperate", "co-operate", "co", "operate", "well", "known", "first"],
        true,
        Some(false),
    );
    let input = "  International-\nisation works. Co-\noperate now. Well-\nknown facts. First-\nand second-order.";
    let options = Options { mark: true, marker: "[?]".into(), ..Options::default() };
    let marked = reflow_with_lexicon(input, &options, &lexicon).unwrap();
    assert_eq!(
        marked.text,
        ["International[?]isation works.", "Co-[?]operate now.", "Well-[?]known facts.", "First-[?] and second-order.",]
    );
    let hyphens: Vec<_> = marked
        .audit
        .iter()
        .filter(|row| row.kind == "hyphen")
        .map(|row| (row.id.as_str(), row.rule, row.choice))
        .collect();
    assert_eq!(
        hyphens,
        [
            ("1:16:hyphen", "H_JOIN_ONLY", "drop"),
            ("2:18:hyphen", "H_BOTH_VALID", "retain"),
            ("3:18:hyphen", "H_COMPOUND", "retain"),
            ("4:19:hyphen", "H_SUSPENDED", "space"),
        ]
    );
    assert!(marked.audit.iter().any(|row| row.id == "2:14:sentence"));
    let unmarked = reflow_with_lexicon(input, &Options::default(), &lexicon).unwrap();
    assert_eq!(marked.audit, unmarked.audit);
}

#[test]
fn glyphs_and_ranges_decide_before_any_dictionary_queries() {
    let input = "Co\u{ad}\noperate. Well‑\nknown.\n\nPages 12–\n14.\n\nAn aside—\ncontinued.";
    let options = Options { repair_unmarked: false, layout: Layout::Ignore, ..Options::default() };
    let result = reflow_with_options(input, &options).unwrap();
    assert_eq!(result.text, ["Cooperate.", "Well‑known.", "", "Pages 12–14.", "", "An aside— continued."]);
    let hyphens: Vec<_> =
        result.audit.iter().filter(|row| row.kind == "hyphen").map(|row| (row.rule, row.ambiguous)).collect();
    assert_eq!(hyphens, [("H_SOFT", false), ("H_NONBREAKING", true), ("H_NUMBER_RANGE", true), ("H_DASH", true)]);
    assert!(!result.summary.dictionary_loaded);
}

#[test]
fn uses_attestation_across_paragraphs_and_honours_the_aggressive_refinement() {
    let words = WordList::new(["cooperate", "co-operate", "co", "operate"], true, Some(false));
    let input = "Co-\noperate.\n\nWe cooperate and cooperate.\nWe co‐operate.";
    let mut options = Options { repair_unmarked: false, layout: Layout::Ignore, ..Options::default() };
    let aggressive = reflow_with_lexicon(input, &options, &words).unwrap();
    options.aggressive = false;
    let conservative = reflow_with_lexicon(input, &options, &words).unwrap();
    assert_eq!(aggressive.text[0], "Cooperate.");
    assert_eq!(conservative.text[0], "Co-operate.");
    let row = aggressive.audit.iter().find(|row| row.rule == "H_BOTH_ATTESTED").unwrap();
    assert!(row.evidence.contains("intact counts=2/1; petal=H_BOTH_ATTESTED_PREFER_JOINED"));
}

#[test]
fn unicode_case_matches_the_reference_for_attestation_alto_and_suffixes() {
    let words = WordList::new([] as [&str; 0], true, Some(false));

    // R lowercases uppercase sigma to σ even at the end of a word. Attestation precedes the capital guard.
    let input = "The Ο-\nΣ detail.\n\nThe οσ detail.";
    let result = reflow_with_lexicon(input, &Options::default(), &words).unwrap();
    assert_eq!(result.text[0], "The ΟΣ detail.");
    assert_eq!(result.audit[0].rule, "H_ATTESTED_JOIN");

    // A dotted capital I compares with plain i in R. The ALTO repair preserves the printed uppercase character.
    let options = Options { alto: vec![(1, "island".into())], ..Options::default() };
    let result = reflow_with_lexicon("An İ-\nsland rose.", &options, &words).unwrap();
    assert_eq!(result.text[0], "An İsland rose.");
    assert_eq!(result.audit[0].rule, "H_ALTO");

    // With the capital guard excluded, dotted I also allows a case-insensitive match for the suffix -ing.
    let options = Options { exclude: vec!["H_CAPITAL".into()], ..Options::default() };
    let result = reflow_with_lexicon("A flow-\nİNG brook.", &options, &words).unwrap();
    assert_eq!(result.text[0], "A flowİNG brook.");
    assert_eq!(result.audit[0].rule, "H_SUFFIX");
}

#[test]
fn exact_entry_evidence_distinguishes_complete_spellings_from_productive_compounds() {
    struct Words;
    impl Lexicon for Words {
        fn lookup(&self, word: &str) -> Option<bool> {
            Some(matches!(
                word,
                "inter"
                    | "national"
                    | "international"
                    | "inter-national"
                    | "co"
                    | "operate"
                    | "cooperate"
                    | "co-operate"
            ))
        }
        fn exact_hyphenated(&self, word: &str) -> Option<bool> {
            Some(word == "co-operate")
        }
    }
    let input = "The inter-\nnational show. We co-\noperate.";
    let mut options = Options { repair_unmarked: false, ..Options::default() };
    let result = reflow_with_lexicon(input, &options, &Words).unwrap();
    assert_eq!(result.text, ["The international show.", "We co-operate."]);
    let rows: Vec<_> = result.audit.iter().filter(|row| row.kind == "hyphen").collect();
    assert_eq!((rows[0].rule, rows[1].rule), ("H_JOIN_UNKNOWN_HYPHEN", "H_BOTH_VALID"));
    assert!(rows[0].evidence.contains("hyphenated-entry=FALSE"));
    assert!(rows[1].evidence.contains("hyphenated-entry=TRUE"));
    options.exclude.push("H_EXACT_ENTRY".into());
    assert_eq!(reflow_with_lexicon(input, &options, &Words).unwrap().text[0], "The inter-national show.");
}

#[test]
fn the_lexical_cascade_prioritises_fragments_and_distinguishes_unknown_spellings() {
    let input = "We co-\noperate.";
    let mut options = Options::default();
    let apply = |options: &Options, words: &WordList| {
        let result = reflow_with_lexicon(input, options, words).unwrap();
        let row = &result.audit[0];
        (row.rule, row.choice, row.evidence.clone())
    };

    // Both full spellings are accepted, but only one fragment is. The aggressive refinement decides first.
    let two_spellings = WordList::new(["cooperate", "co-operate", "co"], true, Some(false));
    let (rule, choice, _) = apply(&options, &two_spellings);
    assert_eq!((rule, choice), ("H_JOIN_FRAGMENT", "drop"));
    options.aggressive = false;
    let (rule, choice, _) = apply(&options, &two_spellings);
    assert_eq!((rule, choice), ("H_BOTH_VALID", "retain"));

    let hyphenated = WordList::new(["co-operate"], true, Some(false));
    let (rule, choice, _) = apply(&options, &hyphenated);
    assert_eq!((rule, choice), ("H_HYPHEN_VALID", "retain"));

    // An unknown hyphenated spelling keeps its hyphen in the conservative policy. An outright rejection
    // would instead activate H_JOIN_ONLY. The aggressive refinement favours the known full spelling.
    let hyphen_unknown = WordList::new(["cooperate", "co", "operate"], true, None);
    let (rule, choice, _) = apply(&options, &hyphen_unknown);
    assert_eq!((rule, choice), ("H_JOIN_UNKNOWN_HYPHEN", "retain"));
    options.aggressive = true;
    let (rule, choice, evidence) = apply(&options, &hyphen_unknown);
    assert_eq!((rule, choice), ("H_JOIN_UNKNOWN_HYPHEN", "drop"));
    assert!(evidence.contains("petal=H_JOIN_UNKNOWN_HYPHEN_DROP"));
}

#[test]
fn allows_a_pattern_break_only_when_active_and_without_stronger_spelling_evidence() {
    let empty = WordList::new([] as [&str; 0], true, Some(false));
    let mut options = Options {
        hyphenation: Some("UTF-8\nLEFTHYPHENMIN 2\nRIGHTHYPHENMIN 3\nhy3ph\nhe2n\nhena4\nhen5at".into()),
        ..Options::default()
    };
    let apply = |input: &str, options: &Options| reflow_with_lexicon(input, options, &empty).unwrap();
    let allowed = apply("The hy-\nphenation test.", &options);
    assert_eq!(allowed.text, ["The hyphenation test."]);
    assert!(allowed.audit.iter().any(|row| row.rule == "H_PATTERN" && row.evidence.contains("pattern-break=TRUE")));
    let forbidden = apply("The hyph-\nenation test.", &options);
    assert_eq!(forbidden.text, ["The hyph-enation test."]);
    assert!(forbidden.audit.iter().any(|row| row.kind == "hyphen" && row.evidence.contains("pattern-break=FALSE")));
    options.exclude.push("H_PATTERN".into());
    assert_eq!(apply("The hy-\nphenation test.", &options).text, ["The hy-phenation test."]);
    options.exclude.clear();
    options.hyphenation = None;
    let unknown = apply("The hy-\nphenation test.", &options);
    assert!(unknown.audit.iter().any(|row| row.kind == "hyphen" && row.evidence.contains("pattern-break=NA")));
}

#[test]
fn alto_can_settle_visible_and_unmarked_wraps_and_can_be_disabled() {
    let empty = WordList::new([] as [&str; 0], true, Some(false));
    for (input, word, kind, choice) in [
        ("The sun-\nflower bowed.", "sunflower", "hyphen", "drop"),
        ("The sun-\nflower bowed.", "sun-flower", "hyphen", "retain"),
        ("The sun\nflower bowed.", "sunflower", "join", "retain"),
    ] {
        let options = Options { alto: vec![(1, word.into())], ..Options::default() };
        let result = reflow_with_lexicon(input, &options, &empty).unwrap();
        assert_eq!(result.output(), format!("The {word} bowed."));
        let row = result.audit.iter().find(|row| row.rule == "H_ALTO").unwrap();
        assert_eq!((row.kind, row.choice, row.ambiguous), (kind, choice, false));
    }
    let options = Options { alto: vec![(1, "sunflower".into())], exclude: vec!["H_ALTO".into()], ..Options::default() };
    let result = reflow_with_lexicon("The sun-\nflower bowed.", &options, &empty).unwrap();
    assert_eq!(result.output(), "The sun-flower bowed.");
}

#[test]
fn unmarked_repairs_need_a_definite_rejection_but_are_reported_in_both_policies() {
    let input = "The govern\nment responded.\n\nThe government replied.";
    let words = WordList::new(["govern", "government"], true, Some(false));
    let mut options = Options::default();
    let aggressive = reflow_with_lexicon(input, &options, &words).unwrap();
    options.aggressive = false;
    let cautious = reflow_with_lexicon(input, &options, &words).unwrap();
    assert_eq!(aggressive.text[0], "The government responded.");
    assert_eq!(cautious.text[0], "The govern ment responded.");
    let row = cautious.audit.iter().find(|row| row.rule == "J_UNMARKED_WORD").unwrap();
    assert_eq!(row.choice, "space");
    assert!(row.evidence.contains("intact count=1"));
    let unknown = WordList::new(["government"], true, None);
    assert_eq!(reflow_with_lexicon(input, &Options::default(), &unknown).unwrap().text[0], cautious.text[0]);
}

#[test]
fn missing_dictionary_warns_once_for_visible_hyphens_and_silently_skips_unmarked_repairs() {
    struct Unavailable;
    impl Lexicon for Unavailable {
        fn lookup(&self, _: &str) -> Option<bool> {
            panic!("no dictionary is available")
        }
        fn available(&self) -> bool {
            false
        }
    }
    let options = Options { exclude: vec!["H_PATTERN".into()], ..Options::default() };
    let result = reflow_with_lexicon("A sun-\nflower and a moon-\nbeam.", &options, &Unavailable).unwrap();
    assert_eq!(result.output(), "A sun-flower and a moon-beam.");
    let hyphens: Vec<_> = result.audit.iter().filter(|row| row.kind == "hyphen").collect();
    assert_eq!(hyphens.iter().map(|row| row.rule).collect::<Vec<_>>(), ["H_UNKNOWN", "H_UNKNOWN"]);
    assert!(hyphens.iter().all(|row| row.evidence.contains("known(joined/hyphenated/left/right)=NA/NA/NA/NA")));
    assert_eq!(result.warnings.len(), 1);
    assert!(result.warnings[0].contains("dictionary is available"));
    assert!(!result.summary.dictionary_loaded);
    let unmarked = reflow_with_lexicon("They will set\ntle disputes.", &options, &Unavailable).unwrap();
    assert_eq!(unmarked.output(), "They will set tle disputes.");
    assert!(unmarked.warnings.is_empty());
    assert!(!unmarked.audit.iter().any(|row| row.rule == "J_UNMARKED_WORD"));
}

#[test]
fn punctuation_attaches_before_layout_but_visible_hyphens_have_their_own_petal() {
    let empty = WordList::new([] as [&str; 0], true, Some(false));
    let input = "Checks were pre-\n, peri- and post-operative.";
    let mut options = Options::default();
    let result = reflow_with_lexicon(input, &options, &empty).unwrap();
    assert_eq!(result.output(), "Checks were pre-, peri- and post-operative.");
    let row = result.audit.iter().find(|row| row.id == "1:16:hyphen").unwrap();
    assert_eq!((row.rule, row.choice), ("H_BEFORE_PUNCT", "retain"));

    options.exclude.push("H_BEFORE_PUNCT".into());
    let result = reflow_with_lexicon(input, &options, &empty).unwrap();
    assert_eq!(result.output(), "Checks were pre- , peri- and post-operative.");
    assert!(result.audit.iter().any(|row| row.rule == "H_NONLEXICAL"));
    assert!(!result.audit.iter().any(|row| row.rule == "J_PUNCT"));

    let brackets = reflow_with_lexicon("She took (\ncare of Roses).", &options, &empty).unwrap();
    assert_eq!(brackets.output(), "She took (care of Roses).");
    assert!(brackets.audit.iter().any(|row| row.rule == "J_PUNCT"));
    assert!(!brackets.audit.iter().any(|row| row.rule == "J_JOHNFLUX"));
}

#[test]
fn list_lines_take_priority_over_layout_hints_and_allow_overrides() {
    let input = "White aster\n  Yellow dahlia\nPink cyclamen";
    let options = Options {
        layout: Layout::Johnflux,
        // Keep all three source lines in one paragraph so the two layout petals can compete.
        exclude: vec!["P_INDENT_CHANGE".into()],
        overrides: vec![("1:11:layout".into(), "keep".into())],
        ..Options::default()
    };
    let result = reflow_with_options(input, &options).unwrap();
    assert_eq!(result.text, ["White aster Yellow dahlia", "Pink cyclamen"]);
    let cues: Vec<_> = result.audit.iter().filter(|row| row.kind == "layout").collect();
    assert_eq!((cues[0].rule, cues[0].choice), ("OVERRIDE", "keep"));
    assert!(cues[0].evidence.starts_with("Override of J_LIST_LINES"));
    assert_eq!((cues[1].rule, cues[1].choice), ("J_LIST_LINES", "split"));
}

#[test]
fn structure_records_only_the_first_matching_line_in_each_paragraph() {
    let input = "A heading introduces the grammar.\n  rule ::= value\n  +---+\n  fragment-";
    let options = Options { repair_unmarked: false, layout: Layout::Ignore, ..Options::default() };
    let result = reflow_with_options(input, &options).unwrap();
    let rows: Vec<_> = result.audit.iter().filter(|row| matches!(row.kind, "structure" | "hyphen")).collect();
    assert_eq!(rows.len(), 2);
    assert_eq!(
        (rows[0].id.as_str(), rows[0].rule, rows[0].context.as_str()),
        ("2:3:structure", "J_STRUCTURE", "rule ::= value")
    );
    assert_eq!((rows[1].id.as_str(), rows[1].rule), ("4:11:hyphen", "H_ORPHAN"));
}

#[test]
fn flowed_wraps_suppress_alto_and_lexical_repairs() {
    let input = "The sun- \nflower bowed.";
    let mut options = Options { flowed: true, alto: vec![(1, "sunflower".into())], ..Options::default() };
    let normal = reflow_with_options(input, &options).unwrap();
    assert_eq!(normal.output(), "The sun- flower bowed.");
    assert!(!normal.audit.iter().any(|row| row.kind == "hyphen" || row.kind == "join"));
    options.delsp = true;
    let delsp = reflow_with_options(input, &options).unwrap();
    assert_eq!(delsp.output(), "The sun-flower bowed.");
    let row = delsp.audit.iter().find(|row| row.kind == "join").unwrap();
    assert_eq!((row.rule, row.choice, row.ambiguous), ("J_FLOWED", "retain", false));
}

#[test]
fn cross_dialect_evidence_does_not_replace_the_primary_spelling_verdict() {
    struct BothDialects;
    impl Lexicon for BothDialects {
        fn lookup(&self, word: &str) -> Option<bool> {
            Some(matches!(word, "colourful" | "colour" | "ful"))
        }

        fn alternate(&self, word: &str) -> Option<bool> {
            Some(matches!(word, "colorful" | "color" | "ful"))
        }

        fn alternate_language(&self) -> Option<&'static str> {
            Some("en_US")
        }
    }

    let input = "A colour-\nful day.";
    let lexicon = BothDialects;
    let mut options = Options::default();
    let result = reflow_with_lexicon(input, &options, &lexicon).unwrap();
    let row = result.audit.iter().find(|row| row.rule == "H_JOIN_ONLY").unwrap();
    assert!(row.evidence.contains("other-dialect(en_US)=FALSE/FALSE/FALSE/TRUE; dialects-disagree"));
    options.exclude.push("H_DIALECTS".into());
    let by_primary = reflow_with_lexicon(input, &options, &lexicon).unwrap();
    assert_eq!(by_primary.text, result.text);
    assert!(!by_primary.audit.iter().any(|row| row.evidence.contains("other-dialect")));
}
