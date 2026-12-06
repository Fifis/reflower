use reflower::{Layout, Options, reflow_with_options};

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
