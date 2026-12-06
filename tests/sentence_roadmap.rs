use reflower::{Layout, Options, reflow_with_options};

fn extended() -> Options {
    Options { extended: true, repair_unmarked: false, layout: Layout::Ignore, ..Options::default() }
}

#[test]
fn preserves_lettered_roman_and_nested_labels_while_reflowing_their_items() {
    let input = "(a) set the margin\n(iv) preserve the boundary\n1.2(a) Close the book. Proceed.";
    let result = reflow_with_options(input, &extended()).unwrap();
    assert_eq!(result.text, ["(a) set the margin", "(iv) preserve the boundary", "1.2(a) Close the book.", "Proceed."]);
    assert!(
        result.audit.iter().any(|row| row.rule == "S_LIST_MARKER" && row.id == "2:1:sentence" && row.choice == "split")
    );
    assert!(
        result.audit.iter().any(|row| row.rule == "S_LIST_MARKER" && row.id == "3:2:sentence" && row.choice == "keep")
    );

    // A dotted letter can be an initial, whilst consecutive outline labels are substantial evidence of a list.
    let input = "A. B. Smith wrote. The article ends.\n\nA. Inspect the book\nB. Close the book";
    let result = reflow_with_options(input, &extended()).unwrap();
    assert_eq!(
        result.text,
        ["A. B. Smith wrote.", "The article ends.", "", "A. Inspect the book", "B. Close the book"]
    );
    assert!(!result.audit.iter().any(|row| row.line == 1 && row.rule == "S_LIST_MARKER"));
    assert!(result.audit.iter().any(|row| row.line == 4 && row.rule == "S_LIST_MARKER" && row.choice == "split"));
}

#[test]
fn recognises_bibliographic_entries_with_or_without_a_reference_heading() {
    let input = concat!(
        "References\n\n[1] A. Brown. Calculus. Kew Press.\n",
        "[2] P. Singh. Geometry.\nSecond revised edition.",
    );
    let result = reflow_with_options(input, &extended()).unwrap();
    assert_eq!(
        result.text,
        ["References", "", "[1] A. Brown. Calculus. Kew Press.", "[2] P. Singh. Geometry. Second revised edition."]
    );
    assert!(
        result
            .audit
            .iter()
            .any(|row| row.rule == "S_BIBLIOGRAPHY" && row.id == "4:1:sentence" && row.choice == "split")
    );
    assert!(result.audit.iter().any(|row| row.rule == "S_BIBLIOGRAPHY" && row.line == 3 && row.choice == "keep"));

    let input = "Brown, A. L. (2022). First book. Kew Press.\nSingh, P. (2024). Second book. Kew Press.";
    let result = reflow_with_options(input, &extended()).unwrap();
    assert_eq!(
        result.text,
        ["Brown, A. L. (2022). First book. Kew Press.", "Singh, P. (2024). Second book. Kew Press."]
    );
    assert!(result.audit.iter().any(|row| row.rule == "S_BIBLIOGRAPHY" && row.line == 2 && row.choice == "split"));

    let input = "Brown, A. L.\n(2022). First book. Kew Press.\nSingh, P. (2024). Second book. Kew Press.";
    let result = reflow_with_options(input, &extended()).unwrap();
    assert_eq!(
        result.text,
        ["Brown, A. L. (2022). First book. Kew Press.", "Singh, P. (2024). Second book. Kew Press."]
    );
}

#[test]
fn proper_name_evidence_can_outrank_a_learned_starter_without_suppressing_real_sentences() {
    let input = "St. Petersburg welcomed us. We read the Washington, D.C. Police report. Then the police confirmed it.";
    let result = reflow_with_options(input, &extended()).unwrap();
    assert_eq!(
        result.text,
        ["St. Petersburg welcomed us.", "We read the Washington, D.C. Police report.", "Then the police confirmed it."]
    );
    assert_eq!(result.audit.iter().filter(|row| row.rule == "S_PROPER_NAME" && row.choice == "keep").count(), 2);

    let input = "The walker reached Main St. Then the walker stopped.";
    let result = reflow_with_options(input, &extended()).unwrap();
    assert_eq!(result.text, ["The walker reached Main St.", "Then the walker stopped."]);
    assert!(!result.audit.iter().any(|row| row.rule == "S_PROPER_NAME"));
}

#[test]
fn technical_punctuation_keeps_dates_measurements_clocks_and_equations_together() {
    let input = concat!(
        "Meet on 14. 3. 2025. The price was 1. 234,50 EUR. Use x = A. B + C. Results follow.\n\n",
        "Add 5 kg.\nof grain. Use 12. March 2025. At 9.30 a.m. UTC, call.",
    );
    let result = reflow_with_options(input, &extended()).unwrap();
    assert_eq!(
        result.text,
        [
            "Meet on 14. 3. 2025.",
            "The price was 1. 234,50 EUR.",
            "Use x = A. B + C.",
            "Results follow.",
            "",
            "Add 5 kg. of grain.",
            "Use 12. March 2025.",
            "At 9.30 a.m. UTC, call."
        ]
    );
    assert_eq!(result.audit.iter().filter(|row| row.rule == "S_TECHNICAL" && row.choice == "keep").count(), 9);

    let options = Options { exclude: vec!["S_TECHNICAL".into()], ..extended() };
    let result = reflow_with_options(input, &options).unwrap();
    assert!(!result.audit.iter().any(|row| row.rule == "S_TECHNICAL"));
    assert!(result.text.contains(&"Add 5 kg.".into()));

    let result = reflow_with_options("Add 1 kg. 600 g. Then stir.", &extended()).unwrap();
    assert_eq!(result.text, ["Add 1 kg. 600 g.", "Then stir."]);
    assert!(
        result.audit.iter().any(|row| row.rule == "S_TECHNICAL" && row.id == "1:9:sentence" && row.choice == "keep")
    );
}
