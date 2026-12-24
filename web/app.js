import { connectEditor, renderOcrReview } from './editor.js';
import { addPackChoices, listPacks, loadPack, packLabel } from './packs.js';
import { connectLocaleLinks, t } from './shared/i18n.js';
import { createJournal } from './shared/journal.js';
import { wasmReady } from './shared/wasm-ready.js';

const log = createJournal(document.getElementById('log'));
// A text carried over from another language page replaces the sample before anything else happens.
connectLocaleLinks(document.getElementById('input'));

try {
  // Trunk's loader, appended to the page at build time, instantiates the compiled module; wait for its exports.
  const { ReflowOptions, convert_format, reflow_result, rule_metadata } = await wasmReady();
  log(t('loaded', { milliseconds: Math.round(performance.now()) }));

  const settings = document.getElementById('settings');
  const maxEmptyLines = document.getElementById('max-empty-lines');
  const review = document.getElementById('ocr-review');
  const configuration = new ReflowOptions();
  const flags = new Map(Array.from(settings.querySelectorAll('input[type="checkbox"]'), input => [input.name, input]));
  // Dictionaries beyond the bundled English pair are listed in packs/packs.json and fetched when first chosen (D1).
  const pageLanguage = document.documentElement.lang;
  const packs = new Map((await listPacks()).map(pack => [pack.tag, pack]));
  const genericChoice = settings.querySelector('input[name="language"][value="NONE"]');
  const dictionaries = genericChoice.closest('fieldset');
  addPackChoices(dictionaries, [...packs.values()], pageLanguage, genericChoice.closest('label'));
  const loadedPacks = new Map();
  const fetchPack = async pack => {
    const name = packLabel(pack, pageLanguage);
    log(t('pack-loading', { name }));
    const started = performance.now();
    try {
      loadedPacks.set(pack.tag, await loadPack(pack));
      log(t('pack-loaded', { name, milliseconds: Math.round(performance.now() - started) }));
    } catch (error) {
      log(t('pack-failed', { name, error }));
    }
  };
  dictionaries.addEventListener('change', event => {
    const pack = packs.get(event.target.value);
    if (pack && !loadedPacks.has(pack.tag)) fetchPack(pack);
  });
  let activeDictionary = null;

  // The interface language chooses the initial dictionary; the International page serves texts in any language and
  // starts with the generic choice. If a page's pack is missing from the list, it starts with the generic choice
  // rather than with an English dictionary. The chosen pack is fetched at once, so that the first press of Process
  // need not wait for it; the reader may still choose any other dictionary.
  const dictionaryForLocale = { en: 'en-GB', fr: 'fr-FR', ru: 'ru-RU', uk: 'uk-UA', int: 'NONE' };
  const initialTag = dictionaryForLocale[document.documentElement.dataset.locale] ?? 'en-GB';
  const initialChoice = Array.from(settings.querySelectorAll('input[name="language"]'))
    .find(input => input.value === initialTag) ?? genericChoice;
  initialChoice.checked = true;
  if (packs.has(initialChoice.value)) fetchPack(packs.get(initialChoice.value));

  // DelSp only applies to flowed text. Preserve the checkbox value if the reader switches back to flowed input.
  // This adjusts the controls immediately but leaves the output alone until the reader presses Process.
  const synchroniseDelSp = () => {
    flags.get('delsp').disabled = !flags.get('flowed').checked || flags.get('flowed').disabled;
  };
  synchroniseDelSp();
  flags.get('flowed').addEventListener('change', synchroniseDelSp);

  // Book flow joins each paragraph's sentences on one line; only then may they be separated by double spaces.
  const book = settings.querySelector('input[name="flow"][value="book"]');
  settings.addEventListener('change', () => { flags.get('double_space').disabled = !book.checked; });

  // The input format chooses the rules that keep its structure: Markdown's blocks (P_MARKDOWN_BLOCK,
  // F_MARKDOWN_LITERAL), HTML's preformatted elements and comments (F_HTML_LITERAL), LaTeX's preamble, environments,
  // and comment lines (F_LATEX_LITERAL). Markup carries its own structure, so flowed text (and with it DelSp) is
  // unavailable meanwhile. The output format only converts the result (src/formats.rs). Unlike the settings, whose
  // changes merely mark the output stale, a change of either format reprocesses at once, if there is text.
  const chosenFormat = side => document.querySelector(`input[name="${side}-format"]:checked`).value;
  const processButton = document.getElementById('process');
  for (const choice of document.querySelectorAll('input[name="input-format"], input[name="output-format"]')) {
    choice.addEventListener('change', () => {
      flags.get('flowed').disabled = chosenFormat('input') !== 'plain';
      synchroniseDelSp();
      if (!processButton.disabled && document.getElementById('input').value !== '') processButton.click();
    });
  }

  // The flags and the input format decide which rules are active, so the rule checkboxes read them too.
  const applyFlags = () => {
    for (const [name, input] of flags) {
      configuration.set_flag(name, input.checked && !input.disabled);
    }
    const inputFormat = chosenFormat('input');
    for (const format of ['markdown', 'html', 'latex']) configuration.set_flag(format, inputFormat === format);
    configuration.set_flag('book', book.checked);
  };
  const activeRules = (include, exclude) => {
    applyFlags();
    configuration.set_petals(include, exclude);
    return JSON.parse(configuration.active_rules());
  };

  // Read every option from the controls at the moment of processing, then run the compiled engine with the reader's
  // rule choices. The OCR review is cleared first, so that a failed run cannot leave the notices of an earlier one on
  // display.
  const reflow = (text, { include, exclude }) => {
    renderOcrReview(review, []);
    applyFlags();
    configuration.set_petals(include, exclude);
    const inputFormat = chosenFormat('input');
    // «NONE» processes any language without spelling evidence; en-GB and en-US choose a bundled dictionary; any other
    // value is a fetched pack. The dictionary is replaced only when the choice changes, so a pack is parsed once.
    // The same choice sets the language whose word lists the rules consult (data/languages/); a pack for a language
    // without such lists (one added to packs.json later) is processed with the generic rules.
    const language = settings.querySelector('input[name="language"]:checked').value;
    if (language !== activeDictionary) {
      let hyphenation;
      try {
        configuration.set_language(language);
      } catch {
        configuration.set_language('und');
      }
      if (language === 'NONE') {
        configuration.use_no_dictionary();
      } else if (packs.has(language)) {
        const contents = loadedPacks.get(language);
        if (!contents) {
          // Not fetched yet, or the fetch failed: (re)start it and let the reader press the button again.
          log(t('pack-not-ready', { name: packLabel(packs.get(language), pageLanguage) }));
          fetchPack(packs.get(language));
          throw new Error(`Dictionary pack ${language} is not loaded.`);
        }
        try {
          configuration.set_hunspell_dictionary(contents.dictionary, contents.affixes, []);
          hyphenation = contents.hyphenation ?? undefined;
        } catch (error) {
          // A pair the recogniser cannot read (an unsupported flag encoding, say) must not stop processing: the text
          // is reflowed without spelling evidence, as with the generic choice, and the journal says so once.
          log(t('pack-unsupported', { name: packLabel(packs.get(language), pageLanguage), error }));
          configuration.use_no_dictionary();
        }
      } else {
        configuration.use_bundled_dictionary();
      }
      configuration.set_hyphenation(hyphenation);
      activeDictionary = language;
    }
    const limit = maxEmptyLines.valueAsNumber;
    configuration.set_max_empty_lines(Number.isInteger(limit) ? Math.min(4294967295, Math.max(0, limit)) : 0);
    // The detailed result adds the summary (paragraph, sentence, and decision counts, and decisions by rule, counted
    // before the audit is filtered) to the same text that reflow_text returns. Keeping only the ambiguous audit rows
    // keeps diagnostic flags out of the copyable text; they include the OCR notices, shown in extended mode.
    configuration.set_flag('ambiguous_only', true);
    const result = JSON.parse(reflow_result(text, configuration, true));
    if (flags.get('extended').checked) renderOcrReview(review, result.audit);
    const converted = convert_format(result.text.join('\n'), inputFormat, chosenFormat('output'));
    // The engine names the input line on which each output line begins, for synchronised scrolling; a conversion that
    // changes the line structure (from HTML or LaTeX input) leaves the panes to scroll in proportion.
    const sourceLines = converted.split('\n').length === result.text.length ? result.source_lines : null;
    const { summary, warnings, warning_codes: warningCodes } = result;
    return { text: converted, sourceLines, summary, warnings, warningCodes };
  };

  connectEditor({
    input: document.getElementById('input'),
    output: document.getElementById('output'),
    processButton: document.getElementById('process'),
    loadButton: document.getElementById('load-test-data'),
    copyButton: document.getElementById('copy'),
    rules: document.getElementById('rules'),
    restoreRules: document.getElementById('restore-rules'),
    report: document.getElementById('report'),
    settings,
  }, { reflow, rule_metadata, activeRules, log });
} catch (error) {
  // If the module cannot load, leave the input available and say so in the journal.
  log(t('start-failed', { error }));
  console.error(error);
}
