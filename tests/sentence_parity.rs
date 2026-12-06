use reflower::{Layout, Options, learn_abbreviations, reflow_with_options};

#[test]
fn url_and_doi_protections_fall_back_independently() {
    let input = "See DOI 10.1000/a.b and https://doi.org/10.1000/c.d. Next item.";
    let options = Options { repair_unmarked: false, layout: Layout::Ignore, ..Options::default() };

    // The full URL wins over a DOI-shaped substring. Disabling either protection exposes the matching
    // punctuation to the remaining rules, and the final full stop still ends the sentence in every case.
    for (excluded, expected) in [
        (None, ["S_DOI", "S_DOI", "S_URL_EMAIL", "S_URL_EMAIL", "S_URL_EMAIL"]),
        (Some("S_DOI"), ["S_DECIMAL", "S_EMBEDDED_DOT", "S_URL_EMAIL", "S_URL_EMAIL", "S_URL_EMAIL"]),
        (Some("S_URL_EMAIL"), ["S_DOI", "S_DOI", "S_EMBEDDED_DOT", "S_DOI", "S_DOI"]),
    ] {
        let options = Options { exclude: excluded.into_iter().map(str::to_owned).collect(), ..options.clone() };
        let result = reflow_with_options(input, &options).unwrap();
        assert_eq!(result.text, ["See DOI 10.1000/a.b and https://doi.org/10.1000/c.d.", "Next item."]);
        let internal: Vec<_> = result.audit.iter().filter(|row| row.choice == "keep").map(|row| row.rule).collect();
        assert_eq!(internal, expected);
    }
}

#[test]
fn required_paragraph_ending_uses_the_start_of_an_ellipsis_or_the_last_character() {
    let options = Options {
        repair_unmarked: false,
        layout: Layout::Ignore,
        exclude: vec!["sentences".into()],
        ..Options::default()
    };
    let result = reflow_with_options("Wait . . . .”¹\n\nA thought without final punctuation", &options).unwrap();

    // The compulsory anchor recognises the entire spaced cluster, including its closing quote and
    // superscript. A paragraph without terminal punctuation is anchored to its last character.
    let endings: Vec<_> = result.audit.iter().filter(|row| row.kind == "sentence").collect();
    assert_eq!(endings.len(), 2);
    assert_eq!(endings[0].id, "1:6:sentence");
    assert_eq!(endings[1].id, "3:35:sentence");
    for (ending, evidence) in endings.into_iter().zip(["TRUE", "FALSE"]) {
        assert_eq!(ending.rule, "S_PARAGRAPH_END");
        assert_eq!(ending.evidence, format!("Forced paragraph ending; terminal punctuation={evidence}"));
    }
}

#[test]
fn parentheses_take_precedence_inside_a_grouped_quotation() {
    let options = Options {
        repair_unmarked: false,
        layout: Layout::Ignore,
        group_quotes: true,
        mark: true,
        ..Options::default()
    };
    let result = reflow_with_options("“(Why? Nobody knew.) He left.” She waited.", &options).unwrap();

    // The question mark is enclosed twice. The full stop beside the closing bracket is enclosed only
    // by the quotation, so its suppression supplies the review marker and leaves the rest of the text intact.
    assert_eq!(result.text, ["“(Why? Nobody knew.)!CHECK! He left.”", "She waited."]);
    for (row, (rule, choice, suffix)) in result.audit.iter().zip([
        ("S_PARENTHETICAL", "keep", "; inside-brackets"),
        ("S_QUOTE_GROUP", "keep", "; inside-quote"),
        ("S_CLOSING_MARK", "split", "new.physical=FALSE"),
        ("S_PARAGRAPH_END", "split", "terminal punctuation=TRUE"),
    ]) {
        assert_eq!((row.rule, row.choice), (rule, choice));
        assert!(row.evidence.ends_with(suffix), "{}", row.evidence);
    }
    assert_eq!(result.audit.len(), 4);
}

#[test]
fn scientific_abbreviations_keep_their_source_positions_across_wraps() {
    let input = "Compare E. coli, H. sapiens and the plant on p. 10, identified n.\nsp.\nin the field.";
    let options = Options { repair_unmarked: false, layout: Layout::Ignore, ..Options::default() };
    let result = reflow_with_options(input, &options).unwrap();
    assert_eq!(result.text, [input.replace('\n', " ")]);

    // Both periods of the taxonomic formula are protected, even across physical lines.
    // The initials of the other species and the page reference retain their own rule.
    let actual: Vec<_> = result.audit.iter().map(|row| (row.id.as_str(), row.rule, row.choice)).collect();
    assert_eq!(
        actual,
        [
            ("1:10:sentence", "S_INITIAL", "keep"),
            ("1:19:sentence", "S_INITIAL", "keep"),
            ("1:47:sentence", "S_REFERENCE", "keep"),
            ("1:65:sentence", "S_SCIENTIFIC_ABBREVIATION", "keep"),
            ("2:3:sentence", "S_SCIENTIFIC_ABBREVIATION", "keep"),
            ("3:13:sentence", "S_PARAGRAPH_END", "split"),
        ]
    );
}

#[test]
fn learners_suggest_abbreviations_and_editable_classes_control_reflow() {
    let samples =
        ["The widget uses abbrev. notation.", "Another abbrev. example follows.", "A final abbrev. token appears."];
    let suggestions = learn_abbreviations(&samples, 3.0, 0.8).unwrap();
    assert_eq!(suggestions.len(), 1);
    let suggestion = &suggestions[0];
    assert_eq!((suggestion.form.as_str(), suggestion.count, suggestion.total, suggestion.ratio), ("abbrev", 3, 3, 1.0));

    // A caller can assign a reviewed form to a reference class. Before that edit, the
    // same period is treated like any other prospective sentence boundary before a numeral.
    let input = "See Prop. 3. It follows.";
    let mut options = Options { repair_unmarked: false, layout: Layout::Ignore, ..Options::default() };
    let ordinary = reflow_with_options(input, &options).unwrap();
    options.abbreviations.reference.push("prop".into());
    let edited = reflow_with_options(input, &options).unwrap();
    assert_eq!(ordinary.text, ["See Prop.", "3.", "It follows."]);
    assert_eq!(edited.text, ["See Prop. 3.", "It follows."]);
    assert_eq!((ordinary.audit[0].rule, ordinary.audit[0].choice), ("S_NEXT_NUMBER", "split"));
    assert_eq!(
        (edited.audit[0].id.as_str(), edited.audit[0].rule, edited.audit[0].choice),
        ("1:9:sentence", "S_REFERENCE", "keep")
    );
}
