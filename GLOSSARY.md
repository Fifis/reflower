# Glossary

The authoritative list of Reflower's internal terms. Code identifiers are given in `monospace`. Use these names; do not
introduce synonyms. See [`ARCHITECTURE.md`](ARCHITECTURE.md) for how the parts fit together.

**Aggressive.** `Options::aggressive` (browser: «Use weaker evidence for doubtful boundaries»). Activates the rules
whose catalogue policy is `aggressive`, and with extended also `extended aggressive`, which accept weaker evidence such
as hyphenation patterns, familiar suffixes, or the more frequent attested spelling. On by default in the engine and the
browser.

**Ambiguity marker.** The text in `Options::marker` (default `!CHECK!`) inserted into the output by the
`M_REVIEW_MARKERS` rule, active when `Options::mark` is set. It marks ambiguous join, hyphen, and sentence decisions and
uncertain paragraph boundaries. Markers are rendered only after every decision is recorded, so they never influence one.

**Audit decision.** One `AuditRow`: a decision at a one-based source line and Unicode character column, with its
paragraph, `kind` (`paragraph`, `layout`, `sentence`, `hyphen`, `join`, `structure`, `literal`, `ocr`, `noise`),
responsible rule ID, `choice`, rejected `alternative`, `ambiguous` flag, `evidence`, and source `context`. Its `id` is
`line:column:kind`.

**Book flow.** `Options::book`: each paragraph's sentences on one line, separated by a space (two with
`double_space`), and paragraphs on consecutive lines, instead of one sentence per line with an empty line between
paragraphs. Only the rendering changes; literal blocks and Markdown keep their layout.

**Dictionary pack.** A Hunspell pair served as static files from the application's own `packs/` folder and fetched
by `web/packs.js` only when the reader chooses it, so that it is not compiled into the WebAssembly module. Listed,
with its licence, in `web/packs/packs.json`; the French, Russian, and Ukrainian pairs are kept in `data/` and copied
there by Trunk (`data/DICTIONARIES.md`). A pack the recogniser cannot read leaves the run without a dictionary.

**Drop, retain, space.** The three choices of a hyphen decision at a visible wrap hyphen. *Drop* removes the hyphen and
joins the fragments (`inter-` + `national` → `international`). *Retain* keeps the hyphen and joins without a space
(`well-` + `known` → `well-known`). *Space* leaves a space, as after a dash or in a suspended compound (`first- and
second-order`). A `join` decision uses *retain* (no space) and *space* in the same sense.

**Extended.** `Options::extended` (browser: «Extended reflow and OCR checks»). Activates the rules whose policy is
`extended`: multi-line word, number, and URL repair, lists, bibliography entries, headings, punctuation inside maths,
inferred missing terminals, protected literal layout, and the OCR checks. Off by default in the engine; on by default in
the browser and in `reflower-evaluate`.

**Flowed, DelSp.** `Options::flowed` treats the input as RFC 3676 `format=flowed` text: a line ending in a space is a
soft break, a line without one ends a paragraph (`P_FLOWED`), and quote depth and the signature separator are respected.
`Options::delsp` corresponds to `DelSp=yes`: the space before a soft break is deleted when lines are joined
(`J_FLOWED`). DelSp is valid only with flowed.

**Format conversion.** `formats::convert`, shared with Ёпрст: the input is reflowed as written in its input format
(plain text, Markdown, HTML, or LaTeX), markup included, and only the result is converted to the output format.
The input format also chooses the rules that keep its structure (`F_MARKDOWN_LITERAL`, `F_HTML_LITERAL`,
`F_LATEX_LITERAL`). A change of either format radio reprocesses at once. In every case, the same format included,
the output writes «…» as «...», or as `\ldots{}` in LaTeX, except inside web addresses and LaTeX verbatim text,
formulae, and comments; the audit and the native result keep the input's «…».

**`fmt_margins` modes.** `Options::fmt_margins`, margin policies modelled on GNU fmt, applied through `P_INDENT_CHANGE`
when it is active and the input is not flowed. *Legacy* (default) uses only the ordinary indentation rules. *Uniform*
starts a paragraph whenever the indentation changes. *Crown* lets the first line differ; the second line sets the body
indent, and a later departure from it starts a paragraph. *Tagged* is like crown, but a first line indented like its
continuation stands alone.

