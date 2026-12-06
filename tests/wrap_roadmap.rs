use reflower::{Layout, Options, ReflowResult, WordList, reflow_with_lexicon};

fn run(input: &str, max_empty_lines: usize, words: &[&str]) -> ReflowResult {
    let options = Options { extended: true, max_empty_lines, layout: Layout::Ignore, ..Options::default() };
    reflow_with_lexicon(input, &options, &WordList::new(words, true, Some(false))).unwrap()
}

#[test]
fn repairs_all_wraps_in_a_recognised_word_and_bounds_empty_gaps() {
    let input = "An inter-\n\nna-\n\ntional guest.\n\nAnother paragraph.";
    let strict = run(input, 0, &["international"]);
    assert_eq!(strict.summary.paragraphs, 4);
    assert!(strict.audit.iter().all(|row| row.rule != "H_MULTILINE"));

    // Both one-line gaps can be crossed, and the unrelated blank separator remains a paragraph break.
    let repaired = run(input, 1, &["international"]);
    assert_eq!(repaired.output(), "An international guest.\n\nAnother paragraph.");
    let decisions: Vec<_> = repaired.audit.iter().filter(|row| row.rule == "H_MULTILINE").collect();
    assert_eq!(decisions.iter().map(|row| row.id.as_str()).collect::<Vec<_>>(), ["1:9:hyphen", "3:3:hyphen"]);
    assert!(decisions.iter().all(|row| row.choice == "drop" && row.evidence.contains("empty lines=1")));

    let crossed = run("An inter-\n\n\nnational guest.", 2, &["international"]);
    assert_eq!(crossed.output(), "An international guest.");
    let stopped = run("An inter-\n\n\nnational guest.", 1, &["international"]);
    assert_eq!(stopped.summary.paragraphs, 2);
}

#[test]
fn preserves_supported_compound_hyphens_and_removes_discretionary_marks() {
    let result = run("The well-\nstock-\ned garden bloomed.", 0, &["well-stocked", "well", "stocked"]);
    assert_eq!(result.output(), "The well-stocked garden bloomed.");
    let choices: Vec<_> = result.audit.iter().filter(|row| row.rule == "H_MULTILINE").map(|row| row.choice).collect();
    assert_eq!(choices, ["retain", "drop"]);

    let result = run("An inter\u{ad}\nna\u{ad}\ntional guest.", 0, &[]);
    assert_eq!(result.output(), "An international guest.");
    assert_eq!(result.audit.iter().filter(|row| row.rule == "H_MULTILINE" && !row.ambiguous).count(), 2);
}

#[test]
fn unmarked_repairs_need_a_known_whole_and_a_rejected_fragment() {
    let result = run("An inter\nna\ntional guest.", 0, &["international"]);
    assert_eq!(result.output(), "An international guest.");
    assert_eq!(result.audit.iter().filter(|row| row.rule == "J_MULTILINE").count(), 2);

    let result = run("The some\ntime\nthing went wrong.", 0, &["some", "time", "thing", "sometimething"]);
    assert_eq!(result.paragraphs, ["The some time thing went wrong."]);
    assert!(result.audit.iter().all(|row| row.rule != "J_MULTILINE"));
}

#[test]
fn repairs_numeric_wraps_with_visible_structure() {
    for (input, expected) in [
        ("The value is 3.\n14159.", "The value is 3.14159."),
        ("The value is 3.14\n159 cm.", "The value is 3.14159 cm."),
        ("The total was £1,\n234.56.", "The total was £1,234.56."),
        ("The total was 1,23\n4.56.", "The total was 1,234.56."),
        ("The mass was 3e-\n2 kg.", "The mass was 3e-2 kg."),
    ] {
        let result = run(input, 0, &[]);
        assert_eq!(result.paragraphs, [expected]);
        assert!(result.audit.iter().any(|row| row.rule == "J_WRAP_NUMBER" && row.line == 1 && row.choice == "retain"));
    }

    for input in [
        "Tally 12\n345 plants.",
        "12.\n34 plants.",
        "Tally 1,\n23 plants.",
        "The record ended in 2024.\n2025 will follow.",
    ] {
        assert!(run(input, 0, &[]).audit.iter().all(|row| row.rule != "J_WRAP_NUMBER"));
    }
}

