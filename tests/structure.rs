use reflower::{
    Abbreviations, AuditRow, HardWrapOptions, Options, ParagraphMode, ReflowResult, WordList, all_rules, hard_wrap,
    reflow_with_lexicon, reflow_with_options, wrap_profile,
};

fn run(input: &str, options: &Options) -> ReflowResult {
    reflow_with_options(input, options).unwrap()
}

fn decision<'a>(result: &'a ReflowResult, id: &str) -> &'a AuditRow {
    result.audit.iter().find(|row| row.id == id).unwrap_or_else(|| panic!("missing decision {id}"))
}

fn lines(input: &str) -> Vec<String> {
    input.split('\n').map(str::to_owned).collect()
}

// Adapted from the R tests for the sender's format=flowed line and paragraph boundaries.
#[test]
fn structural_petals_have_the_original_presets() {
    let catalogue = all_rules();
    let rule = |id| catalogue.iter().find(|r| r.id == id).unwrap();
    for id in ["P_SIGNATURE", "P_QUOTE_DEPTH", "P_FLOWED", "J_FLOWED"] {
        assert_eq!(rule(id).policy, "flowed");
        assert!(!rule(id).default);
    }
    assert!(rule("P_INDENT_CHANGE").default);
    assert_eq!(rule("P_HANGING").policy, "indent or both paragraphs");
    assert!(!rule("P_HANGING").default);
    assert_eq!(rule("P_PREFIX").policy, "prefix");
    assert!(!rule("P_PREFIX").default);
}

#[test]
fn fixed_flowed_lines_create_audited_paragraphs_and_accept_overrides() {
    let source = "This paragraph is \nflowed across lines.\nA fixed sentence.\nAnother fixed sentence.";
    let plain = "This paragraph is flowed across lines.\nA fixed sentence.\nAnother fixed sentence.";
    let options = Options { flowed: true, ..Options::default() };
    let result = run(source, &options);
    assert_eq!(
        result.output(),
        "This paragraph is flowed across lines.\n\nA fixed sentence.\n\nAnother fixed sentence."
    );
    let row = decision(&result, "3:1:paragraph");
    assert_eq!((row.rule, row.choice, row.ambiguous), ("P_FLOWED", "split", false));
    assert!(row.evidence.contains("previous line fixed"));
    assert_eq!(run(source, &Options::default()).output(), plain);

    // The following fixed boundary keeps its original source ID when an earlier one is overridden.
    let options = Options { overrides: vec![("3:1:paragraph".into(), "keep".into())], ..options };
    let result = run(source, &options);
    assert_eq!(result.output(), "This paragraph is flowed across lines.\nA fixed sentence.\n\nAnother fixed sentence.");
    assert_eq!(decision(&result, "3:1:paragraph").paragraph, 1);
    assert_eq!(decision(&result, "4:1:paragraph").paragraph, 2);
}

#[test]
fn flowed_soft_breaks_use_sender_spacing_before_word_repairs() {
    let options = Options { flowed: true, ..Options::default() };
    let result = run("A well- \nknown fact.", &options);
    assert_eq!(result.text, ["A well- known fact."]);
    assert!(!result.audit.iter().any(|row| row.kind == "hyphen"));

    let source = "They will set \ntle disputes.";
    let dictionary = WordList::new(["settle"], true, Some(false));
    let plain = reflow_with_lexicon(source, &Options::default(), &dictionary).unwrap();
    assert_eq!(plain.text, ["They will settle disputes."]);
    let flowed = reflow_with_lexicon(source, &options, &dictionary).unwrap();
    assert_eq!(flowed.text, ["They will set tle disputes."]);
}

