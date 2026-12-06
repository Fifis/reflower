# ‘Reflower’: text un-hard-wrapping and re-flow tool

Reflower is a text re-flower that turns hard-wrapped texts with arbitrary line breaks into sentences and re-glues together hyphenated words, yielding neat paragraphs with one word per line. Ambiguous cases are marked separately, and the user is prompted to review each flagged doubtful decisions manually.
Insert your text into the left form and click the ‘Process’ button – the result will appear on the right. The tool supports (as of now) English (British and US) and Russian dictionaries.
The programme runs locally on your machine; the data are never uploaded or transmitted online because the tool is written in WebAssembly and it is your browser and your CPU that are doing all the heavy-lifting.
Paste text in the left pane and press ‘Process’ to update the right pane; editing the text or changing an option never
recomputes the output by itself, but marks an earlier result as out of date. British and American spelling evidence
runs locally.
The Rust library also returns test audit results in which the coordinates of each applied rule are marked by row and column number, as well as the rule label.

## Rust and WebAssembly controls

- Rust's `reflow_result(input, &options, details)` returns either a compact or detailed result. Both have `audit()` for
  source IDs and `warnings()` for ambiguity notices. In JavaScript, `reflow_result(input, configuration, details)`
  returns JSON with the `audit` and `warnings` fields in either mode.
- `Options::fmt_margins` and `configuration.set_fmt_margins(...)` select `uniform`, `crown`, or `tagged` paragraph
  recovery. The default is `legacy`. [GNU `fmt` paragraph conventions](https://www.gnu.org/s/coreutils/manual/coreutils.pdf#page=34)
- `Dictionary::analyse(word)` explains a spelling using its listed entry, affixed stem, or productive compound parts.
  JavaScript exposes the bundled recognisers via `analyse_spelling(word, language)`.
- `Dictionary::add_hunspell_files(dic, aff)` reads a local UTF-8 pair using the recogniser’s supported Hunspell
  rules. In Rust, `add_hunspell` takes the contents directly. In JavaScript, use
  `configuration.set_hunspell_dictionary(dicText, affText, extraWords)`.

## Extended reflow and OCR checks

The browser enables the extended rules through **Extended reflow and OCR checks**. Rust callers can set
`Options::extended` or select individual rules with `include` and `exclude`. The **Empty lines allowed inside a
broken word** field sets the maximum for each gap between confirmed fragments. Its initial value is zero.

The extended cascade repairs multi-line words, numbers, and URLs when the spelling or notation supports the
join. It recognises lettered or nested lists, bibliography entries, selected name continuations, and punctuation
inside measures, dates, and equations. It can recover title-like headings and infer an unpunctuated sentence
boundary between two clause-like lines.

The **OCR review** panel gives source coordinates for possible glyph confusions and false stops. It also shows
omitted running heads and protected column layouts. Repeated heads require form-feed page starts, and aligned
column rows retain their original reading order for review. The output preserves suspected glyphs and full stops.
YAML front matter, fenced code, tables, and display maths retain their literal layout. Inline maths and TeX
spacing commands supply evidence to the sentence pass.

## Evaluate reflow

The native evaluator reports boundary precision, recall, and F1 by stage, the confusion matrix for the three
hyphen choices, the proportion of errors flagged for review, and audit burden. It runs Reflower, a naïve join,
and rule ablations on the same hand-labelled cases. Supply a TSV to use your own gold standard. Coordinates are
one-based physical line and Unicode character column. [Gold file and examples](data/evaluation.tsv)

```sh
cargo run --release --bin reflower-evaluate
cargo run --release --bin reflower-evaluate -- --icu --punkt
cargo run --release --bin reflower-evaluate -- data/evaluation.tsv --exclude S_PROPER_NAME,S_TECHNICAL
```

The evaluator uses extended rules by default. Choose `--reference` for the R-compatible preset or
`--max-empty-lines 1` to allow a single empty line between successive fragments of a broken word.
The optional sentence baselines run on the naively joined paragraphs. Use `--python` to select an interpreter
with PyICU for ICU and NLTK with the English `punkt_tab` data for Punkt. [NLTK Punkt](https://www.nltk.org/api/nltk.tokenize.punkt.html)


# Устранитель жёстких переносов «Устражёпер»

Перекомпоновщик «Устражёпер» превращает тексты, в которых разрывы строк не соответствуют предложениям, а слова разорваны дефисами при переносе, в аккуратные абзацы, где каждое слово начинается с новой строки. Неоднозначные случаи помечаются отдельно, и пользователю предлагается рассмотреть каждый из них отдельно. Вставьте текст в левое поле и нажмите на кнопку «Перекомпоновать» — результат появится справа. Программа поддерживает (пока) словари русского и английского языков (британский диалект и американский). Обработка происходит локально на вашем компьютере; данные никуда в сеть не утекают, так как обработчик написан на WebAssembly и работает локально в вашем браузере на вашем процессоре. Библиотека также возвращает результат аудита процесса, в котором места применения правил обработки помечены номерами строки и столбца, а также меткой правила.

# TODO

Анализатор длины предложений; показывать самое длинное и самое короткое предложение.

