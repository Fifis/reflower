use reflower::{Layout, Options, ParagraphMode, WordList, all_rules, reflow_with_lexicon};

#[derive(Default)]
struct Fixture {
    name: String,
    input: String,
    options: Options,
    words: Vec<String>,
    unknown: bool,
    paragraphs: Vec<String>,
    text: Vec<String>,
    audit: Vec<Vec<String>>,
    summary: Vec<String>,
    golden: Option<(String, Option<Vec<String>>)>,
}

// Tabs separate fields, and literal control characters in source passages use simple backslash escapes.
fn unescape(field: &str) -> String {
    let mut chars = field.chars();
    let mut value = String::new();
    while let Some(c) = chars.next() {
        value.push(if c == '\\' {
            match chars.next().expect("escape must have a following character") {
                'n' => '\n',
                't' => '\t',
                'r' => '\r',
                'f' => '\u{c}',
                '\\' => '\\',
                bad => panic!("unknown fixture escape {bad:?}"),
            }
        } else {
            c
        });
    }
    value
}

fn fixtures() -> Vec<Fixture> {
    let mut fixtures = Vec::new();
    for row in include_str!("fixtures/reference.tsv").lines().filter(|row| !row.is_empty() && !row.starts_with('#')) {
        let mut fields = row.split('\t');
        let operation = fields.next().unwrap();
        let data = fields.map(unescape).collect::<Vec<_>>();
        if operation == "case" {
            fixtures.push(Fixture { name: data[0].clone(), input: data[1].clone(), ..Fixture::default() });
            continue;
        }
        let case = fixtures.last_mut().unwrap();

        // Construct the same options and explicit spelling evidence used when recording the R source results.
        match operation {
            "option" => match data[0].as_str() {
                "repair.unmarked" => case.options.repair_unmarked = data[1] == "true",
                "mark" => case.options.mark = data[1] == "true",
                "marker" => case.options.marker = data[1].clone(),
                "aggressive" => case.options.aggressive = data[1] == "true",
                "group.quotes" => case.options.group_quotes = data[1] == "true",
                "prefix" => case.options.prefix = Some(data[1].clone()),
                "audit" => case.options.ambiguous_only = data[1] == "ambiguous",
                "layout" => case.options.layout = if data[1] == "ignore" { Layout::Ignore } else { Layout::Johnflux },
                "paragraphs" => case.options.paragraphs = ParagraphMode::Indent,
                "include" => case.options.include = data[1..].to_vec(),
                "exclude" => case.options.exclude = data[1..].to_vec(),
                bad => panic!("unrecognised fixture option {bad}"),
            },
            "override" => case.options.overrides.push((data[0].clone(), data[1].clone())),
            "alto" => case.options.alto.push((data[0].parse().unwrap(), data[1].clone())),
            "patterns" => case.options.hyphenation = Some(data[0].clone()),
            "words" => case.words = data,
            "unknown" => case.unknown = true,
            "paragraphs" => case.paragraphs = data,
            "text" => case.text = data,
            "summary" => case.summary = data,
            "audit" => case.audit.push(data),
            "gold" => case.golden = Some((data[0].clone(), Some(data[1..].to_vec()))),
            "known" => case.golden = Some((data[0].clone(), None)),
            _ => panic!("unrecognised fixture record {operation}"),
        }
    }
    fixtures
}

