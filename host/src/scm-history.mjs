// Keep history URIs, provider ids and opaque command arguments in the host.
// Native quick picks return only an index into the current, cancellable page.
import { posix } from 'node:path';
import { raceCancellation } from 'vs/base/common/async.js';
import { CancellationTokenSource } from 'vs/base/common/cancellation.js';
import { MarshalledId } from 'vs/base/common/marshallingIds.js';
import { URI } from 'vs/base/common/uri.js';
import { say } from './words.mjs';

const pageSize = 50;
const join = (...parts) => parts.filter(Boolean).join(' · ');
const date = millis => Number.isFinite(millis) && Math.abs(millis) <= 8.64e15
  ? new Date(millis).toLocaleDateString() : undefined;

function changeRow(p, change, item) {
  const original = URI.revive(change.originalUri);
  const modified = URI.revive(change.modifiedUri);
  const uri = URI.revive(change.uri) ?? modified ?? original;
  const label = posix.basename(uri.path) || uri.scheme;
  const path = p.root && uri.scheme === p.root.scheme && uri.authority === p.root.authority
    ? posix.relative(p.root.path, uri.path) : uri.path;
  const description = original && modified ? say('Modified') : original ? say('Deleted') : modified ? say('Added') : undefined;
  const command = original && modified
    ? { id: 'vscode.diff', arguments: [original, modified, join(label, item.displayId ?? item.id)] }
    : { id: 'vscode.open', arguments: [modified ?? original ?? uri] };
  return { label, detail: path, description, command };
}

