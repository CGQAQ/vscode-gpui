import { CancellationTokenSource } from 'vs/base/common/cancellation.js';
import { DebugTreeItemCollapsibleState, DebugVisualizationType } from 'vs/workbench/contrib/debug/common/debug.js';

const key = (extensionId, id) => extensionId + '\0' + id;
const limit = 500; // Native Variables view row budget.

export function debugVisualizers({ api, extensions, menus, request, activate, dispatch, send, report }) {
  const contributions = [];
  for (const { identifier, contributes, enabledApiProposals } of extensions) {
    if (!enabledApiProposals?.includes('debugVisualization') || !Array.isArray(contributes?.debugVisualizers)) continue;
    const extensionId = identifier.value.toLowerCase();
    for (const { id, when } of contributes.debugVisualizers) {
      if (id && when) contributions.push({ extensionId, id, when, key: key(extensionId, id) });
    }
  }

  // IDs sent to GPUI are local to this host. Positive DAP references and
  // negative visualized nodes share the same expandable Variables view.
  const providers = new Map(), disabled = new Set(), trees = new Map(), rows = new Map(), nodes = new Map();
  let next = 0;
  const publish = ({ session, parent, items }) => session.publish({ kind: 'variables', parent, items });
  const current = (row, context) => row && row.session.focused() && row.context === context && row.session.context === context;

  function forget(node) {
    nodes.delete(node.id);
    for (const child of node.children) forget(child);
    node.children = [];
  }

  function restore(row, notify = true) {
    row.pending?.cancel();
    if (!row.root) return;
    dispatch(api.$disposeVisualizedTree(row.root.item.id));
    forget(row.root);
    row.root = row.provider = row.tree = undefined;
    row.group.items[row.index] = row.original;
    if (notify) publish(row.group);
  }

  function clear(session, parent) {
    for (const [id, row] of rows) {
      if (row.session !== session || (parent != null && row.group.parent !== parent)) continue;
      restore(row, false);
      rows.delete(id);
    }
  }

  // Until activation, the manifest is the only source of availability.
  // Once disposed, a provider must register again to reappear in the UI.
  function availability(key, enabled) {
    if (enabled && !disabled.delete(key)) return;
    if (!enabled) disabled.add(key);
    const changed = new Set();
    for (const [id, row] of rows) {
      if (!row.matches.some(c => c.key === key)) continue;
      if (!enabled && (!row.root || row.provider.key === key)) restore(row, false);
      if (row.matches.some(c => !disabled.has(c.key))) row.original.visualizer = id;
      else delete row.original.visualizer;
      if (!row.root) changed.add(row.group);
    }
    for (const group of changed) publish(group);
  }

  function decorate(session, parent, items, variables, threadId, inScope, canReadMemory) {
    if (!contributions.length) return;
    clear(session, parent);
    if (!session.context || threadId == null) return;
    const group = { session, parent, items };
    variables.forEach((variable, index) => {
      const values = {
        variableName: variable.name, variableType: variable.type, variableValue: variable.value,
        debugType: session.dto.type, debugProtocolVariableMenuContext: variable.variableMenuContext || '',
        variableEvaluateNamePresent: !!variable.evaluateName,
        variableIsReadonly: !!variable.presentationHint?.attributes?.includes('readOnly') || !!variable.presentationHint?.lazy,
        canViewMemory: !!canReadMemory && variable.memoryReference !== undefined,
      };
      const matches = contributions.filter(c => menus.debugVisualizerEnabled(c.when, values));
      if (!matches.length) return;
      const original = items[index];
      const id = ++next;
      if (matches.some(c => !disabled.has(c.key))) original.visualizer = id;
      rows.set(id, { group, index, original, session, context: session.context, matches, values, data: {
        sessionId: session.id, frameId: session.frameId, threadId, variable,
        containerId: inScope ? undefined : variable.variablesReference,
      } });
    });
  }

  function bind(row, group, index, item, depth) {
    const id = -(++next);
    const node = { row, group, index, id, item, depth, children: [] };
    nodes.set(id, node);
    group.items[index] = {
      name: item.label, value: item.description ?? '', visualization: id,
      reference: item.collapsibleState ? id : 0, editable: row.tree.canEdit && !!item.canEdit,
    };
    return node;
  }

  async function expand(node, budget = { left: limit }) {
    if (!node.item.collapsibleState || node.depth >= 7 || !budget.left) return;
    const { row } = node;
    const load = node.load = {};
    const children = await api.$getVisualizerTreeItemChildren(row.tree.id, node.item.id);
    if (!nodes.has(node.id) || node.load !== load) return;
    for (const child of node.children) forget(child);
    const group = { session: row.session, parent: node.id, items: [] };
    node.children = children.slice(0, budget.left).map((item, i) => bind(row, group, i, item, node.depth + 1));
    budget.left -= node.children.length;
    publish(group);
    for (const child of node.children) {
      if (nodes.has(child.id) && child.item.collapsibleState === DebugTreeItemCollapsibleState.Expanded) {
        await expand(child, budget);
      }
    }
  }

  async function choose({ id, context }) {
    const row = rows.get(id);
    if (!current(row, context) || row.original.visualizer !== id || row.root || row.pending) return;
    const source = row.pending = new CancellationTokenSource();
    const { token } = source;
    const options = [];
    try {
      for (const c of row.matches) {
        if (!menus.debugVisualizerEnabled(c.when, row.values)) continue;
        await activate('onDebugVisualizer:' + c.id);
        if (token.isCancellationRequested) return;
        const provider = providers.get(c.key);
        if (!provider) continue;
        try {
          const result = await api.$provideDebugVisualizers(c.extensionId, c.id, row.data, token);
          for (const item of result) options.push({ provider, item });
        } catch (error) {
          if (!token.isCancellationRequested) report(error);
        }
        if (token.isCancellationRequested) return;
      }
      if (!options.length) return send({ type: 'message', level: 'info', text: 'No visualizations available for ' + row.original.name });
      const answer = await request({
        type: 'pick', title: 'Visualize ' + row.original.name, placeholder: 'Select a debug visualization',
        items: options.map(({ item, provider }, handle) => ({ handle, label: item.name, description: provider.extensionId })),
      }, token);
      if (!answer.ok || token.isCancellationRequested || !options[answer.value]) return;
      const { provider, item } = options[answer.value];
      const visualization = item.visualization ?? await api.$resolveDebugVisualizer(item.id, token);
      if (token.isCancellationRequested || providers.get(provider.key) !== provider) return;
      if (visualization.type === DebugVisualizationType.Command) return await api.$executeDebugVisualizerCommand(item.id);
      const tree = trees.get(visualization.id);
      if (!tree) throw new Error('Debug visualization tree is no longer available.');
      const root = await api.$getVisualizerTreeItem(tree.id, row.data);
      if (!root) return;
      if (token.isCancellationRequested || trees.get(tree.id) !== tree) {
        return await api.$disposeVisualizedTree(root.id);
      }
      row.tree = tree;
      row.provider = provider;
      row.root = bind(row, row.group, row.index, root, 0);
      publish(row.group);
      if (root.collapsibleState === DebugTreeItemCollapsibleState.Expanded) await expand(row.root);
    } catch (error) {
      if (!token.isCancellationRequested) throw error;
    } finally {
      row.pending = undefined;
      source.dispose();
      if (options.length) await api.$disposeDebugVisualizers(options.map(o => o.item.id));
    }
  }

  async function edit({ id, context }) {
    const node = nodes.get(id);
    if (!current(node?.row, context) || !node.row.tree.canEdit || !node.item.canEdit) return;
    const { row, item, group, index, depth } = node;
    if (row.pending) return;
    const source = row.pending = new CancellationTokenSource();
    try {
      const answer = await request({ type: 'pick', title: 'Set Value: ' + item.label, placeholder: 'New value',
        initialValue: item.description ?? '' }, source.token);
      if (!answer.ok || !nodes.has(id) || typeof answer.value !== 'string') return;
      const edited = await api.$editVisualizerTreeItem(item.id, answer.value);
      if (!edited) return;
      if (!nodes.has(id)) return await api.$disposeVisualizedTree(edited.id);
      const wasExpanded = node.children.length > 0;
      forget(node);
      const replacement = bind(row, group, index, edited, depth);
      if (row.root === node) row.root = replacement;
      else nodes.get(group.parent).children[index] = replacement;
      if (edited.id !== item.id) dispatch(api.$disposeVisualizedTree(item.id));
      publish(group);
      if (wasExpanded || edited.collapsibleState === DebugTreeItemCollapsibleState.Expanded) await expand(replacement);
    } catch (error) {
      if (!source.token.isCancellationRequested) throw error;
    } finally {
      row.pending = undefined;
      source.dispose();
    }
  }

  return {
    clear, decorate, choose, edit,
    children({ id, context }) {
      const node = nodes.get(id);
      if (current(node?.row, context)) return expand(node);
    },
    reset({ id, context }) {
      const node = nodes.get(id);
      if (current(node?.row, context) && node === node.row.root) restore(node.row);
    },
    service: {
      $registerDebugVisualizer(extensionId, id) {
        const k = key(extensionId, id);
        providers.set(k, { extensionId, key: k });
        availability(k, true);
      },
      $unregisterDebugVisualizer(extensionId, id) {
        const k = key(extensionId, id);
        providers.delete(k);
        availability(k, false);
      },
      $registerDebugVisualizerTree(id, canEdit) { trees.set(id, { id, canEdit }); },
      $unregisterDebugVisualizerTree(id) {
        trees.delete(id);
        for (const row of rows.values()) if (row.tree?.id === id) restore(row);
      },
    },
  };
}
