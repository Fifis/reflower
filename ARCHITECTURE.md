# Architecture

Reflower («Устражёпер») removes hard wraps from plain text. It recovers paragraphs, rejoins broken words, segments
sentences, and records every decision in a source-addressed audit. One Rust engine serves native callers and, through
`wasm-bindgen`, a static browser page. [`GLOSSARY.md`](GLOSSARY.md) defines the terms used here.

## Modules

| Module | Responsibility |
|---|---|
| `lib.rs` | `Options`, `ReflowResult`, the native entry points, and `run`, which orchestrates the cascade. |
| `paragraphs` | Splits the input into physical lines (`prepare`) and groups them into paragraphs (`group`). |
| `roadmap` | Document structure and OCR evidence: protected literal layout (including Markdown, HTML, and LaTeX blocks), column layouts, running heads, headings, glyph confusions, punctuation controls, missing terminals. |
| `joins` (+ `joins/wraps`) | Joins the lines of one group (`join`); `WrapPlan` plans repairs of words, numbers, and URLs that span several lines. |
| `hyphens` | Decides a visible wrap hyphen: drop, retain, or space. Also reads ALTO evidence and Liang patterns. |
| `sentences` (+ submodules) | Collects document-wide sentence evidence and segments each joined paragraph. |
| `lexicon` | Spelling evidence: the `Lexicon` trait, the Hunspell `Dictionary` (single-character or `FLAG long` flags, one-step affixes, `ICONV`, `IGNORE`, `NEEDAFFIX`), `WordList`, `NoDictionary`, and a per-call cache. |
| `languages` | Language profiles: the word lists the rules consult (`data/languages/<code>.tsv`), one per `Language`; empty for `Generic`. |
| `audit` | Validates overrides and stores each `Decision` as an `AuditRow`. |
| `petals` | Parses `data/rules.tsv` and decides which rules are active for given `Options`. |
| `profile` | Describes the input's line widths and line-end hyphens (`WrapProfile`); makes no decisions. |
| `case` | Character-wise lowercasing that matches the R reference. |
| `hardwrap` | Generates synthetic hard-wrapped fixtures with known paragraph and hyphen decisions. |
| `formats` | Converts the result between plain text, Markdown, HTML, and LaTeX (`convert`, `convert_pieces`) and lists markup spans; shared verbatim with Ёпрст, adapted from ШиК. The browser calls it through `convert_format`. |
| `wire` | The browser boundary: `ReflowOptions` setters in, plain text or JSON out. |
| `alto`, `corpora`, `evaluation` | Native-only facilities: ALTO XML input, the bundled corpus runner, and evaluation against gold data. |
| `bin/reflower-evaluate.rs` | Command-line front end to `evaluation`. |

Dependencies run one way: `lib.rs` calls the stage modules; stage modules share `lexicon`, `audit`, `petals`, and
`case`; `petals` carries the run's language profile from `languages`; `wire` depends on `lib.rs` and is used only by
the browser.

## The cascade

`run` in `src/lib.rs` performs the stages in a fixed order. Each later stage reads, but does not revise, what an earlier
stage fixed.

1. **Prepare source lines and document evidence.** `Options::validate` and `Petals::from_options` fix the active rules;
   `Audit::new` loads any overrides. `paragraphs::prepare` produces the original physical lines and a `Line` record for
   each (cleaned text, character map to one-based source line and column, flowed quote depth, soft break, signature).
   `roadmap::prepare` then marks protected literal layout and column layouts, removes running heads, marks headings,
   and flags glyph confusions, returning notices for the audit.
2. **Plan joins and paragraph grouping.** `joins::WrapPlan::new` finds dictionary-supported multi-line repairs before
   any paragraph is formed, so that `paragraphs::group` can keep a blank gap that lies inside a broken word. `group`
   applies the `P_` rules and returns the paragraph groups, the indentation baseline, and lines needing review.
   `roadmap::record` adds the earlier notices to the audit now that their paragraphs are known.
3. **Collect sentence evidence.** `sentences::evidence` measures document-wide signals (typewriter double spacing, the
   usual capitalisation of words, reference lists). `joins::JoinEvidence::new` gathers intact spelling counts, ALTO
   words, and hyphenation patterns.
4. **Join and segment each group.** A group of protected literal layout is copied line for line. Otherwise
   `joins::join` decides each boundary (flowed soft break, ALTO, planned repair, structured token, then the hyphen and
   join rules) and returns a `Joined` text with its source map. `roadmap::punctuation_controls` protects punctuation
   in inline maths and similar spans; `sentences::segment` decides each candidate terminal; `roadmap::missing_terminals`
   may add an unpunctuated boundary.
5. **Render review markers after the decisions are recorded.** When `M_REVIEW_MARKERS` is active, the ambiguity marker
   is inserted at the review positions collected above, then the prefix and flowed quote markers are restored.
   `Audit::finish` sorts the rows into reading order; the summary, warnings, and `WrapProfile` complete the
   `ReflowResult`. The `ambiguous_only` filter is applied after counting, so it never changes a decision.

Every decision passes through `Audit::record`, which calls `Audit::resolve` to apply any override, so each output
choice can be traced to a pass, a rule ID, and its evidence.

## Rule catalogue and petals