#[test]
fn flowed_quote_depth_uses_original_columns_and_restores_the_marks() {
    let input = "> Quoted text that \n> flows on.\n>> Deeper quote.\nReply text.";
    let options = Options { flowed: true, ..Options::default() };
    let result = run(input, &options);
    assert_eq!(result.output(), "> Quoted text that flows on.\n\n>> Deeper quote.\n\nReply text.");
    assert_eq!(result.input, lines(input));
    let depth = decision(&result, "3:4:paragraph");
    assert_eq!(depth.rule, "P_QUOTE_DEPTH");
    assert!(depth.evidence.contains("quote depth previous=1, current=2"));
    assert_eq!(decision(&result, "4:1:paragraph").rule, "P_QUOTE_DEPTH");
    assert_eq!(
        run("> Quoted and flowed \nUnquoted reply.", &options).output(),
        "> Quoted and flowed\n\nUnquoted reply."
    );
}

#[test]
fn flowed_signature_space_stuffing_and_delsp_survive_the_pipeline() {
    let options = Options { flowed: true, ..Options::default() };
    let result = run("Thanks for the note.\n-- \nRose Gardener\nKew", &options);
    assert_eq!(result.output(), "Thanks for the note.\n\n-- \n\nRose Gardener\n\nKew");
    for id in ["2:1:paragraph", "3:1:paragraph"] {
        assert_eq!(decision(&result, id).rule, "P_SIGNATURE");
    }
    assert_eq!(run(" From here on \nit flows.", &options).text, ["From here on it flows."]);
    let source = "Lorem ipsum dolor si \nt amet.";
    assert_eq!(run(source, &options).text, ["Lorem ipsum dolor si t amet."]);
    let result = run(source, &Options { delsp: true, ..options });
    assert_eq!(result.text, ["Lorem ipsum dolor sit amet."]);
    let row = decision(&result, "1:20:join");
    assert_eq!((row.rule, row.choice, row.ambiguous), ("J_FLOWED", "retain", false));
}

#[test]
fn incompatible_prefix_and_flowed_settings_are_rejected() {
    let options = Options { flowed: true, prefix: Some("> ".into()), ..Options::default() };
    assert!(reflow_with_options("Text.", &options).unwrap_err().contains("Use either prefix or flowed"));
    let options = Options { delsp: true, ..Options::default() };
    assert!(reflow_with_options("Text.", &options).unwrap_err().contains("delsp applies only to format=flowed text"));
    let options = Options { prefix: Some(String::new()), ..Options::default() };
    assert!(reflow_with_options("Text.", &options).unwrap_err().contains("prefix must be"));
}

// Adapted from the R paragraph tests. Check both the reconstructed text and the reason recorded for a split.
#[test]
fn indentation_drift_can_be_excluded_or_overridden() {
    let source = concat!(
        "The roses spoke at length\nabout the weather and the bees.\n",
        "    The tulips quoted a poem\n    about spring.",
    );
    let split = "The roses spoke at length about the weather and the bees.\n\nThe tulips quoted a poem about spring.";
    let one_paragraph = split.replace("\n\n", "\n");
    let options = Options { repair_unmarked: false, ..Options::default() };
    let result = run(source, &options);
    assert_eq!(result.output(), split);
    let row = decision(&result, "3:5:paragraph");
    assert_eq!((row.rule, row.choice, row.ambiguous), ("P_INDENT_CHANGE", "split", true));
    let excluded = Options { exclude: vec!["P_INDENT_CHANGE".into()], ..options.clone() };
    assert_eq!(run(source, &excluded).output(), one_paragraph);
    let overridden = Options { overrides: vec![("3:5:paragraph".into(), "keep".into())], ..options };
    assert_eq!(run(source, &overridden).output(), one_paragraph);
}

#[test]
fn first_line_indents_and_small_margin_changes_are_ignored() {
    let options = Options { repair_unmarked: false, ..Options::default() };
    for (source, expected) in [
        (
            "    The roses spoke at length\nabout the weather.\nThe bees agreed.",
            "The roses spoke at length about the weather.\nThe bees agreed.",
        ),
        (
            "Rose: a flower with\n    thorns and scent,\n    and a long history.",
            "Rose: a flower with thorns and scent, and a long history.",
        ),
        ("Line one is here\nand continues\n slightly offset.", "Line one is here and continues slightly offset."),
    ] {
        assert_eq!(run(source, &options).output(), expected);
    }
}

