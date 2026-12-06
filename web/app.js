import { connectEditor, renderOcrReview } from './editor.js';
import { wasmReady } from './shared/wasm-ready.js';

const status = document.getElementById('status');

try {
  // Trunk's loader, appended to the page at build time, instantiates the compiled module; wait for its exports.
  const { ReflowOptions, reflow_result, reflow_text, rule_metadata } = await wasmReady();

  const settings = document.getElementById('settings');
  const maxEmptyLines = document.getElementById('max-empty-lines');
  const review = document.getElementById('ocr-review');
  const configuration = new ReflowOptions();
  const flags = new Map(Array.from(settings.querySelectorAll('input[type="checkbox"]'), input => [input.name, input]));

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
    configuration.set_language(settings.querySelector('input[name="language"]:checked').value);
    const limit = maxEmptyLines.valueAsNumber;
    configuration.set_max_empty_lines(Number.isInteger(limit) ? Math.min(4294967295, Math.max(0, limit)) : 0);
    if (!flags.get('extended').checked) {
      return reflow_text(text, configuration);
    }
    // Keep diagnostic flags out of the copyable text. Ordinary, definite audit rows are unnecessary here.
    configuration.set_flag('ambiguous_only', true);
    const result = JSON.parse(reflow_result(text, configuration, false));
    renderOcrReview(review, result.audit);
    return result.text.join('\n');
  };

  connectEditor({
    input: document.getElementById('input'),
    output: document.getElementById('output'),
    processButton: document.getElementById('process'),
    loadButton: document.getElementById('load-test-data'),
    rules: document.getElementById('rules'),
    status,
    settings,
  }, { reflow, rule_metadata });
} catch (error) {
  // If the module cannot load, leave the input available and give the reader a clear status.
  status.textContent = 'Reflower could not start.';
  console.error(error);
}
