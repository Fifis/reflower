use reflower::{FmtMargins, Layout, Options, ReflowOutput, WordList, reflow_result, reflow_result_with_lexicon};

#[test]
fn both_rust_result_forms_retain_the_audit_and_accept_its_ids() {
    let input = "The iris waited. Another rose bloomed.";
    let options = Options::default();
    let compact = reflow_result(input, &options, false).unwrap();
    let detailed = reflow_result(input, &options, true).unwrap();
    assert!(matches!(compact, ReflowOutput::Plain { .. }));
    assert!(matches!(detailed, ReflowOutput::Detailed(_)));
    assert_eq!(
        (compact.text(), compact.audit(), compact.warnings()),
        (detailed.text(), detailed.audit(), detailed.warnings())
    );

    // Resolve a decision from the compact result through the same source-addressed override API.
    let id = compact.audit().iter().find(|row| row.rule == "S_DEFAULT").unwrap().id.clone();
    let options = Options { overrides: vec![(id, "keep".into())], ..options };
    let dictionary = WordList::new(["iris", "rose"], true, Some(false));
    let overridden = reflow_result_with_lexicon(input, &options, &dictionary, false).unwrap();
    assert_eq!(overridden.text(), [input]);
    assert_eq!(overridden.audit()[0].rule, "OVERRIDE");
}

#[test]
fn fmt_margins_record_distinct_uniform_crown_and_tagged_boundaries() {
    let input = "First roses\n second roses\n second bloom\nThird roses\nFourth roses\n Fifth roses";
    let options = |mode| Options { fmt_margins: mode, layout: Layout::Ignore, ..Options::default() };
    let boundaries = |mode| {
        let result = reflow_result(input, &options(mode), true).unwrap();
        result.audit().iter().filter(|row| row.rule == "P_INDENT_CHANGE").map(|row| row.line).collect::<Vec<_>>()
    };
    assert_eq!(boundaries(FmtMargins::Uniform), [2, 4, 6]);
    assert_eq!(boundaries(FmtMargins::Crown), [4, 6]);
    assert_eq!(boundaries(FmtMargins::Tagged), [4, 5]);
    assert!(boundaries(FmtMargins::Legacy).is_empty());

    // Blank lines are still structural, while selected margin boundaries can be overridden.
    let input = "Roses bloom.\n\n  Tulips follow.\nDaisies follow.";
    let mut options = options(FmtMargins::Uniform);
    options.overrides.push(("4:1:paragraph".into(), "keep".into()));
    let result = reflow_result(input, &options, false).unwrap();
    assert!(result.audit().iter().any(|row| row.rule == "P_BLANK" && row.line == 3));
    assert!(result.audit().iter().any(|row| row.rule == "OVERRIDE" && row.evidence.contains("fmt margin=Uniform")));
    assert_eq!(result.text(), ["Roses bloom.", "", "Tulips follow.", "Daisies follow."]);
}
