import { extname } from 'node:path';
import languages from './file-languages.json' with { type: 'json' };
import { URI } from 'vs/base/common/uri.js';
import {
  getLanguageIds, registerConfiguredLanguageAssociation, registerPlatformLanguageAssociation,
} from 'vs/editor/common/services/languagesAssociations.js';

// Registration and priority use the same file matcher as Code - OSS.
export function registerModes(extensions, configuration, languages, report) {
  for (const extension of extensions) {
    for (const mode of extension.contributes?.languages ?? []) {
      if (!mode?.id) continue;
      const add = match => registerPlatformLanguageAssociation({
        id: mode.id, mime: mode.mimetypes?.[0] ?? 'text/x-' + mode.id, ...match,
      });
      for (const extension of mode.extensions ?? []) add({ extension });
      for (const filename of mode.filenames ?? []) add({ filename });
      for (const filepattern of mode.filenamePatterns ?? []) add({ filepattern });
      if (mode.firstLine) {
        try { add({ firstline: new RegExp('^(?:' + mode.firstLine + ')') }); }
        catch (error) { report(error); }
      }
    }
  }
  for (const scope of [configuration.userLocal, configuration.workspace]) {
    const associations = scope.getValue('files.associations');
    for (const [filepattern, id] of Object.entries(associations ?? {})) {
      if (typeof id !== 'string' || !id) continue;
      languages.add(id);
      registerConfiguredLanguageAssociation({ filepattern, id, mime: 'text/x-' + id });
    }
  }
}

export function detectMode(path, text) {
  const [id] = getLanguageIds(URI.file(path), text.slice(0, 1024).split(/\r?\n/, 1)[0]);
  if (id && id !== 'unknown') return id;
}

/** The language of a file that no editor has opened. */
export function languageOf(path, text) {
  const extension = extname(path).slice(1).toLowerCase();
  return detectMode(path, text) ?? (Object.hasOwn(languages, extension) ? languages[extension] : 'plaintext');
}