`data/rules.tsv` is the ordered rule catalogue: one row per rule, with its ID, pass, default, whether it is required,
its activation policy, an optional prerequisite rule, its audit label, and a description. It is compiled into the
binary with `include_str!`. `petals::all_rules` parses it once; `Petals::from_options` activates a rule when its
policy matches the options (`standard`, `aggressive`, `extended`, paragraph mode, `flowed`, and others), when
`include` names it or its pass, and when its prerequisite is active; `exclude` removes it unless it is required.
Passes test `Petals::has(id)` rather than option flags, so adding or disabling a rule rarely touches the algorithm.
The browser receives the same catalogue, in order, from `rule_metadata`.

## Languages

`Options::language` names the language of the text. It selects two things independently. First, the word lists of
the rules: `languages::profile` reads `data/languages/<code>.tsv` once (English for both English variants; French,
Russian, Ukrainian; empty for `Generic`), and `Petals` hands it to the passes (sentence starters, abbreviation
classes and months, connectors and strong starters for missing terminals, conjunctions after suspended hyphens,
familiar suffixes, word parts that keep their hyphen, the verbs that make a line clause-like for headings and missing
terminals, and the reporting verbs of dialogue tags). `Abbreviations::for_language` copies the abbreviation
classes into the editable `Options::abbreviations`. Second, the dictionary: only the English variants have a bundled
pair; `reflow_with_options` processes any other language with `NoDictionary`, and callers (and the browser's packs)
supply French, Russian, or Ukrainian pairs through `reflow_with_lexicon`. The Title Case and conventional headings of
`P_HEADING`, the OCR false stop, URL wraps, dates (`S_TECHNICAL`), and list labels still use English or Latin-script
conventions; see `LANGUAGE_PLAN.md`. Guillemets («») count as quotation marks, and a single no-break space survives
whitespace collapsing, as French spacing needs.

## The `wire` boundary

The browser never constructs `Options` directly. `wire::ReflowOptions` holds an `Options` value and the selected
`Lexicon`, and exposes one typed setter per control (`set_flag`, `set_language`, `set_paragraphs`, `set_fmt_margins`,
`set_overrides`, `set_hunspell_dictionary`, and so on). `reflow_text` returns the display text; `reflow_result` and
`reflow_detailed` return JSON with the text, audit, warnings, and optional diagnostics; among the diagnostics,
`source_lines` gives for each output line the one-based source line on which it begins. JSON is written and escaped by
hand in `wire.rs`; no serialisation framework is used. The native API (`reflow_with_options`, `reflow_result`) and
the browser setters must stay consistent.

## Native-only gating

`alto`, `corpora`, and `evaluation` are declared under `#[cfg(not(target_arch = "wasm32"))]` in `lib.rs`, because they
read files, measure time, or start external processes. The `reflower-evaluate` binary compiles to an empty `main` on
WebAssembly. The browser reads ALTO itself (`readAlto` in `web/editor.js`) and passes the spellings through
`ReflowOptions::set_alto`.

## Browser front end

`deploy.sh` builds the `wasm32-unknown-unknown` library, runs `wasm-bindgen --target web` into `web/pkg`, and uploads
the static files. The page runs entirely in the browser. The English dictionaries are compiled into the WebAssembly
module; the French, Russian, and Ukrainian ones are kept in `data/`, copied by Trunk into `packs/`, and fetched by
`web/packs.js` only when chosen. The interface language preselects the dictionary, and `app.js` calls `set_language`
with every choice, so the dictionary choice also chooses the rules' word lists. Each language page's sample text and
example come from its catalogue (`example.input`, `example.output`).

- `web/index.html` holds the input and output editors, the settings form, the **Process** button (`#process`), the
  OCR review panel, and the rule catalogue list.
- `web/app.js` loads `pkg/reflower.js`, creates one `ReflowOptions`, and defines `reflow(text)`: it reads every
  checkbox, the language, and the empty-line limit at that moment, then calls `reflow_text`, or, when extended rules
  are on, `reflow_result` with `ambiguous_only` so that it can fill the OCR review panel. It keeps the DelSp checkbox
  enabled only while flowed is selected, double spacing only while book flow (`book`) is chosen, and flowed only
  while the input format is plain text. The input format radio
  sets the `markdown`, `html`, or `latex` flag; the result is then converted to the output format by
  `convert_format`.
- `web/editor.js` (`connectEditor`) renders the rule catalogue from `rule_metadata` as checkboxes grouped by stage,
  each labelled from the page's catalogue (`msg.rule.<ID>`) or, failing that, the English of `data/rules.tsv`, with
  the rule ID on hover. The boxes show `ReflowOptions::active_rules` (the engine's own resolution of policies,
  prerequisites, and the required rule); the reader's rule choices go to `set_petals`. It computes the output **only
  when Process is pressed** (or, by the triad's one exception, when a format radio changes and the input is not
  empty). Editing the input, changing an option, or loading the test passage
  (`web/static/test.txt`, or its French, Russian, or Ukrainian translation `test-<locale>.txt` on those pages) marks
  an existing output stale instead. A processing error clears the output and reports the failure. Interface strings
  live in the exported `messages` object. After each run it aligns the two panes for synchronised scrolling
  (`web/shared/scroll.js`) by the result's `source_lines`, which `app.js` passes on only while the converted output
  keeps one line per engine line; otherwise the panes scroll in proportion.

From button press to display: `#process` click → `reflow` in `app.js` → `ReflowOptions` setters → `reflow_text` or
`reflow_result` in `wire.rs` → `reflow_with_options` → `run` → output text (and audit rows for the OCR review).
