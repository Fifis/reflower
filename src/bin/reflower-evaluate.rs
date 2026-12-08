//! `reflower-evaluate`: the native command-line front end to `reflower::evaluation`.
//!
//! Reads a gold TSV (by default the bundled `data/evaluation.tsv`) and scores Reflower with extended rules, or the
//! R-reference preset with `--reference`, against the naive baseline, petal ablations (`--exclude`), and optional ICU
//! or Punkt baselines. On WebAssembly targets `main` is empty.

#[cfg(target_arch = "wasm32")]
fn main() {}

#[cfg(not(target_arch = "wasm32"))]
fn main() -> std::process::ExitCode {
    match native::run() {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            std::process::ExitCode::FAILURE
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
mod native {
    use reflower::evaluation::{
        Evaluation, ExternalBaseline, HyphenChoice, Stage, evaluate_external, evaluate_naive, evaluate_reflower,
        parse_gold,
    };
    use reflower::{Language, Options};

    const HELP: &str = "Usage: reflower-evaluate [GOLD.tsv] [--exclude PETAL[,PETAL]...] [--icu] [--punkt]\n\
                       Use --reference for the R preset or --max-empty-lines N to allow gaps in word repair.\n\
                       Use --python EXECUTABLE to select the optional baseline interpreter.\n\
                       The default uses extended rules, hand-labelled cases, and hyphen and sentence ablations.";

    pub fn run() -> Result<(), String> {
        let mut path = None;
        let mut ablations = Vec::new();
        let mut external = Vec::new();
        let mut python = "python3".to_owned();
        let mut options = Options { extended: true, ..Options::default() };
        let mut args = std::env::args().skip(1);
        while let Some(arg) = args.next() {
            match arg.as_str() {
                "--exclude" => ablations.push(args.next().ok_or_else(|| "--exclude needs a petal or pass".to_owned())?),
                "--icu" => external.push(ExternalBaseline::Icu),
                "--punkt" => external.push(ExternalBaseline::Punkt),
                "--python" => python = args.next().ok_or_else(|| "--python needs an executable".to_owned())?,
                "--reference" => options.extended = false,
                "--max-empty-lines" => {
                    options.max_empty_lines = args
                        .next()
                        .and_then(|value| value.parse().ok())
                        .ok_or_else(|| "--max-empty-lines needs a non-negative integer".to_owned())?;
                }
                "-h" | "--help" => {
                    println!("{HELP}");
                    return Ok(());
                }
                _ if !arg.starts_with('-') && path.is_none() => path = Some(arg),
                _ => return Err(format!("Unexpected argument {arg:?}\n{HELP}")),
            }
        }
        let source = if let Some(path) = path {
            std::fs::read_to_string(&path).map_err(|error| format!("{path}: {error}"))?
        } else {
            include_str!("../../data/evaluation.tsv").to_owned()
        };
        let gold = parse_gold(&source)?;
        let mode = if options.extended { "extended" } else { "reference" };
        println!("{} annotated cases, pooled by stage. Dashes indicate no applicable denominator.", gold.len());
        emit(
            &format!("Reflower ({mode}, maximum empty lines {})", options.max_empty_lines),
            &evaluate_reflower(&gold, &options)?,
        );
        emit("Naive join", &evaluate_naive(&gold));
        if ablations.is_empty() {
            ablations.extend(["hyphens".to_owned(), "sentences".to_owned()]);
        }
        for ablation in ablations {
            let options = Options { exclude: ablation.split(',').map(str::to_owned).collect(), ..options.clone() };
            emit(&format!("Reflower without {ablation}"), &evaluate_reflower(&gold, &options)?);
        }
        // Report missing optional baselines after running the available ones, without changing their scores.
        let mut failed = Vec::new();
        for baseline in external {
            match evaluate_external(&gold, baseline, Language::Uk, &python) {
                Ok((version, scores)) => emit(&version, &scores),
                Err(error) => failed.push(error),
            }
        }
        if failed.is_empty() { Ok(()) } else { Err(failed.join("\n")) }
    }

    fn fraction(value: Option<f64>) -> String {
        value.map_or_else(|| "–".to_owned(), |value| format!("{value:.3}"))
    }

    fn emit(name: &str, report: &Evaluation) {
        println!("\n{name}");
        println!("Stage          TP    FP    FN  Precision    Recall        F1  Error capture");
        for stage in Stage::ALL {
            let metrics = report.boundaries.get(&stage).copied().unwrap_or_default();
            println!(
                "{:<12} {:>4}  {:>4}  {:>4}  {:>9}  {:>8}  {:>8}  {:>13}",
                stage.name(),
                metrics.true_positive,
                metrics.false_positive,
                metrics.false_negative,
                fraction(metrics.precision()),
                fraction(metrics.recall()),
                fraction(metrics.f1()),
                fraction(metrics.error_capture()),
            );
        }
        let hyphens = report.hyphens;
        println!(
            "Hyphen accuracy {}/{} ({}), error capture {}",
            hyphens.correct(),
            hyphens.total(),
            fraction(hyphens.accuracy()),
            fraction(hyphens.error_capture())
        );
        println!("Gold hyphen      Predicted drop  retain  space  no wrap");
        for (choice, [drop, retain, space, missing]) in HyphenChoice::ALL.into_iter().zip(hyphens.confusion) {
            println!("{:<27} {:>4}  {:>6}  {:>5}  {:>7}", choice.name(), drop, retain, space, missing);
        }
        println!(
            "Audit burden {} rows, {} flagged, {} flagged per 1,000 characters",
            report.audit_rows,
            report.review_rows,
            fraction(report.review_rows_per_thousand_chars())
        );
    }
}
