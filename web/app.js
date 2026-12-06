import { connectEditor } from './editor.js';

const status = document.getElementById('status');

try {
  // Load the compiler-generated module and let it instantiate its neighbouring .wasm file.
  const { default: init, ReflowOptions, reflow_text, rule_metadata } = await import('./pkg/reflower.js');
  await init();

  const settings = document.getElementById('settings');
  const configuration = new ReflowOptions();
  const flags = new Map(Array.from(settings.querySelectorAll('input[type="checkbox"]'), input => [input.name, input]));
  const reflow = text => {
    // DelSp only applies to flowed text. Preserve the checkbox value if the reader switches back to flowed input.
    flags.get('delsp').disabled = !flags.get('flowed').checked;
    for (const [name, input] of flags) {
      configuration.set_flag(name, input.checked && !input.disabled);
    }
    configuration.set_language(settings.querySelector('input[name="language"]:checked').value);
    return reflow_text(text, configuration);
  };

  connectEditor({
    input: document.getElementById('input'),
    output: document.getElementById('output'),
    aggressive: document.getElementById('aggressive'),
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
