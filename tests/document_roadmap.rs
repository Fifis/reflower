use reflower::{Options, ReflowResult, WordList, reflow_with_lexicon};

fn apply(input: &str, rules: &[&str]) -> ReflowResult {
    let options = Options { include: rules.iter().map(|name| (*name).into()).collect(), ..Options::default() };
    let lexicon = WordList::new(["modern", "lilies"], true, Some(false));
    reflow_with_lexicon(input, &options, &lexicon).unwrap()
}

#[test]
fn ocr_confusions_report_original_unicode_coordinates_and_preserve_the_words() {
    let text = "Éva saw rnodern 1ilies in box 20l.";
    let result = apply(text, &["O_CONFUSION"]);
    assert_eq!(result.output(), text);
    let notices: Vec<_> = result.audit.iter().filter(|row| row.rule == "O_CONFUSION").collect();
    assert_eq!(notices.iter().map(|row| row.column).collect::<Vec<_>>(), [9, 17, 33]);
    for (row, corrected) in notices.iter().zip(["modern", "lilies", "201"]) {
        assert!(row.ambiguous && row.evidence.ends_with(corrected));
        assert_eq!((row.kind, row.choice), ("ocr", "keep"));
    }
    assert!(!apply(text, &[]).audit.iter().any(|row| row.kind == "ocr"));
}

#[test]
fn infers_standalone_headings_and_missing_terminal_boundaries() {
    let text = "The Garden Survey\nWe watered the roses\nShe counted the lilies.";
    let result = apply(text, &["P_HEADING", "S_MISSING_TERMINAL"]);
    assert_eq!(result.output(), "The Garden Survey\n\nWe watered the roses\nShe counted the lilies.");
    assert!(result.audit.iter().any(|row| row.rule == "P_HEADING" && row.id == "2:1:paragraph"));
    assert!(result.audit.iter().any(|row| row.rule == "S_MISSING_TERMINAL" && row.id == "2:20:sentence"));

    let continued = "We watered the roses and\nthen counted the lilies.";
    assert_eq!(apply(continued, &["S_MISSING_TERMINAL"]).output(), "We watered the roses and then counted the lilies.");

    let continued = "We watered the roses until\nThe gardener had arrived.";
    assert_eq!(
        apply(continued, &["S_MISSING_TERMINAL"]).output(),
        "We watered the roses until The gardener had arrived."
    );
}

#[test]
fn suppresses_a_false_stop_and_recovers_repeated_form_feed_headers() {
    let source = "THE GARDEN 1\nThe. Garden looked lovely.\n\x0c\nTHE GARDEN 2\nWe counted the tulips.";
    let rules = ["S_OCR_STOP", "O_PAGE_HEAD"];
    let result = apply(source, &rules);
    assert_eq!(result.output(), "The. Garden looked lovely.\n\nWe counted the tulips.");
    assert!(result.audit.iter().any(|row| row.rule == "S_OCR_STOP" && row.id == "2:4:sentence"));
    let page_heads: Vec<_> = result.audit.iter().filter(|row| row.rule == "O_PAGE_HEAD").map(|row| row.line).collect();
    assert_eq!(page_heads, [1, 4]);

    // The audit can keep a detected banner without changing the saved source or the other page's decision.
    let options = Options {
        include: rules.into_iter().map(str::to_owned).collect(),
        overrides: vec![("4:1:noise".into(), "keep".into())],
        ..Options::default()
    };
    let lexicon = WordList::new([] as [&str; 0], true, Some(false));
    let result = reflow_with_lexicon(source, &options, &lexicon).unwrap();
    assert!(result.output().contains("THE GARDEN 2"));
    assert!(result.audit.iter().any(|row| row.id == "4:1:noise" && row.rule == "OVERRIDE"));
}

#[test]
fn protects_aligned_column_rows_as_literal_input() {
    let cols = "the red rose    lily buds grew\nold red rose    white buds grew\nnew red rose    fresh blooms grew";
    let text = format!("A note follows.\n{cols}\nThe gardener wrote another note.");
    let result = apply(&text, &["O_COLUMN_LAYOUT"]);
    assert_eq!(result.output(), text);
    assert!(result.audit.iter().any(|row| row.rule == "O_COLUMN_LAYOUT" && row.line == 2 && row.ambiguous));
    assert!(
        !apply("Just one line    with two halves", &["O_COLUMN_LAYOUT"])
            .audit
            .iter()
            .any(|row| row.rule == "O_COLUMN_LAYOUT")
    );
}

#[test]
fn front_matter_fences_tables_and_display_maths_keep_their_source_layout() {
    let text = concat!(
        "---\ntitle: A Rose\n---\n\n",
        "```tex\n    a   b\n\n    c   d\n```\n",
        "Heading | Value\n--- | :---:\nRose |  3.14\n\n",
        "+---+---+\n| a | b |\n+---+---+\n",
        "\\[\n  a   =  2.3\n\\]\nThe roses bloomed."
    );
    let result = apply(text, &["F_LITERAL_BLOCK"]);
    assert_eq!(result.output(), text);
    assert_eq!(result.audit.iter().filter(|row| row.rule == "F_LITERAL_BLOCK").count(), 5);
    let options = Options { extended: true, exclude: vec!["P_PROTECTED_BLOCK".into()], ..Options::default() };
    let lexicon = WordList::new([] as [&str; 0], true, Some(false));
    let result = reflow_with_lexicon(text, &options, &lexicon).unwrap();
    assert!(!result.audit.iter().any(|row| row.kind == "literal"));
}

#[test]
fn inline_maths_and_tex_commands_control_sentence_boundaries_without_rewriting() {
    let text =
        r"We used NASA\@. then continued. See Fig.\ 2 for the detail. The formula $x! y?$ stays in place. Next line.";
    let result = apply(text, &["S_FORMAT_MATH", "S_TEX_STOP", "S_TEX_SPACE"]);
    assert_eq!(
        result.text,
        [
            r"We used NASA\@.",
            "then continued.",
            r"See Fig.\ 2 for the detail.",
            "The formula $x! y?$ stays in place.",
            "Next line."
        ]
    );
    for name in ["S_FORMAT_MATH", "S_TEX_STOP", "S_TEX_SPACE"] {
        assert!(result.audit.iter().any(|row| row.rule == name));
    }
    let price = apply("It cost $5 plus postage. $10 was the total.", &["S_FORMAT_MATH"]);
    assert!(!price.audit.iter().any(|row| row.rule == "S_FORMAT_MATH"));
}