#[test]
fn matches_the_reference_text_and_ordered_audit() {
    let cases = fixtures();
    assert_eq!(cases.len(), 137);
    let mut failures = Vec::new();
    for case in cases {
        let dictionary = WordList::new(case.words, true, (!case.unknown).then_some(false));
        let result = match reflow_with_lexicon(&case.input, &case.options, &dictionary) {
            Ok(result) => result,
            Err(error) => {
                failures.push(format!("{}: {error}", case.name));
                continue;
            }
        };

        // Audit IDs report original character coordinates. Comparing whole rows also checks rule precedence,
        // alternatives, ambiguity, paragraph association, and the order in which the user sees the decisions.
        for (label, actual, expected) in [
            ("text", &result.text, &case.text),
            ("paragraphs", &result.paragraphs, &case.paragraphs),
            (
                "summary",
                &vec![
                    result.summary.double_space.to_string(),
                    result.summary.paragraphs.to_string(),
                    result.summary.sentences.to_string(),
                    result.summary.decisions.to_string(),
                    result.summary.ambiguous.to_string(),
                ],
                &case.summary,
            ),
        ] {
            if actual != expected {
                failures.push(format!("{} {label}: {actual:?} != {expected:?}", case.name));
            }
        }
        let rows: Vec<_> = result
            .audit
            .iter()
            .map(|row| {
                vec![
                    row.id.clone(),
                    row.paragraph.to_string(),
                    row.rule.into(),
                    row.choice.into(),
                    row.alternative.clone(),
                    row.ambiguous.to_string(),
                ]
            })
            .collect();
        if rows != case.audit {
            failures.push(format!("{} audit:\n  Rust {rows:?}\n  R    {:?}", case.name, case.audit));
        }

        // All 52 English Golden Rules preserve the visible input. The R project claims exact segmentation for 35.
        if let Some((title, golden)) = case.golden {
            let visible = |s: &str| s.chars().filter(|c| !c.is_whitespace()).collect::<String>();
            if visible(&result.text.concat()) != visible(&case.input) || result.text.iter().any(String::is_empty) {
                failures.push(format!("{title} lost visible input or introduced a paragraph break"));
            }
            if let Some(golden) = golden
                && result.text != golden
            {
                failures.push(format!("{title}: {:?} instead of {golden:?}", result.text));
            }
        }
    }
    assert!(failures.is_empty(), "{} failures:\n{}", failures.len(), failures.join("\n"));
}

#[test]
fn catalogue_resolves_passes_prerequisites_and_required_petals() {
    let rules = all_rules();
    // The R reference's rules: neither extended nor bound to Markdown, HTML, or LaTeX input, all being additions of
    // this implementation.
    let reference = |rule: &&reflower::RuleInfo| {
        !rule.policy.starts_with("extended") && !matches!(rule.policy, "markdown" | "html" | "latex")
    };
    assert_eq!(rules.iter().filter(reference).count(), 87);
    assert_eq!(rules.iter().filter(|rule| rule.required).map(|rule| rule.id).collect::<Vec<_>>(), ["S_PARAGRAPH_END"]);
    assert_eq!(rules.iter().find(|rule| rule.id == "S_ELLIPSIS_BEFORE_CAPITAL").unwrap().requires, "S_ELLIPSIS");
    let dictionary = WordList::new(Vec::<String>::new(), true, Some(false));

    let mut options =
        Options { include: vec!["S_ELLIPSIS_BEFORE_CAPITAL".into()], aggressive: false, ..Options::default() };
    assert_eq!(reflow_with_lexicon("Wait… John left.", &options, &dictionary).unwrap().text, ["Wait…", "John left."]);
    options.exclude.push("sentences".into());
    let result = reflow_with_lexicon("Wait… John left.", &options, &dictionary).unwrap();
    assert_eq!(result.text, ["Wait… John left."]);
    assert_eq!(result.audit.iter().map(|row| row.rule).collect::<Vec<_>>(), ["S_PARAGRAPH_END"]);
    options.exclude.push("S_PARAGRAPH_END".into());
    assert!(reflow_with_lexicon("Test.", &options, &dictionary).unwrap_err().contains("Required petal"));
}

#[test]
fn overrides_validate_audit_ids_and_respect_structural_constraints() {
    let dictionary = WordList::new(Vec::<String>::new(), true, Some(false));
    for (input, id, choice, error) in [
        ("Test.", "9:9:sentence", "keep", "Unknown or obsolete"),
        ("Test.", "bad ID", "keep", "Malformed"),
        ("Test.", "1:5:sentence", "drop", "Invalid"),
        ("Test.", "1:5:sentence", "keep", "not allowed"),
        ("One.\n\nTwo.", "3:1:paragraph", "keep", "not allowed"),
        ("An orphan-\n\nTwo.", "1:10:hyphen", "drop", "not allowed"),
    ] {
        let options = Options { overrides: vec![(id.into(), choice.into())], ..Options::default() };
        let observed = reflow_with_lexicon(input, &options, &dictionary).unwrap_err();
        assert!(observed.contains(error), "{input:?} {id}: {observed}");
    }
}
