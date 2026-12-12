import { basename, dirname, parse, relative } from 'node:path';
import { Placeholder, TextmateSnippet, Variable } from 'vs/editor/contrib/snippet/browser/snippetParser.js';
import {
  RandomBasedVariableResolver, TimeBasedVariableResolver, WorkspaceBasedVariableResolver,
} from 'vs/editor/contrib/snippet/browser/snippetVariables.js';
import { containingFolder } from './workspace.mjs';
import { CheckedParser, timedRender, transformVariable } from './snippet-transforms.mjs';

const lf = text => text.replace(/\r\n|\r/g, '\n');
const maxBytes = 16 * 1024 * 1024;

// The parser clones linked defaults before returning. Count the cloned
// markers as they are attached, so recursive references cannot build an
// unbounded tree before we get a chance to check the rendered byte count.
class BoundedSnippet extends TextmateSnippet {
  remaining = 32768;
  replace(child, replacements) {
    const count = marker => {
      if (--this.remaining < 0) throw new Error('Snippet contains too many linked markers');
      if (marker.transform) count(marker.transform);
      for (const nested of marker.children) count(nested);
    };
    for (const marker of replacements) count(marker);
    super.replace(child, replacements);
  }
}

function validate(template) {
  if (Buffer.byteLength(template) > 1024 * 1024 || !template.isWellFormed() || template.includes('\0')) {
    throw new Error('Invalid or oversized snippet template');
  }
  let markers = 0;
  for (const _ of template.matchAll(/\$(?=[\w{])/g)) {
    if (++markers > 4096) throw new Error('Snippet contains too many markers');
  }
  return markers;
}

function comments(language) {
  switch (language) {
    case 'javascript': case 'javascriptreact': case 'typescript': case 'typescriptreact':
    case 'c': case 'cpp': case 'csharp': case 'java': case 'go': case 'rust': case 'swift':
    case 'jsonc': case 'scss': case 'less': case 'php': case 'kotlin':
      return ['//', '/*', '*/'];
    case 'python': case 'ruby': case 'shellscript': case 'yaml': case 'toml': case 'dockerfile':
      return ['#'];
    case 'html': case 'xml': case 'markdown': return [undefined, '<!--', '-->'];
    case 'css': return [undefined, '/*', '*/'];
    case 'sql': return ['--', '/*', '*/'];
    default: return [];
  }
}

function variables({ path, lineIndex, currentLine, currentWord, cursorIndex = 0, workspace, languageId }) {
  const folder = workspace && path && containingFolder(workspace.folders, path);
  const [LINE_COMMENT, BLOCK_COMMENT_START, BLOCK_COMMENT_END] = comments(languageId);
  return {
    LINE_COMMENT, BLOCK_COMMENT_START, BLOCK_COMMENT_END,
    CURSOR_INDEX: String(cursorIndex),
    CURSOR_NUMBER: String(cursorIndex + 1),
    TM_CURRENT_WORD: currentWord,
    RELATIVE_FILEPATH: folder ? relative(folder.uri.fsPath, path) : path,
    TM_FILENAME: path && basename(path),
    TM_FILENAME_BASE: path && parse(path).name,
    TM_FILEPATH: path,
    TM_DIRECTORY: path && dirname(path),
    TM_DIRECTORY_BASE: path && basename(dirname(path)),
    TM_CURRENT_LINE: currentLine,
    TM_LINE_INDEX: lineIndex == null ? undefined : String(lineIndex),
    TM_LINE_NUMBER: lineIndex == null ? undefined : String(lineIndex + 1),
  };
}

export function expandSnippet(template, context = {}) {
  return expandFragments([{ template, context }]);
}

// A workspace edit can put one field in several noncontiguous ranges. Parse
// into a single tree for forward references and linked defaults. The boundary
// objects separate fragments even when their first and last nodes are text.
// Literal gaps never pass through the snippet parser.
export function expandFragments(fragments) {
  if (fragments.length > 512) throw new Error('Too many snippet edits');
  const parser = new CheckedParser();
  const snippet = new BoundedSnippet();
  const boundaries = new Map();
  let markers = 0;
  for (const fragment of fragments) {
    const { template } = fragment;
    markers += validate(template);
    if (markers > 4096) throw new Error('Too many snippet markers');
    const boundary = new Variable('');
    boundaries.set(boundary, fragment);
    snippet.appendChild(boundary);
    parser.parseFragment(lf(template), snippet);
  }
  parser.ensureFinalTabstop(snippet, true, true);

  const render = () => renderSnippet(snippet, boundaries);
  return parser.hasTransforms ? timedRender(render, fragments[0].context.deadline) : render();
}

function renderSnippet(snippet, boundaries) {
  let selection, values, indent, workspace;
  const time = new TimeBasedVariableResolver();
  const random = new RandomBasedVariableResolver();
  const defaults = new Map();
  const parts = [];
  const tabstops = [];
  const seen = new Set();
  let choiceBudget = 64 * 1024;
  function addChoices(stop, choice) {
    if (!stop.index || seen.has(stop.index)) return;
    seen.add(stop.index);
    if (!choice || choice.options.length < 2 || choice.options.length > 128) return;
    // Code - OSS has decoded escaped commas, pipes and backslashes. Keep
    // the full set or omit it, leaving the first option as editable text.
    const choices = [];
    let size = 0;
    for (const { value } of choice.options) {
      const length = Buffer.byteLength(value);
      size += length;
      if (length > 1024 || size > choiceBudget || /[\r\n\u0085\u2028\u2029]/.test(value)) return;
      choices.push(value);
    }
    choiceBudget -= size;
    stop.choices = choices;
  }

  let offset = 0, bytes = 0, valid = true, final = false;
  let whitespace = '', leading = true;
  function padded(value, padding) {
    let size = Buffer.byteLength(value);
    if (padding && value.includes('\n')) {
      for (let i = value.indexOf('\n'); i >= 0; i = value.indexOf('\n', i + 1)) {
        size += padding.length; // Only spaces and tabs.
        if (size > maxBytes) throw new Error('Expanded snippet exceeds 16 MiB');
      }
      value = value.replace(/\n/g, '\n' + padding);
    }
    return value;
  }
  function append(value, padding) {
    if (padding) value = padded(value, padding);
    bytes += Buffer.byteLength(value);
    if (bytes > maxBytes) throw new Error('Expanded snippet exceeds 16 MiB');
    const lineStart = value.lastIndexOf('\n') + 1;
    if (lineStart) {
      whitespace = '';
      leading = true;
    }
    if (leading) {
      const spaces = /^[ \t]*/.exec(value.slice(lineStart))[0];
      whitespace += spaces;
      leading = lineStart + spaces.length === value.length;
    }
    parts.push(value);
    offset += value.length;
  }

  // Render once, recording UTF-16 spans after all substitutions and
  // indentation. Insert selection text literally, never as snippet syntax.
  function render(marker, nested = false) {
    if (marker instanceof Variable) {
      let value;
      if (marker.name === 'TM_SELECTED_TEXT' || marker.name === 'SELECTION') {
        // Pad before matching, without duplicating the original indentation.
        if (selection) value = padded(selection, whitespace.startsWith(indent) ? whitespace.slice(indent.length) : whitespace);
      } else if (Object.hasOwn(values, marker.name)) {
        value = values[marker.name];
      } else {
        value = time.resolve(marker) ?? random.resolve(marker) ?? workspace?.resolve(marker);
      }
      if (marker.transform) value = transformVariable(marker.transform, value ?? '', maxBytes - bytes);
      if (value !== undefined) return append(value);
    } else if (marker.transform) {
      // A live placeholder transform needs to run after leaving the field.
      valid = false;
    }
    let stop;
    if (valid && marker instanceof Placeholder) {
      const { index } = marker;
      if (nested || tabstops.length >= 512 || !Number.isSafeInteger(index) || index > 0xffff_ffff || (index === 0 && final)) {
        valid = false;
      } else {
        if (index === 0) final = true;
        stop = { index, start: offset };
        addChoices(stop, marker.choice);
        tabstops.push(stop);
      }
    }
    // Do not regenerate a random or context-dependent default on every
    // linked occurrence. The native editor expects identical initial spans.
    if (stop?.index && defaults.has(stop.index)) {
      append(defaults.get(stop.index));
      stop.end = offset;
      return;
    }
    const first = parts.length;
    if (marker.len()) append(marker.toString(), indent);
    for (const child of marker.children) render(child, nested || marker instanceof Placeholder);
    if (valid && stop?.index) defaults.set(stop.index, parts.slice(first).join(''));
    if (stop) stop.end = offset;
  }
  for (const child of snippet.children) {
    const fragment = boundaries.get(child);
    if (fragment) {
      const { before, context } = fragment;
      if (before) append(lf(before));
      indent = context.indent ?? '';
      whitespace = indent;
      leading = true;
      selection = context.selectedText ? lf(context.selectedText) : undefined;
      values = variables(context);
      const layout = context.workspace;
      workspace = layout && new WorkspaceBasedVariableResolver({
        getWorkspace: () => ({ ...layout, uri: layout.folders.length === 1 ? layout.folders[0].uri : undefined }),
      });
    } else {
      render(child);
    }
  }
  const text = parts.join('');
  return valid && final ? { text, tabstops } : { text };
}

// Convert the insertion point only once, after earlier edits (e.g. imports)
// have been included. JavaScript string offsets already count UTF-16 units.
export function absoluteTabstops(tabstops, text, insertion = text.length) {
  if (!tabstops) return undefined;
  const base = text.slice(0, insertion).replace(/\r\n/g, '\n').length;
  return tabstops.map(stop => ({ ...stop, start: base + stop.start, end: base + stop.end }));
}
