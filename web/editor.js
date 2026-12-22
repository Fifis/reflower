import { t } from './shared/i18n.js';
import { linkScrolling } from './shared/scroll.js';

// The OCR notices of the last run, in the summary: one item per glyph confusion, false stop, running head, or column
// layout, addressed by the source line and column. Evidence is inserted as text, never as markup.
export function renderOcrReview(panel, audit) {
  const entries = document.createDocumentFragment();
  for (const row of audit) {
    if (row.kind !== 'ocr' && !['O_PAGE_HEAD', 'O_COLUMN_LAYOUT', 'S_OCR_STOP'].includes(row.rule)) continue;
    const item = document.createElement('li');
    item.textContent = messages.ocrNotice(row.line, row.column, row.evidence);
    entries.append(item);
  }
  panel.hidden = !entries.hasChildNodes();
  panel.querySelector('ul').replaceChildren(entries);
}

// Interface text, looked up in the page's own catalogue (web/i18n/<locale>.json, keys msg.*,
// embedded at build time), so that this module holds no language. The rule identifiers and the engine's own evidence
// remain English in every interface language; so does a warning, unless its code (C3) has a catalogue entry.
export const messages = {
  get placeholder() { return t('placeholder'); },
  ready: count => t('ready', { count }),
  get loadingTestData() { return t('loading-test-data'); },
  testDataLoaded: characters => t('sample-loaded', { count: characters }),
  get testDataFailed() { return t('sample-failed'); },
  get stale() { return t('stale', { process: t('process') }); },
  get processingFailed() { return t('processing-failed'); },
  processed: (decisions, ambiguous, milliseconds) => t('processed', { decisions, ambiguous, milliseconds }),
  // A warning with a code (C3) is worded by the catalogue (msg.warning.<code>); without one, or with a code the
  // catalogue lacks, the engine's English text is shown.
  warning: (text, coded) => {
    const key = coded ? `warning.${coded.code}` : null;
    const worded = key ? t(key, coded.params) : key;
    return t('warning', { text: worded && worded !== key ? worded : text });
  },
  get copied() { return t('copied'); },
  get copyFailed() { return t('copy-failed'); },
  counts: (summary, characters, milliseconds) => t('counts', {
    paragraphs: summary.paragraphs, sentences: summary.sentences, decisions: summary.decisions,
    ambiguous: summary.ambiguous, characters, milliseconds,
  }),
  get firedRules() { return t('fired-rules'); },
  get noRules() { return t('no-rules'); },
  ocrNotice: (line, column, evidence) => t('ocr-notice', { line, column, evidence }),
};

// A rule's description in the page's language (catalogue key msg.rule.<ID>), else the English of data/rules.tsv that
// the engine supplies, so that a rule added to the engine without a translation still explains itself.
function describe(id, english) {
  const key = `rule.${id}`;
  const text = t(key);
  return text === key ? english : text;
}

// Summary lines of one run: the counts, then the rules that decided, most frequent first. The counts come from the
// engine's detailed result (`summary.by_rule`, counted before the audit is reduced to ambiguous rows). Each rule is a
// separate span whose tooltip is its catalogue description; equal counts keep the catalogue order.
export function renderSummary(panel, summary, catalogue, characters, milliseconds) {
  const counts = document.createElement('p');
  counts.textContent = messages.counts(summary, characters, milliseconds);

  const order = new Map(catalogue.map((rule, index) => [rule.id, index]));
  const fired = Object.entries(summary.by_rule ?? {})
    .sort(([a, x], [b, y]) => y - x || (order.get(a) ?? order.size) - (order.get(b) ?? order.size));
  const rules = document.createElement('p');
  if (fired.length === 0) {
    rules.textContent = messages.noRules;
  } else {
    rules.append(messages.firedRules);
    fired.forEach(([id, count], index) => {
      if (index > 0) rules.append('; ');
      const name = document.createElement('span');
      name.textContent = id;
      name.title = describe(id, catalogue[order.get(id)]?.description ?? '');
      rules.append(name, ` ×${count}`);
    });
    rules.append('.');
  }
  panel.replaceChildren(counts, rules);
}