#[test]
fn repairs_url_wraps_with_a_scheme_domain_or_path_anchor() {
    for (input, expected) in [
        ("See https://example.test/\nroses/gallery.", "See https://example.test/roses/gallery."),
        ("See https://example.\ntest/path.", "See https://example.test/path."),
        ("See https:\n//example.test/path.", "See https://example.test/path."),
        ("See ht\ntps://example.test/path.", "See https://example.test/path."),
        ("See https://example.test/tag%2\n0rose.", "See https://example.test/tag%20rose."),
    ] {
        let result = run(input, 0, &[]);
        assert_eq!(result.paragraphs, [expected]);
        assert!(result.audit.iter().any(|row| row.rule == "J_WRAP_URL" && row.line == 1 && row.choice == "retain"));
    }

    let result = run("See https://example.test/\nfor details.", 0, &[]);
    assert_eq!(result.paragraphs, ["See https://example.test/ for details."]);
    assert!(result.audit.iter().all(|row| row.rule != "J_WRAP_URL"));
}

#[test]
fn the_extended_wrap_rules_respect_selection_and_source_overrides() {
    let input = "An inter-\n\nna-\ntional guest.";
    let wordlist = WordList::new(["international"], true, Some(false));
    let options = Options { max_empty_lines: 1, ..Options::default() };
    let legacy = reflow_with_lexicon(input, &options, &wordlist).unwrap();
    assert_eq!(legacy.summary.paragraphs, 2);
    assert!(legacy.audit.iter().all(|row| row.rule != "H_MULTILINE"));

    let options = Options { include: vec!["H_MULTILINE".into()], ..options };
    assert_eq!(reflow_with_lexicon(input, &options, &wordlist).unwrap().output(), "An international guest.");
    let mut overridden = options.clone();
    overridden.overrides = vec![("1:9:hyphen".into(), "retain".into())];
    let result = reflow_with_lexicon(input, &overridden, &wordlist).unwrap();
    assert_eq!(result.output(), "An inter-national guest.");
    assert!(result.audit.iter().any(|row| row.rule == "OVERRIDE" && row.id == "1:9:hyphen"));

    // Exclusions take precedence over both the preset and an explicit individual inclusion.
    let options = Options { extended: true, exclude: vec!["hyphens".into(), "joins".into()], ..options };
    let result = reflow_with_lexicon(input, &options, &wordlist).unwrap();
    assert_eq!(result.summary.paragraphs, 2);
    assert!(result.audit.iter().all(|row| row.rule != "H_MULTILINE"));
    for text in ["I paid 1,\n234 pence.", "See https://example.test/\nroses/gallery."] {
        let result = reflow_with_lexicon(text, &options, &wordlist).unwrap();
        assert!(result.audit.iter().all(|row| !row.rule.starts_with("J_WRAP_") && row.rule != "J_MULTILINE"));
    }

    let input = "An inter\nna\ntional guest.";
    let mut options = Options {
        aggressive: false,
        repair_unmarked: false,
        include: vec!["J_MULTILINE".into()],
        ..Options::default()
    };
    assert_eq!(reflow_with_lexicon(input, &options, &wordlist).unwrap().output(), "An international guest.");
    options.exclude.push("J_UNMARKED_WORD".into());
    let result = reflow_with_lexicon(input, &options, &wordlist).unwrap();
    assert_eq!(result.output(), "An inter na tional guest.");
    assert!(result.audit.iter().all(|row| row.rule != "J_MULTILINE"));
}

#[test]
fn weak_wrap_repairs_do_not_cross_hard_layout_boundaries() {
    let wordlist = WordList::new(["international"], true, Some(false));
    let options = Options { extended: true, max_empty_lines: 3, ..Options::default() };
    let pages = "An inter-\n\x0c\nna-\ntional guest.";
    let result = reflow_with_lexicon(pages, &options, &wordlist).unwrap();
    assert!(result.audit.iter().all(|row| row.rule != "H_MULTILINE"));

    let prefix = Options { prefix: Some("> ".into()), ..options.clone() };
    let result = reflow_with_lexicon("> An inter-\nna-\ntional guest.", &prefix, &wordlist).unwrap();
    assert!(result.audit.iter().all(|row| row.rule != "H_MULTILINE"));
    let result = reflow_with_lexicon("> An inter-\n> na-\n> tional guest.", &prefix, &wordlist).unwrap();
    assert_eq!(result.output(), "> An international guest.");

    let flowed = Options { flowed: true, ..options };
    let result = reflow_with_lexicon("An inter- \nna- \ntional guest.", &flowed, &wordlist).unwrap();
    assert_eq!(result.output(), "An inter- na- tional guest.");
    assert!(result.audit.iter().all(|row| row.rule != "H_MULTILINE"));
}
