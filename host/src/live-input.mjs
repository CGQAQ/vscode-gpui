import { codicon } from './extensions.mjs';
import { stripIcons } from 'vs/base/common/iconLabels.js';

function buttons(list) {
  return list?.map(({ handle, tooltip, iconPathDto, toggle }) => {
    const name = handle === -1 ? 'arrow-left' : iconPathDto?.id;
    const icon = name && codicon('$(' + name + ')');
    return { handle, tooltip: tooltip || (handle === -1 ? 'Back' : name || 'Action'),
      ...icon, checked: toggle?.checked };
  });
}

// Keep separator labels out of the selectable list. Handles refer to the
// original extension array and therefore need not be contiguous.
export function choices(items, checked) {
  const rows = [];
  let group;
  for (const item of items) {
    if (item.type === 'separator') {
      group = item.label || undefined;
      continue;
    }
    const { handle, label, description, detail, alwaysShow } = item;
    const picked = checked === true ? item.picked : checked?.has?.(handle);
    rows.push({ handle, label: stripIcons(label).trim() || label, description, detail,
      group, alwaysShow, picked: picked || undefined, buttons: buttons(item.buttons) });
    group = undefined;
  }
  return rows;
}

export function valueSelection(range) {
  if (Array.isArray(range) && range.length === 2 && range.every(Number.isSafeInteger)) {
    return range.map(n => Math.max(0, n));
  }
}

// QuickInput.show() can be called repeatedly on the same object. Give each
// visible lifetime its own token and each item/button table a fresh revision.
export function liveInputs({ ext, send }) {
  const sessions = new Map();
  let next = 0;
  let asked = 0;
  let visible;
  // Lists of the workbench itself, with what takes the place of an extension.
  const own = new Map();
  const owner = id => own.get(id) ?? ext.ExtHostQuickOpen;

  function hide(state, notify = true) {
    if (!state || state !== visible) return;
    visible = undefined;
    send({ type: 'closeQuickInput', session: state.session });
    if (notify) owner(state.id).$onDidHide(state.id);
  }

  function update(params) {
    const { id } = params;
    let state = sessions.get(id);
    if (!state) {
      state = { id, value: '', items: [], activeItems: [], selectedItems: [], revision: 0 };
      sessions.set(id, state);
    }
    const { visible: show, ...properties } = params;
    if ('items' in properties) {
      state.activeItems = [];
      state.selectedItems = [];
    }
    const valueChanged = 'value' in properties && properties.value !== state.value;
    Object.assign(state, properties);
    if (show === false) return hide(state);
    const opening = visible !== state;
    if (opening) {
      if (!show) return;
      hide(visible);
      visible = state;
      state.session = ++next;
    }
    if (opening || 'items' in properties || 'buttons' in properties) state.revision++;
    const pick = state.type === 'quickPick';
    const many = pick && !!state.canSelectMany;
    const items = pick ? choices(state.items, many ? new Set(state.selectedItems) : undefined) : undefined;
    state.handles = new Set(items?.map(item => item.handle));
    const step = state.step ? String(state.step) + (state.totalSteps ? ' of ' + state.totalSteps : '') : '';
    const title = [state.title, step].filter(Boolean).join(' · ');
    send({
      type: 'pick', requestId: 0, title: title || undefined, placeholder: state.placeholder,
      initialValue: opening || 'value' in properties ? state.value : undefined,
      items, canPickMany: many,
      options: {
        live: { session: state.session, revision: state.revision, opening },
        disabled: state.enabled === false, busy: !!state.busy,
        ignoreFocusOut: !!state.ignoreFocusOut, password: !pick && !!state.password,
        prompt: state.prompt, buttons: buttons(state.buttons),
        matchDescription: state.matchOnDescription === true, matchDetail: state.matchOnDetail === true,
        keepOrder: state.sortByLabel === false, keepScroll: !!state.keepScrollPosition,
        active: state.activeItems?.[0],
        selection: !pick && (opening || 'valueSelection' in properties) ? valueSelection(state.valueSelection) : undefined,
        validation: state.validationMessage ? { message: state.validationMessage, severity: state.severity ?? 3 } : undefined,
      },
    });
    if (valueChanged) owner(id).$onDidChangeValue(id, state.value);
  }

  function onEvent({ session, revision, action, value, handle, item }) {
    const state = visible;
    if (!state || session !== state.session) return;
    if (action === 'hide') return hide(state);
    const { id } = state;
    if (state.enabled === false) return;
    if (action === 'value') {
      if (typeof value === 'string' && value !== state.value) {
        state.value = value;
        return owner(id).$onDidChangeValue(id, value);
      }
      return;
    }
    if (revision !== state.revision) return;
    if (action === 'button') {
      const list = item === undefined ? state.buttons : state.items[item]?.buttons;
      const button = list?.find(button => button.handle === handle);
      if (!button) return;
      let checked;
      if (button.toggle) {
        checked = button.toggle.checked = !button.toggle.checked;
        update({ id });
      }
      if (item === undefined) return owner(id).$onDidTriggerButton(id, handle, checked);
      return owner(id).$onDidTriggerItemButton(id, item, handle, checked);
    }
    if (action === 'active' || action === 'selection') {
      if (!Array.isArray(value) || !value.every(h => state.handles.has(h))) return;
      const key = action === 'active' ? 'activeItems' : 'selectedItems';
      const old = state[key];
      if (value.length === old.length && value.every((h, i) => old[i] === h)) return;
      state[key] = value;
      if (action === 'active') return owner(id).$onDidChangeActive(id, value);
      return owner(id).$onDidChangeSelection(id, value);
    }
    if (action === 'accept') {
      if (state.validationMessage && state.severity === 3) return;
      if (state.type === 'quickPick' && !state.canSelectMany && !state.selectedItems.length) return;
      return owner(id).$onDidAccept(id);
    }
  }

  // Show one list and end it with the first answer: what somebody chose, the
  // button of a row, or a step back. Nothing if they left it.
  function choose({ items, many, back, ...options }) {
    const id = 'own-' + ++asked;
    const icon = ({ tooltip, icon }, handle) => ({ handle, tooltip, iconPathDto: { id: icon } });
    return new Promise(resolve => {
      function finish(answer) {
        if (!own.delete(id)) return;
        hide(sessions.get(id), false);
        sessions.delete(id);
        resolve(answer);
      }
      const quiet = () => {};
      own.set(id, {
        $onDidHide: () => finish(),
        $onDidAccept: () => finish({ chosen: sessions.get(id).selectedItems.map(handle => items[handle]) }),
        $onDidTriggerButton: () => finish({ back: true }),
        $onDidTriggerItemButton: (_, item, button) => finish({ item: items[item], button: items[item].buttons[button] }),
        $onDidChangeValue: quiet, $onDidChangeActive: quiet, $onDidChangeSelection: quiet,
      });
      update({
        ...options, id, type: 'quickPick', visible: true, canSelectMany: many, sortByLabel: false,
        buttons: back ? [{ handle: -1 }] : [],
        items: items.map(({ separator, label, description, detail, alwaysShow, buttons }, handle) => separator ? { type: 'separator', label }
          : { handle, label, description, detail, alwaysShow, buttons: buttons?.map(icon) }),
        selectedItems: items.flatMap((item, handle) => item.picked ? [handle] : []),
      });
    });
  }

  return {
    choose,
    service: {
      $createOrUpdate: update,
      $dispose(id) {
        hide(sessions.get(id), false);
        sessions.delete(id);
      },
    },
    onEvent,
  };
}