#[test]
fn hanging_indentation_starts_each_entry_at_the_baseline() {
    let source = concat!(
        "Rose, a flower with\n    thorns and scent.\n",
        "Tulip, a flower with\n    cups and bulbs.\n    It blooms early.",
    );
    let options = Options { paragraphs: ParagraphMode::Indent, repair_unmarked: false, ..Options::default() };
    let result = run(source, &options);
    assert_eq!(
        result.output(),
        "Rose, a flower with thorns and scent.\n\nTulip, a flower with cups and bulbs.\nIt blooms early."
    );
    let row = decision(&result, "3:1:paragraph");
    assert_eq!((row.rule, row.choice), ("P_HANGING", "split"));
    assert!(row.evidence.contains("hanging-indent layout"));
    let excluded = Options { exclude: vec!["P_HANGING".into()], ..options };
    assert_eq!(
        run(source, &excluded).output(),
        "Rose, a flower with thorns and scent.\n\nTulip, a flower with cups and bulbs.\n\nIt blooms early."
    );
}

#[test]
fn literal_prefixes_create_boundaries_and_keep_original_audit_positions() {
    let source = "> This is quoted\n> text. It ends.\n>\n> Second quote.\nMy reply\nfollows here.";
    let options = Options { prefix: Some("> ".into()), repair_unmarked: false, ..Options::default() };
    let result = run(source, &options);
    assert_eq!(result.output(), "> This is quoted text.\n> It ends.\n\n> Second quote.\n\nMy reply follows here.");
    let row = decision(&result, "5:1:paragraph");
    assert_eq!((row.rule, row.choice), ("P_PREFIX", "split"));
    assert!(row.evidence.contains("prefixed previous=TRUE; prefixed current=FALSE"));
    assert_eq!(decision(&result, "2:7:sentence").column, 7);
    assert_eq!(result.input, lines(source));

    let source = "> Quoted line\n> continues.\nReply starts\nhere.";
    assert_eq!(run(source, &options).output(), "> Quoted line continues.\n\nReply starts here.");
    let excluded = Options { exclude: vec!["P_PREFIX".into(), "P_INDENT_CHANGE".into()], ..options };
    assert_eq!(run(source, &excluded).output(), "> Quoted line continues.\n> Reply starts here.");

    let comment = Options { prefix: Some("# ".into()), ..Options::default() };
    assert_eq!(run("  # Comment that\n  # continues.", &comment).text, ["# Comment that continues."]);
}

// Fixture generation and descriptive profiling use the same physical-line order as the full reflow path.
#[test]
fn hard_wrap_and_reflow_round_trip_complete_sentences() {
    let gold = lines("The rose took the chair.\nThe iris raised a point of order.\n\nThe daisy started afresh.");
    let wrap = hard_wrap(&gold, &HardWrapOptions { width: vec![24], ..HardWrapOptions::default() }).unwrap();
    let options = Options { repair_unmarked: false, ..Options::default() };
    assert_eq!(run(&wrap.lines.join("\n"), &options).text, gold);

    let paged = HardWrapOptions { width: vec![2], page_length: 1, ..HardWrapOptions::default() };
    assert_eq!(hard_wrap(&lines("aa bb"), &paged).unwrap().lines, ["aa", "\x0c", "bb", "\x0c"]);
    assert!(hard_wrap(&[], &HardWrapOptions::default()).unwrap().lines.is_empty());
}

#[test]
fn detailed_results_include_the_original_wrap_profile() {
    let result = run("ab  \r\ncd\r\n\x0c\r\nef", &Options::default());
    let profile = wrap_profile(&result.input);
    assert_eq!(result.wrap_profile, profile);
    assert_eq!(profile.lines, 4);
    assert_eq!(profile.paragraph_end_lines, [2, 4]);
    assert_eq!(profile.widths, [2]);
    assert_eq!(wrap_profile(&[]).width_quantiles, [None; 7]);
}

