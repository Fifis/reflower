// Synchronised scrolling of the input and output panes, after the manner of Meld and WinMerge: scrolling either pane
// scrolls the other to the corresponding place.
// Synchronised from reconciler/shared/ by sync-shared.sh: edit it here, never in an application's web/shared/.
//
// A pane's scroll position stands for a reference point in its text: the top edge when the pane is scrolled to the
// top, the bottom edge when it is scrolled to the bottom, and in between a point that moves down the visible area in
// proportion (reference = scrollTop / scroll range × scrollHeight), so that both panes reach their ends together.
// The point is carried to the other pane through correspondences, pairs of heights that show the same place in the
// two texts, by linear interpolation between neighbouring pairs; the other pane is then scrolled so that its own
// reference point lies there. With no correspondences but the two ends, the panes scroll in proportion, which suits
// ШиК and Ёпрст, whose output is the input with small changes. Reflower, whose output lines differ from the input's,
// names for each output line the input line on which it begins, and the two lines become a correspondence.
//
// The panes are linked only while they stand side by side; on a narrow screen, where they are stacked, each scrolls
// on its own. The ШиК interface, written in Rust, applies the proportional rule in src/ui.rs.

export function linkScrolling(input, output) {
  // For each output line, the one-based input line on which it begins, and the input text it describes; null while
  // the panes scroll in proportion. Correspondences in pixels are measured when first needed and kept until the
  // texts or the panes' widths change.
  let sourceLines = null;
  let alignedText = '';
  let pairs = null;
  let measuredFor = '';
  // The scroll position this module last gave each pane, so that the scroll event it causes is not carried back.
  const echoes = new Map();

  const sideBySide = () => input.getBoundingClientRect().right <= output.getBoundingClientRect().left;

  // The correspondences, from top to bottom, both heights strictly increasing; the two ends always among them.
  function correspondences() {
    const ends = [[0, 0], [input.scrollHeight, output.scrollHeight]];
    if (!sourceLines || input.value !== alignedText) return ends;
    const layout = [input.clientWidth, output.clientWidth, input.scrollHeight, output.scrollHeight].join();
    if (pairs && measuredFor === layout) return pairs;
    const inputTops = lineTops(input);
    const outputTops = lineTops(output);
    if (outputTops.length !== sourceLines.length) return ends;
    pairs = [[0, 0]];
    // Several output lines may begin on one input line (two sentences of one line); the first of them is kept.
    sourceLines.forEach((line, index) => {
      const pair = [inputTops[line - 1], outputTops[index]];
      const last = pairs[pairs.length - 1];
      if (pair[0] > last[0] && pair[1] > last[1]) pairs.push(pair);
    });
    const last = pairs[pairs.length - 1];
    if (ends[1][0] > last[0] && ends[1][1] > last[1]) pairs.push(ends[1]);
    measuredFor = layout;
    return pairs;
  }

  // Scroll `follower` to the place that corresponds to the reference point of `leader`.
  function follow(leader, follower, from, to) {
    const leaderRange = leader.scrollHeight - leader.clientHeight;
    const followerRange = follower.scrollHeight - follower.clientHeight;
    if (followerRange <= 0) return;
    const reference = leaderRange > 0 ? (leader.scrollTop / leaderRange) * leader.scrollHeight : 0;
    const height = carry(reference, correspondences(), from, to);
    const target = Math.min(followerRange, Math.max(0, (height / follower.scrollHeight) * followerRange));
    if (Math.abs(follower.scrollTop - target) < 1) return;
    follower.scrollTop = target;
    echoes.set(follower, follower.scrollTop);
  }

  function onScroll(leader, follower, from, to) {
    // The echo of a scroll this module made is not a reader's scroll: carrying it back would make the panes chase.
    const echo = echoes.get(leader);
    echoes.delete(leader);
    if (echo !== undefined && Math.abs(leader.scrollTop - echo) < 1) return;
    if (sideBySide()) follow(leader, follower, from, to);
  }
  input.addEventListener('scroll', () => onScroll(input, output, 0, 1), { passive: true });
  output.addEventListener('scroll', () => onScroll(output, input, 1, 0), { passive: true });

  return {
    // After a new result: `lines` (or nothing, for proportional scrolling) as described above; the output is then
    // brought to the place of the input that is in view.
    align(lines = null) {
      sourceLines = lines;
      alignedText = input.value;
      pairs = null;
      if (sideBySide()) follow(input, output, 0, 1);
    },
  };
}

// The height in the other text that corresponds to `height` in one text: `from` and `to` are 0 for the input and 1
// for the output, the indices into each correspondence.
function carry(height, pairs, from, to) {
  for (let index = 1; index < pairs.length; index += 1) {
    const below = pairs[index - 1];
    const above = pairs[index];
    if (height <= above[from] || index === pairs.length - 1) {
      const span = above[from] - below[from];
      const fraction = span > 0 ? Math.min(1, Math.max(0, (height - below[from]) / span)) : 0;
      return below[to] + fraction * (above[to] - below[to]);
    }
  }
  return 0;
}

// The top of each line of a text field, in pixels from the top of its scrolled content. A text field cannot report
// where its lines are drawn, so the lines are laid out on a hidden copy with the same width, padding, font, and
// wrapping, one block per line; an empty line holds a zero-width space so that it keeps its height.
const COPIED_STYLES = ['paddingTop', 'paddingRight', 'paddingBottom', 'paddingLeft', 'fontFamily', 'fontSize',
  'fontWeight', 'fontStyle', 'lineHeight', 'letterSpacing', 'wordSpacing', 'tabSize', 'whiteSpace', 'overflowWrap',
  'wordBreak', 'hyphens', 'fontKerning', 'fontFeatureSettings', 'fontVariantLigatures'];

function lineTops(field) {
  const style = getComputedStyle(field);
  const copy = document.createElement('div');
  for (const name of COPIED_STYLES) copy.style[name] = style[name];
  Object.assign(copy.style, {
    position: 'absolute', top: '0', left: '-100000px', visibility: 'hidden', boxSizing: 'border-box', border: '0',
    width: `${field.clientWidth}px`,
  });
  copy.setAttribute('aria-hidden', 'true');
  copy.lang = field.lang;
  for (const line of field.value.split('\n')) {
    const block = document.createElement('div');
    block.textContent = line === '' ? '​' : line;
    copy.append(block);
  }
  document.body.append(copy);
  const tops = Array.from(copy.children, block => block.offsetTop);
  copy.remove();
  return tops;
}
