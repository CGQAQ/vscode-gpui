import { regExpLeadsToEndlessLoop } from 'vs/base/common/strings.js';
import { URI } from 'vs/base/common/uri.js';
import {
  clearConfiguredLanguageAssociations, getLanguageIds, registerConfiguredLanguageAssociation,
  registerPlatformLanguageAssociation,
} from 'vs/editor/common/services/languagesAssociations.js';
import builtin from './languages.json' with { type: 'json' };

const names = new Map();

// Registration and priority use the same file matcher as Code - OSS.
function register(mode, report) {
  const [name] = Array.isArray(mode.aliases) ? mode.aliases : [];
  if (typeof name === 'string' && name) names.set(mode.id, name);
  const add = match => registerPlatformLanguageAssociation({
    id: mode.id, mime: mode.mimetypes?.[0] ?? 'text/x-' + mode.id, ...match,
  });
  for (const extension of mode.extensions ?? []) add({ extension });
  for (const filename of mode.filenames ?? []) add({ filename });
  for (const filepattern of mode.filenamePatterns ?? []) add({ filepattern });
  if (typeof mode.firstLine === 'string' && mode.firstLine) {
    try {
      const firstline = new RegExp(mode.firstLine.startsWith('^') ? mode.firstLine : '^' + mode.firstLine);
      if (!regExpLeadsToEndlessLoop(firstline)) add({ firstline });
    } catch (error) { report?.(error); }
  }
}
for (const mode of builtin) register(mode);

/** What the window needs to know about the languages of an extension. */
function described({ id, aliases, extensions, filenames, filenamePatterns, firstLine }) {
  const strings = list => Array.isArray(list) ? list.filter(item => typeof item === 'string') : undefined;
  return { id, aliases: strings(aliases), extensions: strings(extensions), filenames: strings(filenames),
    filenamePatterns: strings(filenamePatterns), firstLine: typeof firstLine === 'string' ? firstLine : undefined };
}

// Languages that extensions or settings gave to files.
const extra = new Set();

export function registerModes(extensions, configuration, languages, report) {
  const contributed = [];
  for (const { contributes, isBuiltin } of extensions) {
    for (const mode of contributes?.languages ?? []) {
      if (typeof mode?.id !== 'string' || !mode.id) continue;
      register(mode, report);
      extra.add(mode.id);
      if (!isBuiltin) contributed.push(described(mode));
    }
  }
  associate(configuration, languages);
  return contributed;
}

/** Follow `files.associations`. The workspace adds to the user's settings. */
export function associate({ userLocal, workspace }, languages) {
  clearConfiguredLanguageAssociations();
  for (const scope of [userLocal, workspace]) {
    const associations = scope.getValue('files.associations');
    for (const [filepattern, id] of Object.entries(associations ?? {})) {
      if (typeof id !== 'string' || !id) continue;
      languages.add(id);
      extra.add(id);
      registerConfiguredLanguageAssociation({ filepattern, id, mime: 'text/x-' + id });
    }
  }
}

export function detectMode(path, text = '') {
  const [id] = getLanguageIds(URI.file(path), text.slice(0, 1024).split(/\r?\n/, 1)[0]);
  if (id && id !== 'unknown') return id;
}

/** The window knows every other language itself. */
export function contributedMode(path, text) {
  const id = detectMode(path, text);
  if (extra.has(id)) return id;
}

/** What the window calls a language. */
export const languageName = id => names.get(id) ?? id;

/** The language of a file that no editor has opened. */
export const languageOf = (path, text) => detectMode(path, text) ?? 'plaintext';

/** The language of a file by its name alone. */
export const fileLanguage = path => languageOf(path);
