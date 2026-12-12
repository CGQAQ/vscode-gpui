// Keep command objects (including opaque, converted arguments) in Code - OSS.
// Only provider/group/resource handles cross the native input boundary.
import { URI } from 'vs/base/common/uri.js';
import { basename, dirname, relative } from 'node:path';

function resource(root, [handle, source, , tooltip, strike, faded, , command]) {
  const uri = URI.revive(source);
  const path = uri.scheme === 'file' ? uri.fsPath : uri.path;
  const folder = root && root.scheme === uri.scheme && root.authority === uri.authority
    ? relative(root.fsPath, dirname(path)) : dirname(path);
  return { command, row: { handle, path, name: basename(path) || uri.toString(), folder,
    tooltip: [uri.scheme === 'file' ? path : uri.toString(), tooltip].filter(Boolean).join('\n'),
    strike: !!strike, faded: !!faded } };
}

function splice(provider, splices) {
  for (const [handle, edits] of splices) {
    const group = provider.groups.get(handle);
    if (!group) continue;
    // sortedDiff specifies *all* offsets relative to the previous snapshot.
    // Copy unchanged runs once, avoiding both shifted indices and ...args limits.
    const next = [];
    let start = 0;
    for (const [index, count, inserted] of edits) {
      while (start < index) next.push(group.items[start++]);
      for (const raw of inserted) next.push(resource(provider.root, raw));
      start += count;
    }
    while (start < group.items.length) next.push(group.items[start++]);
    group.items = next;
  }
}

export function createScm({ ext, activate, execute, send, dispatch }) {
  const providers = new Map();
  const api = ext.ExtHostSCM;
  function update(handle, change) {
    const p = providers.get(handle);
    if (!p) return;
    change(p);
    if (p.pending) return;
    p.pending = setImmediate(() => {
      p.pending = undefined;
      const groups = [];
      for (const g of p.groups.values()) {
        if (g.hideWhenEmpty && !g.items.length) continue;
        groups.push({ handle: g.handle, label: g.label, resources: g.items.map(item => item.row) });
      }
      const count = p.count ?? groups.reduce((n, g) => n + g.resources.length, 0);
      send({ type: 'scm', handle, provider: { label: p.label, root: p.root?.fsPath,
        groups, count, input: p.input, accept: p.accept?.title, commandVersion: p.commandVersion } });
    });
  }

  const service = {
    $registerSourceControl(handle, _parent, id, label, root) {
      providers.set(handle, { label: label || id, root: URI.revive(root), groups: new Map(),
        input: { text: '', placeholder: '', revision: 0, enabled: true, visible: true }, commandVersion: 0 });
      update(handle, () => {});
    },
    $unregisterSourceControl(handle) {
      clearImmediate(providers.get(handle)?.pending);
      providers.delete(handle);
      send({ type: 'scm', handle });
    },
    $updateSourceControl(handle, features) {
      update(handle, p => {
        if ('count' in features) p.count = features.count;
        // JSON RPC drops undefined keys. An empty feature delta can be an
        // unregistered command, so fail closed rather than invoke a stale one.
        if ('acceptInputCommand' in features || !Object.keys(features).length) {
          p.accept = features.acceptInputCommand;
          p.commandVersion++;
        }
        if ('commitTemplate' in features) {
          const text = features.commitTemplate ?? '';
          if ((!p.input.text || p.input.text === p.template) && p.input.text !== text) {
            p.input.text = text;
            p.input.revision++;
            dispatch(api.$onInputBoxValueChange(handle, text));
          }
          p.template = text;
        }
      });
    },
    $registerGroups(handle, groups, splices) {
      update(handle, p => {
        for (const [group, , label, features] of groups) {
          p.groups.set(group, { handle: group, label, ...features, items: [] });
        }
        splice(p, splices);
      });
    },
    $updateGroup(handle, group, features) {
      update(handle, p => Object.assign(p.groups.get(group) ?? {}, features));
    },
    $updateGroupLabel(handle, group, label) {
      update(handle, p => { const g = p.groups.get(group); if (g) g.label = label; });
    },
    $unregisterGroup(handle, group) { update(handle, p => p.groups.delete(group)); },
    $spliceResourceStates(handle, splices) { update(handle, p => splice(p, splices)); },
    $setInputBoxValue(handle, text) {
      update(handle, p => { p.input.text = text; p.input.revision++; });
    },
    $setInputBoxPlaceholder(handle, placeholder) { update(handle, p => { p.input.placeholder = placeholder; }); },
    $setInputBoxVisibility(handle, visible) { update(handle, p => { p.input.visible = visible; }); },
    $setInputBoxEnablement(handle, enabled) { update(handle, p => { p.input.enabled = enabled; }); },
  };

  async function action({ op, handle, group, resource, text, revision, commandVersion }) {
    if (op === 'open') {
      await activate('onView:workbench.scm');
      return activate('onView:workbench.view.scm');
    }
    if (op === 'select' && handle == null) return api.$setSelectedSourceControl(undefined);
    const p = providers.get(handle);
    if (!p) return;
    if (op === 'select') return api.$setSelectedSourceControl(handle);
    if (op === 'resource') {
      const item = p.groups.get(group)?.items.find(r => r.row.handle === resource);
      if (!item) return;
      // vscode.open/diff are converted by ExtHostSCM. Other commands stay with
      // the resource state and receive its original arguments + preserveFocus.
      if (item.command) return execute(item.command.id, item.command.arguments);
      return api.$executeResourceCommand(handle, group, resource, false);
    }
    if (!p.input.visible || !p.input.enabled || revision !== p.input.revision) return;
    if (op === 'input' && typeof text === 'string' && text !== p.input.text) {
      p.input.text = text;
      return api.$onInputBoxValueChange(handle, text);
    }
    if (op === 'accept' && p.accept && p.commandVersion === commandVersion && p.input.text === text) {
      return execute(p.accept.id, p.accept.arguments);
    }
  }
  return { service, action };
}
