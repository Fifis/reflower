# Plan LANG-01: language-specific reflow rules

Status (2026-12-11): accepted by the owner. Stages 1, 2, and 3 are implemented; of Stage 5, `FLAG long`, continuation
classes (set aside), `NEEDAFFIX`, and `IGNORE` are implemented. Stage 4 (a `languages` column in `data/rules.tsv`) is
not. Clause words and dialogue tags moved into the profiles (LANG-02). Still English or Latin-script only: the OCR
false stop (`S_OCR_STOP`), `P_HEADING` title-case and conventional headings (`roadmap.rs` `headings`),
prose words after a wrapped URL (`joins/wraps.rs`), month names and units in dates (`S_TECHNICAL`, `expanded.rs`),
and list labels (`S_LIST_MARKER`, Latin letters and Roman numerals). Feature identifier: LANG-01.

Owner's answers: the generic choice is truly generic (no word lists); the sample text follows the interface language;
the French, Russian, and Ukrainian lists were written from the English model and await the owner's reading.

## Purpose and limits

Reflower restores what a typesetter would have had in the source: paragraphs, whole words, and one sentence per line.
A language matters only where it changes those three decisions: which line ends join, which hyphens are discretionary,
and which full stops end sentences. Everything typographic stays out of scope and belongs to Schik: spaces before
`; : ! ?`, non-breaking spaces, dashes, quotation-mark styles, apostrophe shapes, ё. The output keeps every character
of the input that the reflow decisions do not remove or insert.

## What the engine knows today

`Options.language` (`Language::Uk`, `Language::Usa`) selects the bundled dictionary and nothing else. The rules are
written over Unicode classes (`\p{Lu}`, `\p{L}\p{M}`), but the vocabulary behind them is English and hard-coded:

| Knowledge                                | Where                                                     | Rules affected |
|------------------------------------------|-----------------------------------------------------------|----------------|
| Sentence starters (`The`, `However`, …)  | `sentences.rs` `STARTERS`; `roadmap.rs` (~517)            | S_ORTHOGRAPHIC, S_MISSING_TERMINAL, S_SHORT_WORD |
| Title, reference, connective, flexible abbreviations | `sentence_abbreviations.rs` `Abbreviations::default` | S_TITLE, S_REFERENCE, S_CONNECTIVE, S_ABBREVIATION* |
| Month abbreviations and names            | `sentence_abbreviations.rs` `MONTHS`; `expanded.rs` `MONTH_NAME` | S_MONTH, S_MONTH_BEFORE_CAPITAL |
| Units and technical tokens               | `expanded.rs` `UNIT`, `TECHNICAL`                         | S_TECHNICAL    |
| Function words                           | `roadmap.rs` (~372, ~522); `joins/wraps.rs` (~271)        | P_HEADING, S_MISSING_TERMINAL, J_WRAP_* |
| Conjunctions after a suspended hyphen (`and`, `or`, `to`, `but`) | `hyphens.rs` (~255)               | H_SUSPENDED    |
| List labels (Latin letters, Roman numerals) | `expanded.rs` `LABEL`                                  | S_LIST_MARKER, S_LIST_LABEL |
| Opening and closing marks                | `joins/wraps.rs` `OPEN`, `CLOSE`                          | J_UNMARKED_WORD, J_MULTILINE |

## Stages

Each stage is reviewable on its own and leaves the English output byte-identical (the floral, parity, and reference
tests are the guard).

**Stage 1. Language identity, separate from the dictionary.**
Add `French`, `Russian`, `Ukrainian`, and `Generic` to `Language` (existing variants unchanged). `wire::parse_language`
accepts `fr-FR`, `ru-RU`, `uk-UA`, and `und` / `NONE`. The bundled dictionary exists only for the two English
variants; other languages take their dictionary from a pack (`set_hunspell_dictionary`) or none. `app.js` then calls
`set_language` for every choice, including packs, which today leave the language at British English.

**Stage 2. Language profiles as data.**
Move the lists above, unchanged, into `data/languages/en.tsv` (one `class<TAB>form` row each), read once per language
through `include_str!` into a `LanguageProfile` held in a `LazyLock`. `Options` gains no new public field: the profile
follows `Options.language`, and `Options.abbreviations` keeps overriding the abbreviation classes as now. The
`Generic` profile is empty: only language-neutral evidence (punctuation, numbers, URLs, layout) applies, so doubtful
boundaries are marked ambiguous rather than decided from English words.

**Stage 3. French, Russian, and Ukrainian profiles.** Hand-written, small, and cited in each file's header:
- abbreviations, for example `M.`, `Mme`, `p.`, `cf.`, `etc.`, `c.-à-d.` (fr); `т. е.`, `т. д.`, `и др.`, `г.`, `гг.`,
  `им.`, `см.`, `с.`, `стр.`, `руб.` (ru); `т. зв.`, `р.`, `ст.`, `див.`, `ім.`, `с.` (uk);
- months (`janv.`, `févr.`; `янв.`, `февр.`; `січ.`, `лют.`) and Cyrillic initials such as `А. С. Пушкин`;
- conjunctions after a suspended hyphen: `et`, `ou`, `à` (fr); `и`, `или`, `а` (ru); `і`, `й`, `та`, `або` (uk);
- hyphen-retaining word parts for H_SUSPENDED / H_COMPOUND evidence: `-то`, `-либо`, `-нибудь`, `-ка`, `кое-`, `по-`
  (ru); `-небудь`, `будь-`, `казна-`, `-то` (uk); `-t-il`, `-elle`, `-on`, `-je`, `-ce`, `-là`, `-ci` (fr);
- Cyrillic list labels `а)`, `б)`, `в)`;
- the Ukrainian apostrophe (`'`, `’`, `ʼ`) as part of a word, so «м'ясо» split at a line end is one word.

**Stage 4. Language applicability in the catalogue.**
Add a `languages` column to `data/rules.tsv` (`*` for all; otherwise a space-separated list of tags). For example,
H_DIALECTS applies to `en` only, and the lexical H_* rules need a dictionary. `petals` filters on it; the browser rule
catalogue greys out the rules that do not apply to the chosen language. Rule IDs, defaults, `required`, and
`requires` stay as they are.

**Stage 5. Spelling recognition for the new pairs** (`lexicon.rs`): `FLAG long` and continuation classes (French),
`IGNORE` (Ukrainian stress marks), `NEEDAFFIX` (French). Measure, by hand, the time taken to parse the 8.7 MB Ukrainian
pair in the browser before deciding whether its index needs a leaner form.

## Tests and fixtures

- `tests/languages.rs`: per language, each abbreviation class, months, initials, suspended hyphens, and
  hyphen-retaining parts, with their plausible alternative and an unchanged input; assertions on output, audit ID,
  line, column, rule, choice, and ambiguity.
- `Generic`: a non-English text with English starters produces no English-driven decision.
- A test that every character of the input not affected by a recorded decision is preserved (no typography).
- Hand-labelled rows for fr, ru, and uk in `data/evaluation.tsv`.
- Stage 2 is guarded by the existing floral, parity, and reference tests passing unchanged.

## Questions for the owner

1. Is `Generic` (no word lists, more ambiguity marks) the intended behaviour of the generic choice?
2. Should the input pane's sample text follow the interface language (an English sample with a Russian dictionary
   shows little), or stay English?
3. Should the French, Russian, and Ukrainian lists be reviewed by you before Stage 3 is implemented?
