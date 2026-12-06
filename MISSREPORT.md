# Reflower port and roadmap report

## R reference coverage

The reference preset runs the R cascade in the same order. It reads physical lines and finds paragraphs, learns
document-wide spacing and orthography, joins physical lines and resolves wrapped words, finds sentence boundaries,
and finally renders review markers. The ordered audit fixtures check the winning rule, choice, and source
position on representative examples. The floral corpus exercises all 87 reference petals.
[Reference fixtures](tests/fixtures/reference.tsv) · [Floral tests](tests/floral.rs)

The completed-feature list is covered by the Rust audit and override APIs, compact and detailed returns, warning
records, wrap profiling, pluggable and bundled lexicons, the corpus runner, Liang patterns, exact entries and
dialect evidence, punctuation-aware hyphen repair, and controlled hard wrapping. Regression tests also cover the
52 imported English Golden Rules, the GNU `fmt` margins and spacing, `format=flowed`, and document-wide
orthographic evidence. The 17 Golden Rules marked `known` record the R package's disagreements with the original
external segmentation answers. They remain explicit fixtures.
[Completed-feature tests](tests/completed_features.rs) · [Reference tests](tests/parity.rs)

The R package and the retired notes use vector input, data frames, attributes, and R warning conditions. Rust
uses strings, typed results and audit rows, a `Lexicon` trait with an optional Boolean verdict, and warning
records. The bundled spelling recogniser handles the supported Hunspell operations and exposes its evidence.
Native Hunspell's full analyser and R package-loading errors are outside that contract. The existing ALTO
reader and hyphen metadata remain available. No further XML support was required.
[Rust API](src/lib.rs) · [Lexicon](src/lexicon.rs) · [ALTO](src/alto.rs)

## Extended rules

| Item | Implementation and present limits |
|---|---|
| A13 | Reconstructs words spanning multiple physical lines. The empty-line limit applies to each gap, and the repair requires lexical or explicit hyphenation evidence. |
| A14 | Joins wrapped numbers and URLs when printed notation supports the continuation. Bare adjacent numbers and ordinary prose after a URL remain ambiguous. |
| A15 | Flags plausible OCR glyph confusions in the review, with the original spelling preserved. |
| A19–A21 | Recognises lettered or nested lists, bibliography entries, selected name continuations, dates, equations, measurements, and number formats. |
| A22 | Infers some title-like headings and unpunctuated boundaries from line context. It leaves the original punctuation intact. |
| A23 | Flags possible false stops, omits repeated heads at form-feed page starts with an overridable decision, and preserves recognised column layouts for review in the original order. |
| A24 | Preserves fences, tables, YAML front matter, and display maths. The sentence pass uses inline maths and TeX spacing cues. |
| A27 | Reports boundary scores by stage, the hyphen-choice confusion matrix, error capture, and audit burden. It supports a naïve join, optional ICU and Punkt, and rule ablations. The supplied annotations are a demonstration corpus. |

Literal structures, explicit format cues, and identifiable page divisions take precedence over weaker text
heuristics. A word crossing an empty line is planned before paragraph grouping so the confirmed gap can be
bridged. Sentence inference comes after the joins and retains its original source coordinates. Keep the more
speculative heading and OCR rules in the extended preset, where they can be excluded individually.
[Rule catalogue](data/rules.tsv) · [Evaluation cases](data/evaluation.tsv)