// Connect the editor controls. The output is computed only when the reader presses Process or Ctrl+Enter in the input;
// `reflow` receives the input text and the reader's rule choices (`{ include, exclude }`), reads every other option
// from the settings controls itself, and returns `{ text, summary, warnings }`. `activeRules(include, exclude)` returns
// the IDs of the rules the current settings and those choices activate. `log` writes to the journal; it is given
// counts and timings, never the text.
export function connectEditor(
  { input, output, processButton, loadButton, copyButton, rules, restoreRules, report, settings },
  { reflow, rule_metadata, activeRules, log, fetchData = fetch,
    writeClipboard = text => navigator.clipboard.writeText(text), now = () => performance.now() },
) {
  // The Rust rule table supplies the order, the stages, and the English text; the page's catalogue, the translation.
  // Each rule is a checkbox labelled with its description, grouped by stage (`pass`) in the order in which the
  // stages first occur in the catalogue; the rule ID appears in a tooltip on hover or focus.
  const catalogue = JSON.parse(rule_metadata());
  const stages = new Map();
  for (const rule of catalogue) {
    if (!stages.has(rule.pass)) stages.set(rule.pass, []);
    stages.get(rule.pass).push(rule);
  }
  const boxes = new Map();
  const groups = Array.from(stages, ([pass, members]) => {
    const group = document.createElement('div');
    group.className = 'rule-group';
    group.setAttribute('role', 'group');
    const heading = document.createElement('h4');
    heading.id = `rule-group-${pass}`;
    heading.textContent = t(`rule-group.${pass}`);
    group.setAttribute('aria-labelledby', heading.id);
    group.append(heading);
    for (const { id, description } of members) {
      const box = document.createElement('input');
      box.type = 'checkbox';
      box.value = id;
      boxes.set(id, box);
      const tooltip = document.createElement('span');
      tooltip.id = `rule-id-${id}`;
      tooltip.className = 'rule-id';
      tooltip.setAttribute('role', 'tooltip');
      tooltip.textContent = id;
      const label = document.createElement('label');
      label.className = 'rule';
      label.setAttribute('aria-describedby', tooltip.id);
      label.append(box, ' ', describe(id, description), tooltip);
      group.append(label);
    }
    return group;
  });
  rules.replaceChildren(...groups);
  rules.parentElement.hidden = false;

  // The reader's choices are kept as departures from the defaults of the current settings: rule ID → true (include)
  // or false (exclude). A box the reader has not touched follows the settings. Which rules are active is asked of
  // the engine (`activeRules`), once without the choices for the defaults and once with them, so that the policies,
  // prerequisites, and required rule of data/rules.tsv are interpreted by petals.rs alone: a box shows whether its
  // rule will run, the required rule cannot be cleared, and a rule whose prerequisite will not run is greyed out.
  const choices = new Map();
  const petals = () => ({
    include: Array.from(choices).filter(([, on]) => on).map(([id]) => id),
    exclude: Array.from(choices).filter(([, on]) => !on).map(([id]) => id),
  });
  let defaults = new Set();
  const refreshRules = () => {
    try {
      defaults = new Set(activeRules([], []));
      const { include, exclude } = petals();
      const active = new Set(activeRules(include, exclude));
      for (const { id, required, requires } of catalogue) {
        const box = boxes.get(id);
        box.checked = active.has(id);
        box.disabled = required || (requires !== '' && !active.has(requires));
        box.parentElement.classList.toggle('chosen', choices.has(id));
      }
    } catch (error) {
      console.error(error);
    }
  };
  rules.addEventListener('change', event => {
    const id = event.target.value;
    if (event.target.checked === defaults.has(id)) choices.delete(id);
    else choices.set(id, event.target.checked);
    refreshRules();
    markStale();
  });
  restoreRules.addEventListener('click', () => {
    if (choices.size === 0) return;
    choices.clear();
    refreshRules();
    markStale();
  });
  // Any other control (settings, formats) may change the defaults; app.js's own handlers run first, on the target.
  document.addEventListener('change', event => {
    if (!rules.contains(event.target)) refreshRules();
  });
  refreshRules();

  // The input and output scroll together, line by line, as in Meld; after each run the output is aligned anew.
  const scrolling = linkScrolling(input, output);

  // Process on request only. A processing error clears the output, so that a stale result cannot be mistaken for
  // the reconstruction of the current input, and leaves the input untouched.
  const process = () => {
    const text = input.value;
    try {
      const started = now();
      const outcome = reflow(text, petals());
      // A number, not a string, so that the message writes the decimal separator of the page's locale.
      const milliseconds = Number((now() - started).toFixed(1));
      output.value = outcome.text;
      scrolling.align(outcome.sourceLines);
      renderSummary(report, outcome.summary, catalogue, Array.from(text).length, milliseconds);
      outcome.warnings.forEach((warning, index) => log(messages.warning(warning, outcome.warningCodes?.[index])));
      log(messages.processed(outcome.summary.decisions, outcome.summary.ambiguous, milliseconds));
    } catch (error) {
      output.value = '';
      scrolling.align();
      report.textContent = messages.processingFailed;
      log(messages.processingFailed);
      console.error(error);
    }
    output.classList.remove('stale');
    copyButton.disabled = output.value === '';
  };
  processButton.addEventListener('click', process);
  input.addEventListener('keydown', event => {
    if ((event.ctrlKey || event.metaKey) && event.key === 'Enter') {
      event.preventDefault();
      if (!processButton.disabled) process();
    }
  });

  // Edits and option changes never recompute the output; they dim an existing result and say so once in the journal.
  function markStale() {
    if (output.value === '' || output.classList.contains('stale')) return;
    output.classList.add('stale');
    log(messages.stale);
  }
  input.addEventListener('input', markStale);
  settings.addEventListener('change', markStale);

  // The whole result as plain text: the output field holds no markup, so its value is exactly what is copied.
  copyButton.addEventListener('click', async () => {
    try {
      await writeClipboard(output.value);
      log(messages.copied);
      // For a second the button says «Copied» in the accent colour and takes no click (triad.css, .copied); then it is
      // enabled again if there is still a result to copy.
      copyButton.disabled = true;
      copyButton.classList.add('copied');
      setTimeout(() => {
        copyButton.classList.remove('copied');
        copyButton.disabled = output.value === '';
      }, 1000);
    } catch {
      log(messages.copyFailed);
    }
  });

  // Replace the input with the test passage and announce it through the ordinary input event, so that any earlier
  // output is marked stale. The reader then presses Process with the options currently selected.
  loadButton.addEventListener('click', async () => {
    loadButton.disabled = true;
    log(messages.loadingTestData);
    try {
      // The French, Russian, and Ukrainian pages load their translation of the English test text.
      const translated = { fr: 'test-fr.txt', ru: 'test-ru.txt', uk: 'test-uk.txt' };
      const file = translated[document.documentElement.dataset.locale] ?? 'test.txt';
      const response = await fetchData(`./static/${file}`);
      if (!response.ok) throw new Error(`Test data request failed with HTTP ${response.status}.`);
      input.value = await response.text();
      log(messages.testDataLoaded(Array.from(input.value).length));
      input.dispatchEvent(new Event('input', { bubbles: true }));
    } catch {
      log(messages.testDataFailed);
    } finally {
      loadButton.disabled = false;
    }
  });
  report.textContent = messages.placeholder;
  loadButton.disabled = false;
  processButton.disabled = false;
  log(messages.ready(catalogue.length));
}