#[test]
fn ambiguity_warnings_preserve_the_output_and_the_audit() {
    let source = "I met Prof. John C.\nNash. He was driving a Ford model T.\nThat was unexpected.";
    let abbreviations = Abbreviations {
        title: vec!["prof".into(), "dr".into()],
        reference: vec!["fig".into()],
        connective: vec!["etc".into()],
        flexible: vec!["jan".into()],
    };
    let options = Options { abbreviations, ..Options::default() };
    let quiet = run(source, &options);
    let loud = run(source, &Options { warn: true, ..options });
    assert!(quiet.warnings.is_empty());
    assert_eq!(loud.warnings.len(), 1);
    assert!(loud.warnings[0].contains("made 5 ambiguous decisions"), "{:?}", loud.warnings);
    assert!(loud.warnings[0].contains("S_INITIAL: 2"), "{:?}", loud.warnings);
    assert_eq!(loud.text, quiet.text);
    assert_eq!(loud.audit, quiet.audit);

    let options = Options { warn: true, ..Options::default() };
    assert!(run("Dr. Smith left.", &options).warnings[0].contains("made 1 ambiguous decision (S_TITLE: 1)"));
    assert!(run("Plain text here.", &options).warnings.is_empty());
}

// Each output line names the one-based source line on which it begins, so that the browser can scroll the input and
// the output in step: a sentence by its first character, an inserted empty line by the line after the paragraph, and
// a literal block line for line.
#[test]
fn every_output_line_names_the_source_line_on_which_it_begins() {
    let cases: [(&str, &[usize]); 3] = [
        // «Four» begins in the middle of line 2; the empty line between the paragraphs is the source's line 4.
        ("One two\nthree. Four\nfive.\n\nSix seven.\n", &[1, 2, 4, 5]),
        // A fenced block keeps its lines and their blank line; the sentence «End.» begins on line 11.
        (
            "Intro text\nhere.\n\n```\ncode a\n\ncode b\n```\n\nMore text\nfollows. End.\n",
            &[1, 3, 4, 5, 6, 7, 8, 9, 10, 11],
        ),
        // A word divided across lines 1 and 2 begins on line 1; a paragraph after two empty lines points to line 6.
        ("A pro-\nblem was\nfound. It was\n\n\nsolved.\n", &[1, 3, 4, 6]),
    ];
    for (input, expected) in cases {
        let result = run(input, &Options::default());
        assert_eq!(result.source_lines.len(), result.text.len(), "{input:?}: one source line per output line");
        assert_eq!(result.source_lines, expected, "{input:?} → {:?}", result.text);
    }
}

/// Book flow writes each paragraph's sentences on one line, separated by one space or, with `double_space`, two, and
/// paragraphs on consecutive lines; the decisions, the sentence count, and protected literal blocks are unchanged.
#[test]
fn book_flow_joins_sentences_and_keeps_paragraph_lines() {
    let source = "The iris bloomed. The rose wilted.\nIt rained.\n\nA new bed. It grew.";
    let lines = run(source, &Options::default());
    assert_eq!(lines.text, ["The iris bloomed.", "The rose wilted.", "It rained.", "", "A new bed.", "It grew."]);
    let book = run(source, &Options { book: true, ..Options::default() });
    assert_eq!(book.text, ["The iris bloomed. The rose wilted. It rained.", "A new bed. It grew."]);
    assert_eq!(book.source_lines, [1, 4]);
    assert_eq!(book.summary.sentences, lines.summary.sentences);
    let ids = |result: &ReflowResult| result.audit.iter().map(|row| row.id.clone()).collect::<Vec<_>>();
    assert_eq!(ids(&book), ids(&lines));
    let double = run(source, &Options { book: true, double_space: true, ..Options::default() });
    assert_eq!(double.text, ["The iris bloomed.  The rose wilted.  It rained.", "A new bed.  It grew."]);
    // Double spacing alone changes nothing: it applies only to book flow.
    assert_eq!(run(source, &Options { double_space: true, ..Options::default() }).text, lines.text);
    // A fenced block keeps its lines and the source's blank lines around it.
    let fenced = "One. Two.\n\n```\na\nb\n```\n\nThree. Four.";
    let result = run(fenced, &Options { book: true, extended: true, ..Options::default() });
    assert_eq!(result.text, ["One. Two.", "", "```", "a", "b", "```", "", "Three. Four."]);
}
