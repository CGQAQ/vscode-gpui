import { MarshalledId } from 'vs/base/common/marshallingIds.js';

// Code - OSS scopes resource menus by provider, group and contextValue.
// Share one menu per distinct state in a group, even for thousands of rows.
function scope(provider, group, state) {
  return {
    view: 'workbench.scm', activeViewlet: 'workbench.view.scm', listFocus: true,
    scmProvider: provider.id, scmProviderContext: provider.contextValue,
    scmProviderRootUri: provider.root?.toString(), scmProviderHasRootUri: !!provider.root,
    scmResourceGroup: group?.id, scmResourceGroupState: group?.contextValue,
    multiDiffEditorEnableViewChanges: group?.multiDiffEditorEnableViewChanges,
    scmResourceState: state,
  };
}

export function createScmMenus(provider, menus) {
  const contexts = [['scm/title', scope(provider)]];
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
    return { handle: g.handle, label: g.label, menu, resources };
  }
  const build = () => contexts.map(([name, values]) => menus.scm(name, values));
  return { group, build };
}

function enabled(entries, command) {
  return entries.some(item => item.visible && (item.id === command && item.enabled
    || item.children && enabled(item.children, command)));
}

// Resolve the current handles and re-evaluate conditions when a native menu
// closes. Never run an arbitrary command ID or a stale/disabled action.
export function scmArgument(provider, { handle, group, resource, command }, menus) {
  const g = provider.groups.get(group);
  if (group != null && (!g || (g.hideWhenEmpty && !g.items.length))) return;
  if (resource != null) {
    const item = g?.items.find(entry => entry.row.handle === resource);
    if (item && enabled(menus.scm('scm/resourceState/context', scope(provider, g, item.contextValue)), command)) {
      return { $mid: MarshalledId.ScmResource, sourceControlHandle: handle, groupHandle: group, handle: resource };
    }
  } else if (g) {
    if (enabled(menus.scm('scm/resourceGroup/context', scope(provider, g)), command)) {
      return { $mid: MarshalledId.ScmResourceGroup, sourceControlHandle: handle, groupHandle: group };
    }
  } else if (enabled(menus.scm('scm/title', scope(provider)), command)) {
    return { $mid: MarshalledId.ScmProvider, handle };
  }
}
