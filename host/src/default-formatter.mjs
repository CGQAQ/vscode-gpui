// Decides which of several formatters works on a file, and asks for it.
import { ConfigurationTarget } from 'vs/platform/configuration/common/configuration.js';
import { URI } from 'vs/base/common/uri.js';
import { documentSettings } from './settings.mjs';
import { containingFolder } from './workspace.mjs';

const KEY = 'editor.defaultFormatter';

function languageNames(extensions) {
  const names = new Map();
  for (const { contributes } of extensions) {
    if (!Array.isArray(contributes?.languages)) continue;
    for (const mode of contributes.languages) {
      const name = mode?.aliases?.[0];
      if (typeof mode?.id === 'string' && typeof name === 'string' && name) names.set(mode.id, name);
    }
  }
  return names;
}

// `formatters` are { owner, label } in the order of preference. The answers
// are positions in that list.
export function createDefaultFormatter({ extensions, configuration, update, request, confirm }) {
  const names = languageNames(extensions);
  const languageName = doc => names.get(doc.languageId) ?? doc.languageId;
  const configured = doc => {
    const value = documentSettings(configuration, doc).getValue(KEY);
    return typeof value === 'string' && value ? value : undefined;
  };
  const same = (a, b) => a?.toLowerCase() === b?.toLowerCase();

  // The position of the formatter to use, or the reason why there is none.
  function analyze(doc, formatters, part = false) {
    const id = configured(doc);
    if (id) {
      const index = formatters.findIndex(item => same(item.owner, id));
      if (index >= 0) return { index };
      const extension = extensions.find(item => same(item.identifier.value, id));
      const name = extension && (extension.displayName || extension.name);
      if (!extension) return { problem: `Extension '${id}' is configured as formatter but not available. Select a different default formatter to continue.` };
      return { problem: part
        ? `Extension '${name}' is configured as formatter but it can only format '${languageName(doc)}'-files as a whole, not selections or parts of it.`
        : `Extension '${name}' is configured as formatter but it cannot format '${languageName(doc)}'-files` };
    }
    if (formatters.length === 1) return { index: 0 };
    return { problem: `There are multiple formatters for '${languageName(doc)}' files. One of them should be configured as default formatter.` };
  }

  async function pick(placeholder, items, active) {
    const options = { keepOrder: true, ...(active >= 0 && { active }) };
    const { ok, value } = await request({ type: 'pick', placeholder, items, options });
    return ok && Number.isInteger(value) && items.some(item => item.handle === value) ? value : undefined;
  }

  // Change the setting for the language, where it is set now.
  function save(doc, owner) {
    if (same(configured(doc), owner)) return;
    const { folders, workspace } = configuration;
    const folder = containingFolder(folders.map(([uri, model]) => ({ uri, model })), doc.path);
    const has = model => model?.override(doc.languageId).getValue(KEY) !== undefined;
    const target = has(folder?.model) ? ConfigurationTarget.WORKSPACE_FOLDER
      : has(workspace) ? ConfigurationTarget.WORKSPACE : ConfigurationTarget.USER;
    return update(target, KEY, owner, { resource: URI.file(doc.path), overrideIdentifier: doc.languageId }, true);
  }

  async function choose(doc, formatters) {
    const items = formatters.map(({ owner, label }, handle) => ({ handle, label: label || owner, description: owner }));
    const index = await pick(`Select a default formatter for '${languageName(doc)}' files`, items);
    if (index === undefined) return;
    await save(doc, formatters[index].owner);
    return index;
  }

  return {
    analyze, choose,
    // For a command. A question offers to set the default formatter.
    async select(doc, formatters, part) {
      const { index, problem } = analyze(doc, formatters, part);
      if (problem === undefined) return index;
      const buttons = [{ handle: 0, title: '&&Configure...' }];
      if (await confirm('info', 'Configure Default Formatter', problem, buttons) !== 0) return;
      return choose(doc, formatters);
    },
    async selectOnce(doc, formatters) {
      const id = configured(doc);
      const items = formatters.map(({ owner, label }, handle) => ({
        handle, label: label || owner, ...(same(owner, id) && { description: '(default)' }),
      }));
      const last = formatters.length;
      const index = await pick('Select a formatter', [...items, { handle: last, label: 'Configure Default Formatter...' }],
        items.findIndex(item => item.description));
      if (index !== last) return index;
      await choose(doc, formatters);
    },
  };
}
