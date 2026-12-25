import { MarshalledId } from 'vs/base/common/marshallingIds.js';

// Code - OSS scopes resource menus by provider, group and contextValue.
// Share one menu per distinct state in a group, even for thousands of rows.
export function scope(provider, group, state) {
  return {
    view: 'workbench.scm', activeViewlet: 'workbench.view.scm', listFocus: true,
    scmProvider: provider.id, scmProviderContext: provider.contextValue,
    scmProviderRootUri: provider.root?.toString(), scmProviderHasRootUri: !!provider.root,
    scmResourceGroup: group?.id, scmResourceGroupState: group?.contextValue,
    multiDiffEditorEnableViewChanges: group?.multiDiffEditorEnableViewChanges,
    scmResourceState: state,
  };
}

// The menus of a repository itself have the first places in the table.
const own = ['scm/title', 'scm/sourceControl', 'scm/repository', 'scm/inputBox'];

export function createScmMenus(provider, menus) {
  const contexts = own.map(name => [name, scope(provider)]);
  function group(g) {
    const menu = contexts.push(['scm/resourceGroup/context', scope(provider, g)]) - 1;
    const states = new Map();
    const resources = g.items.map(({ row, contextValue }) => {
      if (!states.has(contextValue)) {
        const index = contexts.push(['scm/resourceState/context', scope(provider, g, contextValue)]) - 1;
        states.set(contextValue, index);
      }
      return { ...row, menu: states.get(contextValue) };
    });
    const folders = contexts.push(['scm/resourceFolder/context', scope(provider, g)]) - 1;
    return { handle: g.handle, label: g.label, menu, folders, resources };
  }
  const build = () => contexts.map(([name, values]) => menus.place(name, values));
  return { group, build };
}

function enabled(entries, command) {
  return entries.some(item => item.visible && (item.id === command && item.enabled
    || item.children && enabled(item.children, command)));
}

// Resolve the current handles and re-evaluate conditions when a native menu
// closes. Never run an arbitrary command ID or a stale/disabled action.
export function scmArguments(provider, { handle, group, resource, resources, command }, menus) {
  const g = provider.groups.get(group);
  if (group != null && (!g || (g.hideWhenEmpty && !g.items.length))) return;
  const row = resource => ({ $mid: MarshalledId.ScmResource, sourceControlHandle: handle, groupHandle: group, handle: resource });
  if (resource != null) {
    const item = g?.items.find(entry => entry.row.handle === resource);
    if (item && enabled(menus.place('scm/resourceState/context', scope(provider, g, item.contextValue)), command)) return [row(resource)];
  } else if (resources) {
    // A folder of the tree stands for the files in it.
    const files = new Set(resources);
    const found = g?.items.filter(entry => files.has(entry.row.handle)) ?? [];
    if (found.length && enabled(menus.place('scm/resourceFolder/context', scope(provider, g)), command)) {
      return found.map(entry => row(entry.row.handle));
    }
  } else if (g) {
    if (enabled(menus.place('scm/resourceGroup/context', scope(provider, g)), command)) {
      return [{ $mid: MarshalledId.ScmResourceGroup, sourceControlHandle: handle, groupHandle: group }];
    }
  } else if (own.some(name => enabled(menus.place(name, scope(provider)), command))) {
    return [{ $mid: MarshalledId.ScmProvider, handle }];
  }
}
