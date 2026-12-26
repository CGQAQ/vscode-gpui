import { URI } from 'vs/base/common/uri.js';
import { isUntitled, keyOf, resourceOf } from './texts.mjs';

// GPUI alone selects local destinations. The prompt can outlive a document,
// so identify the model and revision, not just a path or active editor.
export function workspaceSaves({ docs, notebooks, custom, saveAsPrompt, report }) {
  return {
    async $save(resource, options) {
      if (docs.saves.participant()) return;
      const uri = URI.revive(resource);
      const local = docs.owns(uri);
      const path = local ? keyOf(uri) : 'virtual:' + uri.toString();
      const page = custom.saveTarget(keyOf(uri));
      const provider = page ?? notebooks.providedTarget(uri) ?? (local && notebooks.saveTarget(path));
      try {
        if (notebooks.untitled(uri)) return await notebooks.saveUntitled(uri);
        if (uri.scheme === 'untitled' && !local && !page) return await docs.virtual.saveDraft(docs.editorDocument(path), options?.saveAs);
        if (!options?.saveAs && !isUntitled(keyOf(uri))) {
          const ok = provider ? await provider.save() : await docs.save(path, true);
          return ok ? uri : undefined;
        }
        const doc = docs.editorDocument(path);
        const target = provider?.target ?? (doc && (local
          ? { kind: 'text', path, version: doc.version }
          : { kind: 'virtual', uri: uri.toString(), model: doc.model, version: doc.version }));
        if (!target) return;
        const { ok, value } = await saveAsPrompt(target);
        if (!ok || !value?.path) return;
        // For notebook and binary resources a validated path is only the
        // first step. Return the URI after the provider and native handoff.
        if (provider && !await provider.save(value.action)) return;
        return resourceOf(value.path);
      } catch (error) {
        report(error);
      }
    },
    async $saveAll(includeUntitled) {
      if (docs.saves.participant()) return false;
      try {
        if (!await docs.saveAll()) return false;
        for (const provider of [...notebooks.dirtyTargets(), ...custom.dirtyTargets()]) {
          if (!await provider.save()) return false;
        }
        if (includeUntitled) {
          if (!await notebooks.saveUntitledAll()) return false;
          for (const { target, save } of custom.untitledTargets()) {
            const { ok, value } = await saveAsPrompt(target);
            if (!ok || !value?.path || !await save(value.action)) return false;
          }
          for (const draft of docs.virtual.dirtyDrafts()) {
            if (!await docs.virtual.saveDraft(draft)) return false;
          }
        }
        // Native drafts created by File > New have no extension-host model.
        return !includeUntitled || (await saveAsPrompt({ kind: 'untitled' })).ok;
      } catch (error) {
        report(error);
        return false;
      }
    },
  };
}