// ALTO records physical lines in XML document order. Use the complete spelling carried by the final HypPart1.
export function readAlto(xml) {
  const document = new DOMParser().parseFromString(xml, 'application/xml');
  if (document.getElementsByTagNameNS('*', 'parsererror').length) {
    throw new Error('Invalid ALTO XML.');
  }
  const lines = [];
  const sourceLines = [];
  const words = [];
  for (const [index, block] of Array.from(document.getElementsByTagNameNS('*', 'TextBlock')).entries()) {
    if (index > 0) lines.push('');
    for (const line of block.getElementsByTagNameNS('*', 'TextLine')) {
      const pieces = Array.from(line.children).filter(item => item.localName === 'String');
      const hyphens = Array.from(line.children).filter(item => item.localName === 'HYP');
      const hyphen = hyphens.at(-1)?.getAttribute('CONTENT') ?? '';
      lines.push(pieces.map(piece => piece.getAttribute('CONTENT') ?? '').join(' ') + hyphen.replaceAll('¬', '-'));

      // The line number includes preceding blank block separators, as required by the Rust source map.
      const last = pieces.at(-1);
      const full = last?.getAttribute('SUBS_CONTENT');
      if (last?.getAttribute('SUBS_TYPE') === 'HypPart1' && full !== null) {
        sourceLines.push(lines.length);
        words.push(full);
      }
    }
  }
  return { text: lines.join('\n'), sourceLines, words };
}
