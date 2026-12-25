// Keep command objects (including opaque, converted arguments) in Code - OSS.
// Only provider/group/resource handles cross the native input boundary.
import { createScmHistory } from './scm-history.mjs';
import { createScmValidation } from './scm-validation.mjs';
import { createScmDiff } from './scm-diff.mjs';
import { iconPicture, statusLabel } from './item-icons.mjs';
import { createScmMenus, scmArguments } from './scm-menus.mjs';
import { createScmLists, isCompared } from './scm-lists.mjs';
import { messageRows } from './message-rows.mjs';
import { URI } from 'vs/base/common/uri.js';
import { basename, dirname, relative } from 'node:path';

function resource(root, [handle, source, icons, tooltip, strike, faded, contextValue, command, original, modified]) {
  const uri = URI.revive(source);
  const path = uri.scheme === 'file' ? uri.fsPath : uri.path;
  const folder = root && root.scheme === uri.scheme && root.authority === uri.authority
    ? relative(root.fsPath, dirname(path)) : dirname(path);
  const sides = [original, modified].map(side => URI.revive(side)?.toString());
  // The first one is for light themes, the second one for dark themes.
  const looks = icons?.some(Boolean) ? icons.map(icon => iconPicture(icon) ?? null) : undefined;
  return { uri, command, contextValue, sides, row: { handle, path, name: basename(path) || uri.toString(), folder,
    tooltip: [uri.scheme === 'file' ? path : uri.toString(), tooltip].filter(Boolean).join('\n'),
    strike: !!strike, faded: !!faded, icons: looks } };
}