export function createScmHistory({ api, providers, request, execute }) {
  // Replacing a provider, even with another of the same type, invalidates
  // every outstanding lookup and command for the previous registration.
  let active;
  function cancel(p, op) {
    if (!active || (p && active.p !== p) || (op && active.op !== op)) return;
    const old = active;
    active = undefined;
    old.source?.cancel();
  }
  function update(p, features) {
    if ('hasHistoryProvider' in features) {
      cancel(p, 'history');
      p.hasHistoryProvider = !!features.hasHistoryProvider;
      p.refs = [];
    }
    if ('hasArtifactProvider' in features) {
      cancel(p, 'artifacts');
      p.hasArtifactProvider = !!features.hasArtifactProvider;
    }
  }

  async function history({ p, view, deltas }, token) {
    const handle = p.handle;
    const [current, remote] = p.refs;
    if (view.kind === 'refs') {
      const supplied = await api.$provideHistoryItemRefs(handle, undefined, token);
      const refs = new Map();
      for (const [index, ref] of p.refs.entries()) {
        if (ref && !refs.has(ref.id)) refs.set(ref.id, { ref, role: [say('Current'), say('Remote'), say('Base')][index] });
      }
      for (const ref of supplied ?? []) if (!refs.has(ref.id)) refs.set(ref.id, { ref });
      for (const [id, ref] of deltas) {
        if (ref) refs.set(id, { ...refs.get(id), ref });
        else refs.delete(id);
      }
      const rows = [...refs.values()].map(({ ref, role }) => ({
        label: ref.name, description: join(role, ref.category, ref.description), detail: ref.revision,
        next: { kind: 'items', ref, skip: 0 },
      }));
      if (!rows.length) rows.push({ label: 'All History', next: { kind: 'items', skip: 0 } });
      if (current?.revision && remote?.revision && current.revision !== remote.revision) {
        for (const [ref, label] of [[current, say('Outgoing Changes')], [remote, say('Incoming Changes')]]) {
          rows.push({ label, description: ref.name, next: { kind: 'compare', ref, label } });
        }
      }
      return { title: join(say('History'), p.label), rows };
    }
    if (view.kind === 'items') {
      const { ref, skip } = view;
      const options = { historyItemRefs: ref ? [ref.revision ?? ref.id] : [], skip, limit: pageSize };
      const items = await api.$provideHistoryItems(handle, options, token) ?? [];
      const rows = items.map(item => ({
        label: item.subject || item.message.split('\n')[0] || item.id,
        description: join(item.displayId ?? item.id, item.author, date(item.timestamp)),
        detail: join(item.references?.map(ref => ref.name).join(', '), item.message !== item.subject && item.message),
        next: { kind: 'changes', item },
      }));
      if (items.length === pageSize) rows.push({ label: 'Next Page', next: { ...view, skip: skip + items.length } });
      return { title: join(say('History'), ref?.name ?? p.label), rows };
    }
    let item, parent, title;
    if (view.kind === 'compare') {
      const ancestor = await api.$resolveHistoryItemRefsCommonAncestor(handle, [current.name, remote.name], token);
      if (!ancestor) return { title: 'No common ancestor', rows: [] };
      item = { id: view.ref.revision };
      parent = ancestor;
      title = join(view.label, view.ref.name);
    } else {
      item = await api.$resolveHistoryItem(handle, view.item.id, token) ?? view.item;
      parent = view.parent ?? item.parentIds[0];
      title = join(item.displayId ?? item.id, item.subject);
    }
    if (token.isCancellationRequested) return;
    const changes = await api.$provideHistoryItemChanges(handle, item.id, parent, token);
    const rows = (changes ?? []).map(change => changeRow(p, change, item));
    for (const id of item.parentIds ?? []) {
      if (id !== parent) rows.push({ label: 'Compare with Parent', description: id, next: { ...view, parent: id } });
    }
    return { title, rows };
  }

  async function artifacts({ p, view }, token) {
    const { handle } = p;
    if (!view.group) {
      const groups = await api.$provideArtifactGroups(handle, token);
      return { title: join(say('Artifacts'), p.label), rows: (groups ?? []).map(group => ({
        label: group.name, next: { group, prefix: '' },
      })) };
    }
    const { group, prefix } = view;
    const items = await api.$provideArtifacts(handle, group.id, token);
    const folders = new Set();
    const rows = [];
    for (const artifact of items ?? []) {
      if (!artifact.name.startsWith(prefix)) continue;
      const label = artifact.name.slice(prefix.length);
      const slash = group.supportsFolders ? label.indexOf('/') : -1;
      if (slash >= 0) {
        const directory = label.slice(0, slash + 1);
        if (!folders.has(directory)) rows.push({ label: directory, next: { group, prefix: prefix + directory } });
        folders.add(directory);
        continue;
      }
      const command = artifact.command;
      // Commands with arguments are delegated by Code OSS. Plain commands
      // receive the original SCM provider and artifact just as in the tree.
      rows.push({ label, description: artifact.description, detail: date(artifact.timestamp),
        command: command && { id: command.id, arguments: command.arguments?.length ? command.arguments
          : [{ $mid: MarshalledId.ScmProvider, handle }, artifact] } });
    }
    return { title: join(group.name, prefix), rows };
  }

  async function open(p, op) {
    const enabled = () => op === 'history' ? p.hasHistoryProvider : p.hasArtifactProvider;
    if (!enabled()) return;
    cancel();
    const state = active = { p, op, view: { kind: 'refs' }, back: [], deltas: new Map() };
    try {
      while (active === state) {
        const source = state.source = new CancellationTokenSource();
        const token = source.token;
        const valid = () => active === state && providers.get(p.handle) === p && enabled() && !token.isCancellationRequested;
        try {
          // Don't queue a refresh behind an extension ignoring cancellation.
          const load = op === 'history' ? history : artifacts;
          const page = await raceCancellation(load(state, token), token);
          if (!valid()) continue;
          const { title, rows } = page;
          const empty = !rows.length;
          if (state.back.length) rows.push({ label: say('Back'), back: true });
          const items = rows.map(({ label, description, detail }, handle) => ({ handle, label, description, detail }));
          const result = await request({ type: 'pick', title: empty ? join(title, say('No results')) : title, items }, token);
          if (!valid()) continue;
          if (!result.ok || !Number.isInteger(result.value)) return;
          const row = rows[result.value];
          if (row?.back) state.view = state.back.pop();
          else if (row?.next) {
            state.back.push(state.view);
            state.view = row.next;
          } else {
            if (row?.command?.id) await execute(row.command.id, row.command.arguments, valid);
            return;
          }
        } catch (error) {
          if (valid()) throw error;
        } finally { source.dispose(); }
      }
    } finally {
      if (active === state) active = undefined;
    }
  }

  return { open, update, cancel, service: {
    $onDidChangeHistoryProviderCurrentHistoryItemRefs(handle, current, remote, base) {
      const p = providers.get(handle);
      if (!p?.hasHistoryProvider) return;
      p.refs = [current, remote, base];
      if (active?.p === p && active.op === 'history') {
        active.view = { kind: 'refs' };
        active.back = [];
        active.deltas.clear();
        active.source.cancel();
      }
    },
    $onDidChangeHistoryProviderHistoryItemRefs(handle, changes) {
      const p = providers.get(handle);
      if (!p?.hasHistoryProvider) return;
      const deltas = new Map([...changes.added, ...changes.modified].map(ref => [ref.id, ref]));
      for (const ref of changes.removed) deltas.set(ref.id, undefined);
      p.refs = p.refs.map(ref => ref && deltas.has(ref.id) ? deltas.get(ref.id) : ref);
      if (active?.p !== p || active.op !== 'history') return;
      for (const [id, ref] of deltas) active.deltas.set(id, ref);
      if (active.view.kind !== 'refs') {
        const selected = active.view.ref ?? active.back.find(view => view.ref)?.ref;
        if (active.view.kind !== 'compare' && selected && !deltas.has(selected.id)) return;
        active.view = { kind: 'refs' };
        active.back = [];
      }
      active.source.cancel();
    },
    $onDidChangeArtifacts(handle, groups) {
      if (active?.p.handle !== handle || active.op !== 'artifacts') return;
      if (!active.view.group || groups.includes(active.view.group.id)) active.source.cancel();
    },
  } };
}
