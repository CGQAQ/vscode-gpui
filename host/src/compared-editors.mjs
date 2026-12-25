// Which editor of an extension compares two files, as Code - OSS decides it.
// Must agree with the window, which decides the same for its own comparisons
// in `src/workbench/custom/choice.rs`.
import { comparedRank, comparesImages, isShown, matches } from './custom-editors.mjs';
import { hasTabs } from './uri-openers.mjs';

const rules = 'workbench.editorAssociations';

// The editors that settings name for a file. The longest pattern comes first.
function named(settings, key, { path, scheme }) {
  return Object.entries(settings.getValue(key) ?? {})
    .filter(([filenamePattern, id]) => typeof id === 'string' && matches(path, { selector: [{ filenamePattern }] }, scheme))
    .sort(([a], [b]) => b.length - a.length).map(([, id]) => id);
}

function choose(editors, settings, uri, binary) {
  const length = editor => Math.max(...editor.selector.filter(one => matches(uri.path, { selector: [one] }, uri.scheme))
    .map(one => one.filenamePattern.length));
  const [first] = editors.filter(editor => matches(uri.path, editor, uri.scheme))
    .map(editor => ({ id: editor.viewType, rank: comparedRank(editor), length: length(editor) }))
    .sort((a, b) => b.rank - a.rank || b.length - a.length);
  if (binary) return first?.id;
  for (const key of ['workbench.diffEditorAssociations', rules]) {
    for (const id of named(settings, key, uri)) {
      const editor = editors.find(({ viewType }) => viewType === id);
      if (editor && (key !== rules || comparedRank(editor))) return id;
      if (!editor && isShown(id)) return;
    }
  }
  if (first?.rank > 1) return first.id;
  // A picture is no text, so an editor that is only an option shows it too.
  if (first?.rank && !/\.svg$/i.test(uri.path) && comparesImages(settings, uri.path)) return first.id;
}

/**
 * The editor for a comparison, if it is one of an extension. Both sides need the
 * same one. `binary` says that there is no text to compare: then any editor for
 * the modified file is better than none.
 */
export function comparingEditor({ editors, settings, original, modified, binary }) {
  // Linux has no view for web pages.
  if (!hasTabs) return;
  const id = choose(editors, settings, modified, binary);
  return binary || !original || !id || choose(editors, settings, original) === id ? id : undefined;
}
