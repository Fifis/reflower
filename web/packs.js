// Dictionary packs fetched on demand (reconciler/UNIFY.md §5.4, steps D1 and D9).
//
// The British and American dictionaries are compiled into the WebAssembly module. Every further language comes as a
// pack: a Hunspell pair, and optionally hyphenation patterns, served as static files from this application's own
// packs/ folder and fetched only when the reader chooses that dictionary, so that the module does not grow by
// megabytes per language. The contents go to the engine through ReflowOptions.set_hunspell_dictionary and
// set_hyphenation; nothing is sent anywhere.
//
// packs/packs.json lists them:
//   {"packs": [{"tag": "de-DE", "label": {"en": "German", "ru": "немецкий", …}, "licence": "…",
//               "dictionary": "de-DE/de_DE.dic", "affixes": "de-DE/de_DE.aff", "hyphenation": "de-DE/hyph.txt"}]}
// Paths are relative to packs/; "hyphenation" may be omitted. A pack whose licence has not been checked and recorded
// does not belong in the list. Malformed entries are skipped with a console warning rather than stopping the page.

// The valid entries of the pack list at `base` + packs.json; none if the list is missing or unreadable.
export async function listPacks(base = 'packs/') {
  let manifest;
  try {
    const response = await fetch(new URL('packs.json', new URL(base, document.baseURI)));
    if (!response.ok) return [];
    manifest = await response.json();
  } catch (error) {
    console.warn('Dictionary pack list unreadable:', error);
    return [];
  }
  const packs = [];
  for (const entry of Array.isArray(manifest?.packs) ? manifest.packs : []) {
    const named = ['tag', 'dictionary', 'affixes', 'licence']
      .every(key => typeof entry?.[key] === 'string' && entry[key] !== '');
    const hyphenation = entry?.hyphenation === undefined || typeof entry.hyphenation === 'string';
    if (named && hyphenation && !['en-GB', 'en-US', 'NONE'].includes(entry.tag)) {
      packs.push({ ...entry, base });
    } else {
      console.warn('Dictionary pack entry skipped:', entry);
    }
  }
  return packs;
}

// The pack's name in the page's language, else in English, else its tag.
export function packLabel(pack, locale) {
  return pack.label?.[locale] ?? pack.label?.en ?? pack.tag;
}

// Add one radio button per pack to the dictionary fieldset, before `before` (the generic choice, which stays last) or
// at the end when it is absent. Text is inserted as text.
export function addPackChoices(fieldset, packs, locale, before = null) {
  for (const pack of packs) {
    const input = document.createElement('input');
    input.type = 'radio';
    input.name = 'language';
    input.value = pack.tag;
    const label = document.createElement('label');
    label.append(input, ' ', packLabel(pack, locale));
    fieldset.insertBefore(label, before);
  }
}

// One fetch per pack and page: a second request for the same pack, even while the first is under way, shares it.
const loads = new Map();

// The pack's files as text: {dictionary, affixes, hyphenation} (hyphenation null when the pack has none).
export function loadPack(pack) {
  if (!loads.has(pack.tag)) {
    const read = async path => {
      const response = await fetch(new URL(path, new URL(pack.base, document.baseURI)));
      if (!response.ok) throw new Error(`${path}: HTTP ${response.status}`);
      return response.text();
    };
    const files = [read(pack.dictionary), read(pack.affixes), pack.hyphenation ? read(pack.hyphenation) : null];
    const load = Promise.all(files)
      .then(([dictionary, affixes, hyphenation]) => ({ dictionary, affixes, hyphenation }));
    // A failed load is forgotten, so that choosing the pack again retries it.
    load.catch(() => loads.delete(pack.tag));
    loads.set(pack.tag, load);
  }
  return loads.get(pack.tag);
}