// What opens a file or a comparison can leave the focus in the list. Options
// of the command itself come first.
const openers = new Map([['_workbench.open', 1], ['_workbench.diff', 3]]);
function focusing({ id, arguments: args = [] }, preserveFocus) {
  if (!preserveFocus || !openers.has(id)) return args;
  const place = openers.get(id);
  const [column, options] = Array.isArray(args[place]) ? args[place] : [args[place]?.position, args[place]];
  args = [...args];
  args[place] = [column, { preserveFocus, ...options }];
  return args;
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

export function createScm({ ext, activate, execute, send, dispatch, menus, places, docs, diff, multiDiff, request, watchEditors }) {
  const providers = new Map();
  const api = ext.ExtHostSCM;
  const history = createScmHistory({ api, providers, request, execute });
  const validation = createScmValidation({ providers, api, send });
  const lists = createScmLists({ providers, open: multiDiff.open, send });
  const quick = createScmDiff({ ext, docs, request, send, diff, providers, watchEditors, dispatch, places });
  const runInField = messageRows({ places, providers, send });
  function update(handle, change) {
    const p = providers.get(handle);
    if (!p) return;
    change(p);
    quick.invalidate();
    if (p.pending) return;
    p.pending = setImmediate(() => {
      p.pending = undefined;
      const groups = [];
      const table = createScmMenus(p, menus);
      for (const g of p.groups.values()) {
        if (g.hideWhenEmpty && !g.items.length) continue;
        groups.push(table.group(g));
      }
      p.buildMenus = table.build;
      const actions = p.buildMenus();
      p.previousMenus = JSON.stringify(actions);
      const count = p.count ?? groups.reduce((n, g) => n + g.resources.length, 0);
      const status = p.status.map(c => ({ ...statusLabel(c.title, p.label), tooltip: c.tooltip }));
      send({ type: 'scm', handle, provider: { label: p.label, root: p.root?.fsPath,
        primary: p.primary?.label, secondary: p.secondary?.label, diffVersion: p.diffVersion,
        status, statusVersion: p.statusVersion,
        hasHistoryProvider: !!p.hasHistoryProvider, hasArtifactProvider: !!p.hasArtifactProvider,
        groups, count, actions, input: p.input, accept: p.accept?.title, commandVersion: p.commandVersion } });
      lists.update();
    });
  }

  const service = {
    ...history.service,
    ...validation.service,
    $registerSourceControl(handle, _parent, id, label, root) {
      providers.set(handle, { id, handle, diffVersion: 0, status: [], statusVersion: 0, label: label || id, root: URI.revive(root), groups: new Map(),
        input: { text: '', placeholder: '', revision: 0, enabled: true, visible: true }, commandVersion: 0 });
      update(handle, () => {});
    },
    $unregisterSourceControl(handle) {
      const provider = providers.get(handle);
      if (provider) history.cancel(provider);
      validation.cancel(provider);
      clearImmediate(provider?.pending);
      providers.delete(handle);
      quick.info.schedule(true);
      quick.invalidate();
      send({ type: 'scm', handle });
    },
    $updateSourceControl(handle, features) {
      update(handle, p => {
        history.update(p, features);
        quick.update(handle, p, features);
        if ('statusBarCommands' in features) {
          p.status = features.statusBarCommands ?? [];
          p.statusVersion++;
        }
        if ('contextValue' in features) p.contextValue = features.contextValue;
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
            validation.refresh(p);
            dispatch(api.$onInputBoxValueChange(handle, text));
          }
          p.template = text;
        }
      });
    },
    $registerGroups(handle, groups, splices) {
      update(handle, p => {
        for (const [group, id, label, features, multiDiffEditorEnableViewChanges] of groups) {
          p.groups.set(group, { handle: group, id, label, multiDiffEditorEnableViewChanges, ...features, items: [] });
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
    $spliceResourceStates(handle, splices) {
      update(handle, p => splice(p, splices));
      quick.info.schedule(true);
    },
    $setInputBoxValue(handle, text) {
      update(handle, p => { p.input.text = text; p.input.revision++; validation.refresh(p); });
    },
    $setInputBoxPlaceholder(handle, placeholder) { update(handle, p => { p.input.placeholder = placeholder; }); },
    $setInputBoxVisibility(handle, visible) { update(handle, p => { p.input.visible = visible; validation.refresh(p, p.input.cursor); }); },
    $setInputBoxEnablement(handle, enabled) { update(handle, p => { p.input.enabled = enabled; validation.refresh(p, p.input.cursor); }); },
  };

  async function action(event) {
    const { op, handle, group, resource, text, revision, commandVersion } = event;
    if (op === 'open' || op === 'compare') {
      await activate('onView:workbench.scm');
      await activate('onView:workbench.view.scm');
      if (op === 'compare') return quick.active();
      return;
    }
    if (op === 'select' && handle == null) return api.$setSelectedSourceControl(undefined);
    const p = providers.get(handle);
    if (!p) return;
    if (op === 'select') return api.$setSelectedSourceControl(handle);
    if (op === 'history' || op === 'artifacts') return history.open(p, op);
    if (op === 'menu') {
      const args = scmArguments(p, event, menus);
      if (args) return execute(event.command, args);
      return;
    }
    if (op === 'status') {
      const command = Number.isInteger(event.index) && p.status[event.index];
      if (command?.id && p.statusVersion === event.statusVersion) return execute(command.id, command.arguments);
      return;
    }
    if (op === 'resource' || op === 'diff' || op === 'several') {
      const item = p.groups.get(group)?.items.find(r => r.row.handle === resource);
      if (!item) return;
      if (op === 'diff') return quick.resource(p, item, event);
      if (op === 'several' && p.root && isCompared(item) && openers.has(item.command?.id)) {
        return lists.show({ provider: p, group: p.groups.get(group) }, { item, preserveFocus: event.preserveFocus });
      }
      // vscode.open/diff are converted by ExtHostSCM. Other commands stay with
      // the resource state and receive its original arguments + preserveFocus.
      if (item.command) return execute(item.command.id, focusing(item.command, event.preserveFocus));
      return api.$executeResourceCommand(handle, group, resource, !!event.preserveFocus);
    }
    if (!p.input.visible || !p.input.enabled || revision !== p.input.revision) return;
    if (op === 'input' && typeof text === 'string') {
      const cursor = event.cursor ?? text.length;
      if (!Number.isSafeInteger(cursor) || cursor < 0 || cursor > text.length) return;
      const changed = text !== p.input.text;
      if (!changed && cursor === p.input.cursor) return;
      p.input.text = text;
      validation.refresh(p, cursor);
      if (changed) return api.$onInputBoxValueChange(handle, text);
    }
    if (op === 'accept' && p.accept && p.commandVersion === commandVersion && p.input.text === text) {
      return execute(p.accept.id, p.accept.arguments);
    }
  }
  function refreshMenus() {
    // Configuration, active editor and setContext can change independently
    // of a provider. Update only its menu table, not the entire resource list.
    for (const [handle, p] of providers) {
      if (p.pending || !p.buildMenus) continue;
      const actions = p.buildMenus();
      const serialized = JSON.stringify(actions);
      if (serialized === p.previousMenus) continue;
      p.previousMenus = serialized;
      send({ type: 'scmMenus', handle, actions });
    }
  }
  function shutdown() {
    history.cancel();
    validation.shutdown();
    quick.shutdown();
  }
  return { service, action, refreshMenus, runInField, quick, lists, shutdown };
}
