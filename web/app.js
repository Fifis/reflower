import { connectEditor, renderOcrReview } from './editor.js';
import { connectLocaleLinks, t } from './shared/i18n.js';
import { createJournal } from './shared/journal.js';
import { wasmReady } from './shared/wasm-ready.js';

const log = createJournal(document.getElementById('log'));
// A text carried over from another language page replaces the sample before anything else happens.
connectLocaleLinks(document.getElementById('input'));

try {
  // Trunk's loader, appended to the page at build time, instantiates the compiled module; wait for its exports.
  const { ReflowOptions, reflow_result, rule_metadata } = await wasmReady();
  log(t('loaded', { milliseconds: Math.round(performance.now()) }));

  const settings = document.getElementById('settings');
  const maxEmptyLines = document.getElementById('max-empty-lines');
  const review = document.getElementById('ocr-review');
  const configuration = new ReflowOptions();
  const flags = new Map(Array.from(settings.querySelectorAll('input[type="checkbox"]'), input => [input.name, input]));
  // The International page serves texts in any language, so it starts without an English dictionary.
  if (document.documentElement.dataset.locale === 'int') {
    settings.querySelector('input[name="language"][value="NONE"]').checked = true;
  }

  // DelSp only applies to flowed text. Preserve the checkbox value if the reader switches back to flowed input.
  // This adjusts the controls immediately but leaves the output alone until the reader presses Process.
  const synchroniseDelSp = () => { flags.get('delsp').disabled = !flags.get('flowed').checked; };
  synchroniseDelSp();
  flags.get('flowed').addEventListener('change', synchroniseDelSp);

  // Read every option from the controls at the moment of processing, then run the compiled engine.
  // The OCR review is cleared first, so that a failed run cannot leave the notices of an earlier one on display.
  const reflow = text => {
    renderOcrReview(review, []);
    for (const [name, input] of flags) {
      configuration.set_flag(name, input.checked && !input.disabled);
    }
    // «NONE» processes any language without spelling evidence; the others choose a bundled English dictionary.
    const language = settings.querySelector('input[name="language"]:checked').value;
    if (language === 'NONE') {
      configuration.use_no_dictionary();
    } else {
      configuration.set_language(language);
      configuration.use_bundled_dictionary();
    }
    const limit = maxEmptyLines.valueAsNumber;
    configuration.set_max_empty_lines(Number.isInteger(limit) ? Math.min(4294967295, Math.max(0, limit)) : 0);
    // The detailed result adds the summary (paragraph, sentence, and decision counts, and decisions by rule, counted
    // before the audit is filtered) to the same text that reflow_text returns. Keeping only the ambiguous audit rows
    // keeps diagnostic flags out of the copyable text; they include the OCR notices, shown in extended mode.
    configuration.set_flag('ambiguous_only', true);
    const result = JSON.parse(reflow_result(text, configuration, true));
    if (flags.get('extended').checked) renderOcrReview(review, result.audit);
    return { text: result.text.join('\n'), summary: result.summary, warnings: result.warnings,
             warningCodes: result.warning_codes };
  };

  connectEditor({
    input: document.getElementById('input'),
    output: document.getElementById('output'),
    processButton: document.getElementById('process'),
    loadButton: document.getElementById('load-test-data'),
    copyButton: document.getElementById('copy'),
    rules: document.getElementById('rules'),
    report: document.getElementById('report'),
    settings,
  }, { reflow, rule_metadata, log });
} catch (error) {
  // If the module cannot load, leave the input available and say so in the journal.
  log(t('start-failed', { error }));
  console.error(error);
}
