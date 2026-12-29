// A suggestion that gives a word another name can change it everywhere. Only
// an extension that suggests edits knows whether the user means that.
import { timeout } from 'vs/base/common/async.js';
import { randomUUID } from 'node:crypto';
import { say } from './words.mjs';

const asks = 'github.copilot.nes.prepareRename';
const patience = 100;

export function createFoundNames({ registry, providers, execute, applyEdits, renameEdits }) {
  return {
    async allows(doc, { uri, position }, { old, name }) {
      if (!providers(registry, doc).length) return false;
      const asked = Promise.resolve(execute(asks, [uri, position, old, name, randomUUID(), undefined])).catch(() => {});
      const answer = await Promise.race([asked, timeout(patience)]);
      return ['yes', 'maybe'].includes(answer?.canRename ?? answer);
    },

    async apply(doc, { uri, position, name }) {
      const { edits } = await renameEdits(providers(registry, doc), uri, position, name);
      return applyEdits(edits, undefined, undefined, { refactoring: true, title: say('Rename') });
    },
  };
}
