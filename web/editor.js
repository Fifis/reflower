export function renderOcrReview(panel, audit) {
  const entries = document.createDocumentFragment();
  for (const row of audit) {
    if (row.kind !== 'ocr' && !['O_PAGE_HEAD', 'O_COLUMN_LAYOUT', 'S_OCR_STOP'].includes(row.rule)) continue;
    const item = document.createElement('li');
    item.textContent = `Line ${row.line}, column ${row.column} · ${row.evidence}`;
    entries.append(item);
  }
  panel.hidden = !entries.hasChildNodes();
  panel.querySelector('ul').replaceChildren(entries);
}

// Interface text is kept here, apart from the processing logic, so that it can be localised in one place.
export const messages = {
  loadingTestData: 'Loading test data…',
  testDataFailed: 'Could not load test data.',
  stale: 'The input or options have changed. Press Process to update the output.',
  processingFailed: 'Processing failed. The input is unchanged.',
};

// Connect the editor controls. The output is computed only when the reader presses Process; `reflow` receives the
// input text and reads every option from the settings controls itself.
export function connectEditor(
  { input, output, processButton, loadButton, rules, status, settings },
  { reflow, rule_metadata, fetchData = fetch },
) {
  // The Rust rule table supplies both the order and the explanatory text shown in the browser.
  const ruleItems = JSON.parse(rule_metadata()).map(({ id, label, description }, index) => {
    const item = document.createElement('li');
    item.className = 'rule';
    item.tabIndex = 0;
    item.textContent = label ?? id;

    const tooltip = document.createElement('span');
    tooltip.id = `rule-description-${index + 1}`;
    tooltip.className = 'rule-description';
    tooltip.setAttribute('role', 'tooltip');
    tooltip.textContent = description;
    item.setAttribute('aria-describedby', tooltip.id);
    item.append(tooltip);
    return item;
  });
  rules.replaceChildren(...ruleItems);
  rules.parentElement.hidden = false;

  // Process on request only. A processing error clears the output, so that a stale result cannot be mistaken for
  // the reconstruction of the current input, and leaves the input untouched.
  processButton.addEventListener('click', () => {
    try {
      output.value = reflow(input.value);
      status.textContent = '';
    } catch (error) {
      output.value = '';
      status.textContent = messages.processingFailed;
      console.error(error);
    }
  });

  // Edits and option changes never recompute the output; they only warn that an existing result is out of date.
  const markStale = () => {
    if (output.value !== '') status.textContent = messages.stale;
  };
  input.addEventListener('input', markStale);
  settings.addEventListener('change', markStale);
  status.textContent = '';

  // Replace the input with the test passage and announce it through the ordinary input event, so that any earlier
  // output is marked stale. The reader then presses Process with the options currently selected.
  loadButton.addEventListener('click', async () => {
    loadButton.disabled = true;
    status.textContent = messages.loadingTestData;
    try {
      const response = await fetchData('./static/test.txt');
      if (!response.ok) throw new Error(`Test data request failed with HTTP ${response.status}.`);
      input.value = await response.text();
      status.textContent = '';
      input.dispatchEvent(new Event('input', { bubbles: true }));
    } catch {
      status.textContent = messages.testDataFailed;
    } finally {
      loadButton.disabled = false;
    }
  });
  loadButton.disabled = false;
  processButton.disabled = false;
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
