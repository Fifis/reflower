---
title: 'The petals of reflower'
subtitle: 'Making un-hard-wrapped pages bloom'
author:
  - 'Andreï Victorovitch Kostyrka'
date: '4 December 2026'
lang: en-GB
abstract: >
  This vignette explains the principle behind detecting line breaks in digitised-by-page printed and hard-wrapped digital text.
  We also discuss various unwrapping modes, ambiguous cases, and safe handling of difficult inputs.
output:
  rmarkdown::html_vignette:
    toc: true
    toc_depth: 2
    number_sections: true
vignette: >
  %\VignetteIndexEntry{The petals of reflower}
  %\VignetteEngine{knitr::rmarkdown}
  %\VignetteEncoding{UTF-8}
---

```{r setup, include=FALSE}
# Use the checkout's rules when knitting from Git. A published vignette uses the installed package.
if (file.exists("../.git") && file.exists("../R/petals.R") && requireNamespace("pkgload", quietly = TRUE)) {
  pkgload::load_all("..", compile = FALSE, export_all = FALSE, helpers = FALSE, attach_testthat = FALSE, quiet = TRUE)
} else {
  library(reflower)
}
knitr::opts_chunk$set(collapse = TRUE, comment = "#>")
```

**Package version:** `r utils::packageVersion("reflower")`.
**Source:** [Fifis/reflower](https://github.com/Fifis/reflower).
**Maintainer:** [Andreï V. Kostyrka](mailto:andrei.kostyrka@gmail.com).

## Pruning the cascade

A petal is a named decision in one pass of `reflow()`. An enabled petal gets
a chance to act when the text supplies its evidence. Earlier decisions can
settle a boundary before a later petal is reached.

`allRules()` supplies the catalogue. The status shown below is for a call to
`reflow()` with its ordinary defaults. Presets such as `aggressive`,
`paragraphs`, and `group.quotes` set the initial selection. To change it,
pass a rule name or a pass name to `include` or `exclude`. Including a
refinement enables its prerequisite. Exclusion takes precedence and removes
any refinements that depend on the excluded petal.

```{r prune-one}
x <- "The daisy hesitated… Marigold made a motion."
enabled <- reflow(x, aggressive = FALSE, include = "S_ELLIPSIS_BEFORE_CAPITAL")
disabled <- reflow(x, aggressive = FALSE, include = "S_ELLIPSIS_BEFORE_CAPITAL",
                   exclude = "S_ELLIPSIS_BEFORE_CAPITAL")
writeLines(enabled$text)
writeLines(disabled$text)
```

Use the bare pass names `paragraphs`, `hyphens`, `joins`, `layout`,
`sentences`, and `review` to select whole groups. Paragraph closure and
the machinery that assembles the text and maps source positions run on every
call. Excluding the sentences pass still yields one output line per paragraph
when no other pass requests a break.

```{r prune-a-pass}
bed <- c("The rose took the chair. The iris raised a point.", "", "The daisy started afresh.")
writeLines(reflow(bed, exclude = "sentences")$text)
```

## The catalogue

Open an example to reveal the R call and its result. The sample text uses
**↵** for a physical line break. The examples switch off unrelated word
repairs and layout hints so that the petal under discussion is easier to see.
Examples with dictionary evidence use the bundled British English dictionary
if `hunspell` is available. The two unknown-verdict examples call the lexical
cascade directly with controlled evidence.

```{r example-data, include=FALSE}
# Keep the example inputs, options and expected audit choices together.
petalExample <- function(x, ..., dictionary = FALSE, choice = NULL, evidence = NULL, lexical = NULL) {
  list(x = x, args = list(...), dictionary = dictionary, choice = choice, evidence = evidence, lexical = lexical)
}

# Each sample supplies the context its petal needs. Lexical evidence is injected only where the
# available spelling dictionary cannot normally return an unknown verdict.
petal.examples <- list(
  P_BLANK = petalExample(c("The iris took the floor.", "", "The daisy lost its place."), choice = "split"),
  P_INDENT = petalExample(c("The roses nodded off.", "    A new bed woke."), paragraphs = "indent", choice = "split"),
  P_INDENT_CASE = petalExample(c("The sweet peas are", "    ready for inspection."), paragraphs = "indent",
                              choice = "keep"),
  P_PAGE_GAP = petalExample(c("The next bed", "", "holds tulips."), paragraphs = "indent", choice = "keep"),
  P_HANGING = petalExample(c("Rose: a flower with", "    thorns and scent.", "Tulip: a flower with",
                             "    cups and bulbs."), paragraphs = "indent", choice = "split"),
  P_INDENT_CHANGE = petalExample(c("The roses spoke at length", "about the weather and the bees.",
                                   "    The tulips quoted a poem", "    about spring."), choice = "split"),
  P_PREFIX = petalExample(c("> The daisy asked", "> about rain.", "The rose replied."), prefix = "> ",
                          choice = "split"),
  P_SIGNATURE = petalExample(c("The tulip signed off.", "-- ", "Tulip"), flowed = TRUE, choice = "split"),
  P_QUOTE_DEPTH = petalExample(c("> The rose wrote ", "> at length.", "The lily replied."), flowed = TRUE,
                               choice = "split"),
  P_FLOWED = petalExample(c("The daisy wrote a line ", "that flowed on.", "A fixed sentence followed."),
                          flowed = TRUE, choice = "split"),
  H_ALTO = petalExample(structure(c("The sun-", "flower bowed."),
                                  alto.hyphens = data.frame(line = 1L, subs.content = "sun-flower")),
                        choice = "retain"),
  H_NUMBER_RANGE = petalExample(c("We planted 12–", "14 tulips."), choice = "retain"),
  H_DASH = petalExample(c("A rose by any other name —", "still thorns."), choice = "space"),
  H_BEFORE_PUNCT = petalExample(c("The garden held pre-", ", mid- and late-season blooms."), choice = "retain"),
  H_NONLEXICAL = petalExample(c("The lily requested -", "a softer spotlight."), choice = "space"),
  H_SOFT = petalExample(c("The sun\u00ad", "flower turned towards the gossip."), choice = "drop"),
  H_NONBREAKING = petalExample(c("A forget\u2011", "me-not remembered the appointment."), choice = "retain"),
  H_EXACT_ENTRY = petalExample(c("The inter-", "national rose show began."), dictionary = TRUE,
                               evidence = "hyphenated-entry"),
  H_DIALECTS = petalExample(c("The colour-", "ful tulip waved."), dictionary = TRUE, evidence = "other-dialect"),
  H_SUSPENDED = petalExample(c("The florist sold first-", "and second-year roses."), dictionary = TRUE,
                            choice = "space"),
  H_ATTESTED_JOIN = petalExample(c("A sun-", "flower ran for chair. The sunflower won."), dictionary = TRUE,
                               choice = "drop"),
  H_ATTESTED_HYPHEN = petalExample(c("A forget-", "me-not sat its memory exam. The forget-me-not passed."),
                                  dictionary = TRUE, choice = "retain"),
  H_BOTH_ATTESTED = petalExample(c("A sun-", "flower disputed its spelling. Sunflower or sun-flower?"),
                               dictionary = TRUE, choice = "retain"),
  H_BOTH_ATTESTED_PREFER_JOINED = petalExample(
    c("A sun-", "flower disputed its spelling. Sunflower or sun-flower? The sunflower won."),
    dictionary = TRUE, choice = "drop", evidence = "petal=H_BOTH_ATTESTED_PREFER_JOINED"),
  H_CAPITAL = petalExample(c("The peony toured the Franco-", "British rose garden."), dictionary = TRUE,
                           choice = "retain"),
  H_JOIN_ONLY = petalExample(c("The chrysan-", "themum called the roll."), dictionary = TRUE, choice = "drop"),
  H_JOIN_FRAGMENT = petalExample(c("The chrysan-", "themum called the roll."), exclude = "H_JOIN_ONLY",
                                dictionary = TRUE, choice = "drop"),
  H_BOTH_VALID = petalExample(c("The rose-", "bush issued a thorny decree."), exclude = "H_EXACT_ENTRY",
                              dictionary = TRUE, choice = "retain"),
  H_HYPHEN_VALID = petalExample(c("The forget-", "me-not misplaced its diary."), exclude = "H_EXACT_ENTRY",
                                dictionary = TRUE, choice = "retain"),
  H_JOIN_UNKNOWN_HYPHEN = petalExample(c("The sun-", "flower chaired the debate."), choice = "retain",
                                     lexical = c("sun", "flower"), exclude = "H_JOIN_UNKNOWN_HYPHEN_DROP"),
  H_JOIN_UNKNOWN_HYPHEN_DROP = petalExample(c("The sun-", "flower chaired the debate."), choice = "drop",
                                          lexical = c("sun", "flower"), evidence = "H_JOIN_UNKNOWN_HYPHEN_DROP"),
  H_COMPOUND = petalExample(c("A phlox-", "pocket kept the seeds dry."), exclude = "H_HYPHEN_VALID",
                           dictionary = TRUE, choice = "retain"),
  H_PATTERN = petalExample(c("The iris whispers quillo-", "phenation at dusk."), dictionary = TRUE,
                           evidence = "pattern-break"),
  H_SUFFIX = petalExample(c("The crocus coined tulipquib-", "ness to describe petal pride."), exclude = "H_PATTERN",
                          dictionary = TRUE, choice = "drop"),
  H_UNKNOWN = petalExample(c("The iris whispers petaquill-", "zorp at dusk."), exclude = "H_PATTERN", dictionary = TRUE,
                           choice = "retain"),
  H_ORPHAN = petalExample(c("The bluebell had an inter-", "", "The hollyhock took over."), choice = "keep"),
  J_FLOWED = petalExample(c("The poppy whispered pe ", "tals."), flowed = TRUE, delsp = TRUE, choice = "retain"),
  J_PUNCT = petalExample(c("The cactus objected", ", prickling politely."), choice = "retain"),
  J_UNMARKED_WORD = petalExample(c("A chrysan", "themum took the minutes."), repair.unmarked = TRUE,
                               exclude = "J_UNMARKED_WORD_FUSE", dictionary = TRUE, choice = "space"),
  J_UNMARKED_WORD_FUSE = petalExample(c("A chrysan", "themum took the minutes."), repair.unmarked = TRUE,
                                    dictionary = TRUE, choice = "retain", evidence = "petal=J_UNMARKED_WORD_FUSE"),
  J_LIST_LINES = petalExample(c("tulips", "red roses", "white lilies"), choice = "split"),
  J_JOHNFLUX = petalExample(c("The gardener called the meeting to order:", "    all the pansies rose."),
                           layout = "audit", choice = "keep"),
  J_JOHNFLUX_SPLIT = petalExample(c("The gardener called the meeting to order:", "    all the pansies rose."),
                                 layout = "ignore", include = "J_JOHNFLUX_SPLIT", choice = "split",
                                 evidence = "petal=J_JOHNFLUX_SPLIT"),
  J_STRUCTURE = petalExample(c("+---+---+", "| rose | iris |"), choice = "reflow"),
  S_URL_EMAIL = petalExample("Visit https://flowers.example/iris?show=all. The daisy insists.", choice = "keep"),
  S_DOI = petalExample("Read 10.1234/flowers.iris. The clover cited it.", choice = "keep"),
  S_DECIMAL = petalExample("The geranium grew 3.14 cm. It called that a pi-votal moment.", choice = "keep"),
  S_FOLLOWING_PUNCT = petalExample("The stall sold roses, iris etc., and a posy.", choice = "keep"),
  S_SEPARATED_CLOSER = petalExample("The lily claimed (I merely wilted. ) Then it revived.", choice = "keep"),
  S_DOTTED_INITIAL = petalExample("J.C. Clover grew suspicious.", choice = "keep"),
  S_ABBREVIATION_INTERNAL = petalExample("The peony wore a Ph.D. badge.", choice = "keep"),
  S_EMBEDDED_DOT = petalExample("The daisy redacted petals.txt immediately.", choice = "keep"),
  S_DOUBLE_SPACE = petalExample("The pansy left the U.S.A.  Granada beckoned.  It was spring.", choice = "split"),
  S_ORTHOGRAPHIC = petalExample("The parcel left the U.S. Customs held it. Nobody had customs forms.",
                                choice = "split", evidence = "petal=S_ORTHOGRAPHIC"),
  S_DIALOGUE_TAG = petalExample("“Wilt thou?” asked the tulip.", choice = "keep"),
  S_ELLIPSIS = petalExample("Wait . . . He planted the last bulb.", choice = "split"),
  S_ELLIPSIS_BEFORE_CAPITAL = petalExample("Wait… Marigold is plotting.", aggressive = FALSE,
                                         include = "S_ELLIPSIS_BEFORE_CAPITAL", choice = "split",
                                         evidence = "petal=S_ELLIPSIS_BEFORE_CAPITAL"),
  S_TITLE = petalExample("Dr. Rose rearranged the beds.", choice = "keep"),
  S_REFERENCE = petalExample("See Fig. 2 for the iris's resignation.", choice = "keep"),
  S_CONNECTIVE = petalExample("The roses filed grievances, e.g. insufficient dew.", choice = "keep"),
  S_SCIENTIFIC_ABBREVIATION = petalExample("The crocus signed itself Crocus fictus n. sp. in the register.",
                                         choice = "keep"),
  S_MONTH = petalExample("The tulip sprouted on Sept. 3rd.", choice = "keep"),
  S_MONTH_BEFORE_CAPITAL = petalExample("The lily's pen pal was Jan. Marigold lost the address.", choice = "split",
                                       evidence = "petal=S_MONTH_BEFORE_CAPITAL"),
  S_DEGREE_END = petalExample("The iris earned a Ph.D. Rose organised the reception.", choice = "split"),
  S_INITIAL = petalExample("I saw J. Clover in the potting shed.", choice = "keep"),
  S_DOTTED = petalExample("The pansy misses the U.S. The chrysanthemum prefers Cornwall.", choice = "split"),
  S_ABBREVIATION = petalExample("The florist sold Tulip Co. stock before dawn.", choice = "keep"),
  S_LIST_LABEL = petalExample("1. Plant the tulips first.", choice = "keep"),
  S_NUMBER_OR_LIST = petalExample("The iris was entry 2. The rose was entry 3.", choice = "split"),
  S_NUMBER_OR_LIST_WEAK = petalExample("The iris was entry 2. 3 roses were disqualified.", choice = "split",
                                      evidence = "petal=S_NUMBER_OR_LIST_WEAK"),
  S_LOWERCASE = petalExample("The marigold frowned. still waiting for rain.", choice = "keep"),
  S_LOWERCASE_AT_WRAP = petalExample(c("The marigold frowned.", "still it kept growing."), choice = "split",
                                   evidence = "petal=S_LOWERCASE_AT_WRAP"),
  S_MISSING_SPACE = petalExample("Thorns?Yes, said the rose.", choice = "split"),
  S_MISSING_SPACE_BEFORE_CAPITAL = petalExample("The rose frowned.Then it recovered.", choice = "split",
                                              evidence = "petal=S_MISSING_SPACE_BEFORE_CAPITAL"),
  S_EXCLAMATION_QUESTION = petalExample("Thorns? yes, said the rose.", choice = "split"),
  S_CAPITAL_END = petalExample("The bloom won Best in SHOW. The daisy protested.", choice = "split"),
  S_NEXT_NUMBER = petalExample("The iris threw a party. 42 daisies came.", choice = "split"),
  S_CLOSING_MARK = petalExample("The tulip shouted “Farewell.” Then it folded.", choice = "split"),
  S_SHORT_WORD = petalExample("The tip lay. The stem began to dance.", choice = "split"),
  S_DEFAULT = petalExample("The hollyhock curtseyed. The dahlias applauded.", choice = "split"),
  S_NEXT_NOT_CAPITAL = petalExample("The peony drew this. #petalpower spread.", choice = "keep"),
  S_CHKTEX_12 = petalExample("Dr. Poppy carried a trowel.", evidence = "CHK12-like"),
  S_CHKTEX_13 = petalExample("The dahlia shouted GROW! The seedlings obeyed.", evidence = "CHK13-like"),
  S_PARENTHETICAL = petalExample("The marigold left (Why? Nobody knew.) Then it returned.", choice = "keep"),
  S_QUOTE_GROUP = petalExample("The daisy declared “Point one. Point two.” Then it wilted.",
                              include = "S_QUOTE_GROUP", choice = "keep"),
  S_PARAGRAPH_END = petalExample("A violet curtseys", choice = "split"),
  M_REVIEW_MARKERS = petalExample(c("The cactus objected", ", delicately."), include = "M_REVIEW_MARKERS",
                                marker = "[prickle]")
)
```

```{r render-petals, echo=FALSE, results='asis'}
# Escape the example text and executable code before writing HTML.
escapeHtml <- function(x) {
  x <- gsub("&", "&amp;", x, fixed = TRUE)
  x <- gsub("<", "&lt;", x, fixed = TRUE)
  gsub(">", "&gt;", x, fixed = TRUE)
}

# Format the arguments for the displayed R call.
asR <- function(x) paste(deparse(x, width.cutoff = 100L), collapse = "\n")
formatArgs <- function(args) {
  if (!length(args)) return("")
  paste(names(args), vapply(args, asR, character(1L)), sep = " = ", collapse = ", ")
}

# Run each example directly and show a reproducible call alongside its output.
runExample <- function(petal, example) {
  if (length(example$lexical)) {
    # Supply an unknown dictionary verdict to the lexical cascade.
    choose <- getFromNamespace(".lexicalHyphenDecision", "reflower")
    active <- getFromNamespace(".activePetals", "reflower")
    left <- example$lexical[1L]
    right <- example$lexical[2L]
    known <- c(TRUE, NA, TRUE, TRUE)
    counts <- c(0L, 0L)
    result <- choose(left, right, known, counts, do.call(active, example$args))
    code <- c('choose <- getFromNamespace(".lexicalHyphenDecision", "reflower")',
              'active <- getFromNamespace(".activePetals", "reflower")',
              paste0("petals <- active(", formatArgs(example$args), ")"),
              paste0("choose(", asR(left), ", ", asR(right), ", ", asR(known), ", ", asR(counts), ", petals)"))
    return(list(code = code, output = capture.output(print(result))))
  }

  # Apply the example options over the quiet demonstration settings.
  args <- list(x = example$x, repair.unmarked = FALSE, layout = "ignore")
  args[names(example$args)] <- example$args
  code <- c(paste0("result <- reflow(", formatArgs(args), ")"), "writeLines(result$text)")
  if (example$dictionary && !requireNamespace("hunspell", quietly = TRUE)) {
    return(list(code = code, output = "This example needs the optional hunspell package."))
  }
  result <- do.call(reflow, args)
  output <- result$text

  # Show the audit rows that illustrate this petal.
  filters <- character()
  select <- rep(TRUE, nrow(result$audit))
  if (nzchar(petal$audit)) {
    filters <- paste0("rule == ", asR(petal$audit))
    select <- result$audit$rule == petal$audit
  }
  columns <- c("id", "rule", "choice")
  if (length(example$evidence)) {
    filters <- c(filters, paste0("grepl(", asR(example$evidence), ", evidence, fixed = TRUE)"))
    select <- select & grepl(example$evidence, result$audit$evidence, fixed = TRUE)
    columns <- c(columns, "evidence")
  }
  if (length(filters)) {
    decisions <- result$audit[select, columns, drop = FALSE]
    code <- c(code, paste0("decisions <- subset(result$audit, ", paste(filters, collapse = " & "), ")"),
              paste0("print(decisions[", asR(columns), "], row.names = FALSE)"))
    output <- c(output, "", capture.output(print(decisions, row.names = FALSE)))
  }
  list(code = code, output = output)
}

pass.titles <- c(paragraphs = "Paragraph recovery", hyphens = "Hyphen repair", joins = "Physical-line joins",
                 layout = "Layout hints", sentences = "Sentence boundaries", review = "Review labels")
petals <- allRules()

# Report the differing names so a missing example can be distinguished from an older loaded catalogue.
missing.examples <- setdiff(petals$rule, names(petal.examples))
missing.petals <- setdiff(names(petal.examples), petals$rule)
if (length(missing.examples) || length(missing.petals)) {
  stop("The loaded reflower catalogue and vignette examples differ.",
       if (length(missing.examples)) paste0("\nMissing examples: ", paste(missing.examples, collapse = ", ")),
       if (length(missing.petals))
         paste0("\nRules missing from the loaded package: ", paste(missing.petals, collapse = ", ")),
       "\nWhen knitting a checkout, make pkgload available to load the current source.", call. = FALSE)
}

# Use native disclosure controls so that the examples work in an offline HTML vignette.
for (pass in unique(petals$pass)) {
  cat("<h3>", escapeHtml(pass.titles[[pass]]), "</h3>\n<ul>\n", sep = "")
  for (i in which(petals$pass == pass)) {
    petal <- petals[i, ]
    example <- petal.examples[[petal$rule]]
    result <- runExample(petal, example)

    sample <- paste(gsub("\u00ad", "[soft hyphen]", example$x, fixed = TRUE), collapse = " ↵ ")
    status <- if (petal$default) "on" else "off"
    if (petal$required) status <- paste0(status, " (required)")
    cat("<li><p><strong><code>", escapeHtml(petal$rule), "</code></strong> · default ", status, ". ",
        escapeHtml(petal$description), sep = "")
    if (petal$policy != "standard") cat(" Preset <code>", escapeHtml(petal$policy), "</code>.", sep = "")
    if (nzchar(petal$requires)) cat(" Requires <code>", escapeHtml(petal$requires), "</code>.", sep = "")
    cat(" <q>", escapeHtml(sample), "</q></p>\n<details><summary>R example and result</summary>\n",
        "<pre><code class=\"language-r\">", paste(escapeHtml(result$code), collapse = "\n"), "</code></pre>\n",
        "<pre>", paste(escapeHtml(result$output), collapse = "\n"), "</pre>\n</details></li>\n", sep = "")
  }
  cat("</ul>\n\n")
}
```
