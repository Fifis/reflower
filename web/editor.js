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

export function connectEditor(
  { input, output, aggressive, loadButton, rules, status, settings = aggressive },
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

  // Render the sample, then refresh when the input or an option changes.
  const updateOutput = () => { output.value = reflow(input.value, aggressive.checked); };
  updateOutput();
  input.addEventListener('input', updateOutput);
  settings.addEventListener('change', updateOutput);
  status.textContent = '';

  // Use the ordinary input event so the test text is reflowed with the options currently selected.
  loadButton.addEventListener('click', async () => {
    loadButton.disabled = true;
    status.textContent = 'Loading test data…';
    try {
      const response = await fetchData('./static/test.txt');
      if (!response.ok) throw new Error(`Test data request failed with HTTP ${response.status}.`);
      input.value = await response.text();
      input.dispatchEvent(new Event('input', { bubbles: true }));
      status.textContent = '';
    } catch {
      status.textContent = 'Could not load test data.';
    } finally {
      loadButton.disabled = false;
    }
  });
  loadButton.disabled = false;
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
