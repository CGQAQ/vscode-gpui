// Snippet files often name a field without a number.
import { Placeholder, SnippetParser, Text, Variable } from 'vs/editor/contrib/snippet/browser/snippetParser.js';
import { KnownSnippetVariableNames } from 'vs/editor/contrib/snippet/browser/snippetVariables.js';

const known = name => Object.hasOwn(KnownSnippetVariableNames, name);

/**
 * As in Code OSS, `${name}` is a field with this text unless a variable has the
 * name. The same name is the same field everywhere.
 */
export function withFields(body) {
  if (![...body.matchAll(/\$\{?([A-Za-z_]\w*)/g)].some(([, name]) => !known(name))) return body;
  const snippet = new SnippetParser().parse(body, false);
  const fields = new Map();
  let last = Math.max(0, ...snippet.placeholders.map(({ index }) => index)), changed = false;
  // Those of the outer texts get their numbers first.
  const markers = [...snippet.children];
  for (const marker of markers) {
    if (!(marker instanceof Variable)) {
      markers.push(...marker.children);
    } else if (!marker.children.length && !known(marker.name)) {
      if (!fields.has(marker.name)) fields.set(marker.name, ++last);
      const field = new Placeholder(fields.get(marker.name));
      snippet.replace(marker, [field.appendChild(new Text(marker.name))]);
      changed = true;
    }
  }
  return changed ? snippet.toTextmateString() : body;
}