**Generic choice.** The dictionary choice `NONE` (browser: «Generic (other)»; engine: `Language::Generic`, tag `und`),
listed last and preselected on the International page. The text is processed without spelling evidence and with an
empty language profile, so hyphens at line ends are kept rather than guessed and no word list decides a boundary.

**Language profile.** `LanguageProfile` (`src/languages.rs`), the word lists of one language that the rules consult:
sentence starters, connectors, conjunctions after a suspended hyphen, familiar suffixes, word parts that keep their
hyphen, the abbreviation classes with months, the verbs and verb endings of clause-like lines, and the reporting verbs
and pronouns of dialogue tags. Kept as data in `data/languages/<code>.tsv`; chosen by
`Options::language`; empty for `Generic`. It serves reflow decisions only, never typography.

**OCR review.** The browser panel (`#ocr-review`) that lists, by source line and column, the audit rows of kind `ocr`
and the rules `O_PAGE_HEAD`, `O_COLUMN_LAYOUT`, and `S_OCR_STOP`: possible glyph confusions, false stops, omitted
running heads, and protected column layouts. Shown only with extended rules. The output keeps suspected glyphs and
stops as transcribed.

**Override.** A caller instruction `line:column:kind = choice` that replaces the choice of one audit decision. Unused or
impermissible overrides are errors.

**Pass.** The second column of the rule catalogue, naming the stage a rule belongs to: `paragraphs`, `hyphens`, `joins`,
`layout`, `sentences`, `review`, `ocr`, or `format`. `include` and `exclude` accept a pass as well as a rule ID.

**Petals.** The named rules of the catalogue as switched on or off for one run; `Petals` is the active set computed from
`Options` by `Petals::from_options`. A *required* petal cannot be excluded individually, only with its pass.

**Physical line.** One line of the input as submitted, before any join. Source coordinates refer to physical lines.

**Protected literal layout.** Spans kept line for line, with their original indentation and interior blank lines:
Markdown code fences and tables, YAML front matter, and display maths (`F_LITERAL_BLOCK`); in HTML input, `<pre>`,
`<textarea>`, `<script>`, `<style>`, and `<table>` elements and multi-line comments (`F_HTML_LITERAL`); in LaTeX input,
the preamble and ending, verbatim, mathematical, tabular, and picture environments, comment lines, and lines with a
structural command (`F_LATEX_LITERAL`). Aligned two-column OCR text is protected in the same way by `O_COLUMN_LAYOUT`.

**Reference preset.** The rule set of the R reference implementation: `Options` with `extended` off. Also called the
R-compatible preset (`reflower-evaluate --reference`).

**Rule ID.** The stable identifier of a catalogue row in `data/rules.tsv`, such as `P_BLANK` or `H_JOIN_ONLY`. Its
prefix gives its family: `P_` paragraphs, `H_` hyphens, `J_` joins and layout, `S_` sentences, `O_` OCR, `F_` format,
`M_` review. Every audit decision names the rule ID responsible.

**Rule choice.** In the browser, a rule checkbox the reader has set against the default of the current settings;
sent to the engine as `Options::include` or `exclude` through `ReflowOptions::set_petals`. A box without a choice
follows the settings; *Restore defaults* forgets every choice. Distinct from an *override*, which corrects one
audit decision.

**Running head.** A short banner repeated at the start of form-feed-separated pages. `O_PAGE_HEAD` omits it from the
output, ignoring a terminal page number when comparing, and leaves an audit entry.

**Source lines.** `ReflowResult::source_lines`: for each output line, the one-based source line on which it begins
(a sentence by its first character with a source position, an inserted empty line by the line after the paragraph).
The browser aligns the panes by it for synchronised scrolling.

**Synchronised scrolling.** Scrolling either pane scrolls the other to the corresponding place, as in Meld; in
Reflower, line by line through the source lines (see the triad glossary in `reconciler/GLOSSARY.md`).

**Wrap profile.** `WrapProfile`, a description of the original physical lines: counts, widths and their quantiles, modal
widths, and line-end hyphens. Reported with every result; it does not influence decisions.
