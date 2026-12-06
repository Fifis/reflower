use reflower::Options;
use reflower::evaluation::{Stage, evaluate_naive, evaluate_reflower, parse_gold};

#[test]
fn evaluates_independent_gold_with_naive_and_rule_ablation_baselines() {
    let documents = parse_gold(include_str!("../data/evaluation.tsv")).unwrap();
    let naive = evaluate_naive(&documents);
    let full = evaluate_reflower(&documents, &Options::default()).unwrap();
    let extended = evaluate_reflower(&documents, &Options { extended: true, ..Options::default() }).unwrap();
    let ablation = evaluate_reflower(
        &documents,
        &Options { exclude: vec!["hyphens".into(), "sentences".into()], ..Options::default() },
    )
    .unwrap();
    assert_eq!(full.documents, 12);
    assert_eq!(naive.boundaries[&Stage::Paragraph].f1(), Some(0.5));
    assert_eq!(extended.boundaries[&Stage::Paragraph].f1(), Some(1.0));
    assert_eq!(extended.boundaries[&Stage::Ocr].true_positive, 1);
    assert_eq!(extended.boundaries[&Stage::PageHead].true_positive, 2);
    assert_eq!(naive.boundaries[&Stage::Sentence].recall(), Some(0.0));
    assert_eq!(ablation.boundaries[&Stage::Sentence].recall(), Some(0.0));
    assert!(full.boundaries[&Stage::Sentence].recall().unwrap() > 0.0);
    assert_eq!(
        extended.boundaries[&Stage::Sentence].true_positive,
        full.boundaries[&Stage::Sentence].true_positive + 1
    );
    assert_eq!(extended.boundaries[&Stage::Join].true_positive, full.boundaries[&Stage::Join].true_positive + 1);
    assert_eq!(full.boundaries[&Stage::Layout].true_positive, 2);
    assert_eq!(naive.hyphens.confusion, [[0, 0, 1, 0], [0, 0, 1, 0], [0, 0, 1, 0]]);
    assert_eq!(ablation.hyphens.confusion, naive.hyphens.confusion);
    assert_eq!(full.hyphens.correct(), 3);
    assert!(full.audit_rows > full.review_rows);
    assert!(full.review_rows_per_thousand_chars().unwrap() > 0.0);
    assert_eq!(naive.audit_rows, 0);
}

#[test]
fn cli_selects_presets_gap_limits_and_named_ablations() {
    let executable = env!("CARGO_BIN_EXE_reflower-evaluate");
    let output = std::process::Command::new(executable)
        .args(["--reference", "--max-empty-lines", "1", "--exclude", "J_WRAP_NUMBER,hyphens"])
        .output()
        .unwrap();
    assert!(output.status.success());
    let report = String::from_utf8(output.stdout).unwrap();
    assert!(report.contains("Reflower (reference, maximum empty lines 1)"));
    assert!(report.contains("Reflower without J_WRAP_NUMBER,hyphens"));

    let invalid = std::process::Command::new(executable).args(["--max-empty-lines", "-1"]).output().unwrap();
    assert!(!invalid.status.success());
    assert!(String::from_utf8(invalid.stderr).unwrap().contains("needs a non-negative integer"));
}

#[test]
fn cli_fails_if_a_requested_baseline_is_unavailable_after_printing_other_reports() {
    let executable = env!("CARGO_BIN_EXE_reflower-evaluate");
    let missing = std::env::temp_dir().join(format!("reflower-unavailable-python-{}", std::process::id()));
    let output = std::process::Command::new(executable)
        .args(["--exclude", "hyphens", "--icu", "--python"])
        .arg(missing)
        .output()
        .unwrap();
    assert!(!output.status.success());
    let report = String::from_utf8(output.stdout).unwrap();
    assert!(report.contains("Reflower (extended"));
    assert!(report.contains("Naive join"));
    assert!(String::from_utf8(output.stderr).unwrap().contains("Could not run Python for ICU"));
}
