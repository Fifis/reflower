use reflower::{HardWrapOptions, HyphenKind, Options, ParagraphMode, WrappedHyphen, hard_wrap, reflow_with_options};

#[test]
fn audit_filtering_retains_full_counts_and_original_unicode_coordinates() {
    let input = "  Élan\t  ends.  He goes.\n\n  Next paragraph.\nStill here.";
    let options = Options { repair_unmarked: false, ..Options::default() };
    let full = reflow_with_options(input, &options).unwrap();
    let filtered = reflow_with_options(input, &Options { ambiguous_only: true, ..options }).unwrap();

    // The audit counts Unicode characters and original whitespace, including tabs and collapsed spaces.
    assert_eq!(full.text, ["Élan ends.", "He goes.", "", "Next paragraph.", "Still here."]);
    assert_eq!(
        full.audit.iter().map(|row| row.id.as_str()).collect::<Vec<_>>(),
        ["1:14:sentence", "1:24:sentence", "3:3:paragraph", "3:17:layout", "3:17:sentence", "4:11:sentence"]
    );

    // Filtering the audit leaves paragraph reconstruction and the counts for the complete run intact.
    assert_eq!(filtered.text, full.text);
    assert_eq!(filtered.paragraphs, full.paragraphs);
    assert_eq!(filtered.audit, full.audit.into_iter().filter(|row| row.ambiguous).collect::<Vec<_>>());
    assert_eq!(filtered.summary.decisions, full.summary.decisions);
    assert_eq!(filtered.summary.ambiguous, full.summary.ambiguous);
    assert_eq!(filtered.summary.by_kind, full.summary.by_kind);
    assert_eq!(filtered.summary.by_rule, full.summary.by_rule);
}

#[test]
fn literal_review_markers_leave_the_orphan_decision_and_summary_intact() {
    let input = "An orphan-\n\nAnother paragraph.";
    let plain = reflow_with_options(input, &Options::default()).unwrap();
    let options = Options { mark: true, marker: "[?].".into(), ..Options::default() };
    let marked = reflow_with_options(input, &options).unwrap();

    // Paragraphs cannot supply continuations for their predecessors. Marker punctuation is rendered afterwards.
    assert_eq!(marked.text, ["An orphan-[?].", "", "Another paragraph."]);
    assert_eq!(marked.paragraphs, plain.paragraphs);
    assert_eq!(marked.audit, plain.audit);
    assert_eq!(marked.summary.by_rule, plain.summary.by_rule);
    assert_eq!(marked.summary.sentences, plain.summary.sentences);
    assert!(marked.audit.iter().any(|row| row.id == "1:10:hyphen" && row.rule == "H_ORPHAN"));
}

#[test]
fn confirming_an_override_relabels_the_decision_without_changing_the_output() {
    let input = "I met Prof. John C.\nNash. He was driving a Ford model T.\nThat was unexpected.";
    let plain = reflow_with_options(input, &Options::default()).unwrap();
    let id = "2:36:sentence";
    let options = Options { overrides: vec![(id.into(), "split".into())], ..Options::default() };
    let confirmed = reflow_with_options(input, &options).unwrap();
    let row = confirmed.audit.iter().find(|row| row.id == id).unwrap();
    assert_eq!(confirmed.text, plain.text);
    assert_eq!((row.rule, row.choice, row.alternative.as_str()), ("OVERRIDE", "split", "keep"));
    assert!(row.evidence.starts_with("Override of S_INITIAL: split -> split; "));
    assert_eq!(confirmed.summary.by_rule["OVERRIDE"], 1);

    // Typed options still admit duplicate and unknown identifiers, which are validated before the first pass.
    let duplicate = Options { overrides: vec![(id.into(), "keep".into()), (id.into(), "split".into())], ..options };
    assert!(reflow_with_options(input, &duplicate).unwrap_err().contains("Duplicated override IDs"));
    let unknown = Options { overrides: vec![("2:36:word".into(), "keep".into())], ..duplicate };
    assert!(reflow_with_options(input, &unknown).unwrap_err().contains("Unknown decision kind"));
}

#[test]
fn numeric_and_text_settings_that_fit_the_rust_types_still_require_valid_values() {
    for (options, expected) in [
        (Options { marker: "review\nnow".into(), ..Options::default() }, "marker must be a nonempty, single-line"),
        (Options { indent_min: f64::NAN, ..Options::default() }, "indent.min must be a number"),
        (Options { indent_base: Some(-1.0), ..Options::default() }, "indent.base must be a non-negative"),
        (Options { tab_width: 0, ..Options::default() }, "tab.width must be a positive whole number"),
    ] {
        let error = reflow_with_options("Text.", &options).unwrap_err();
        assert!(error.contains(expected), "{error}");
    }
    for (options, expected) in [
        (HardWrapOptions { width: vec![4], indent: 4, ..HardWrapOptions::default() }, "width must contain"),
        (HardWrapOptions { width: vec![], ..HardWrapOptions::default() }, "width must contain"),
        (HardWrapOptions { paragraphs: ParagraphMode::Both, ..HardWrapOptions::default() }, "must be blank or indent"),
        (HardWrapOptions { page_marker: vec![], ..HardWrapOptions::default() }, "must contain at least one line"),
    ] {
        let error = hard_wrap(&["Text.".into()], &options).unwrap_err();
        assert!(error.contains(expected), "{error}");
    }
}

#[test]
fn hard_wrap_remaps_hyphen_coordinates_after_multiline_page_markers() {
    let input = ["Préface.".into(), "".into(), "A well-known fact".into()];
    let options = HardWrapOptions {
        width: vec![8],
        hyphenate: 1.0,
        page_length: 2,
        page_marker: vec!["--- p. %d ---".into(), "".into()],
        ..HardWrapOptions::default()
    };
    let result = hard_wrap(&input, &options).unwrap();

    // Blank paragraph separators occupy page lines. Each inserted marker moves later source positions.
    assert_eq!(result.lines, ["Préface.", "", "--- p. 1 ---", "", "A well-", "known", "--- p. 2 ---", "", "fact"]);
    assert_eq!(result.paragraph_starts, [1, 5]);
    assert_eq!(
        result.hyphens,
        [WrappedHyphen { line: 5, column: 7, word: "well-known".into(), kind: HyphenKind::Compound }]
    );
}
