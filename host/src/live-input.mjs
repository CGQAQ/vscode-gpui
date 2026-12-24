import { extUri } from 'vs/base/common/resources.js';
import { URI } from 'vs/base/common/uri.js';
import { parseLinkedText } from 'vs/base/common/linkedText.js';
import { sep } from 'node:path';
import { iconPicture, iconText, statusParts } from './item-icons.mjs';

// Where VS Code has the button: next to the text or inside of its field.
// All others are behind the title.
const places = { 2: 'inline', 3: 'input' };
function buttons(list) {
  return list?.map(({ handle, tooltip, iconPathDto, location, toggle }) => ({
    handle, tooltip: tooltip || (handle === -1 ? 'Back' : ''), place: places[location], checked: toggle?.checked,
    look: iconPicture(handle === -1 ? { id: 'arrow-left' } : iconPathDto),
  }));
}

/** The path below a folder of the workspace, as in the labels of VS Code. */
function shortName(uri, folders = []) {
  for (const { uri: root, name } of folders) {
    const path = extUri.relativePath(URI.revive(root), uri);
    if (path === undefined || path.startsWith('..')) continue;
    const below = path.replaceAll('/', sep);
    return folders.length > 1 ? [name, below].filter(Boolean).join(' • ') : below;
  }
  return uri.scheme === 'file' ? uri.fsPath : uri.toString(true);
}

/** A row for a file or folder gets the names that the extension left out. */
function named(item, folders) {
  if (!item.resourceUri) return item;
  const uri = URI.revive(item.resourceUri);
  if (item.label) return { ...item, description: item.description ?? shortName(uri, folders) };
  return { ...item, label: extUri.basename(uri) || uri.authority,
    description: item.description ?? shortName(extUri.dirname(uri), folders) };
}

// Keep separator labels out of the selectable list. Handles refer to the
// original extension array and therefore need not be contiguous.
export function choices(items, folders) {
  const rows = [];
  let group;
  for (const entry of items) {
    if (entry.type === 'separator') {
      group = entry.label || '';
      continue;
    }
    const item = named(entry, folders);
    const texts = [item.label, item.description, item.detail].map(text => iconText(text?.replace(/\r\n|[\r\n]/g, ' ')));
    const [label, description, detail] = texts.map(({ text }) => text ?? undefined);
    rows.push({ handle: item.handle, label, description, detail, group,
      icons: texts.some(({ icons }) => icons) ? texts.map(({ icons = [] }) => icons) : undefined,
      look: iconPicture(item.iconPathDto, item.resourceUri), alwaysShow: item.alwaysShow,
      buttons: buttons(item.buttons) });
  }
  return rows;
}

export function valueSelection(range) {
  if (Array.isArray(range) && range.length === 2 && range.every(Number.isSafeInteger)) {
    return range.map(n => Math.max(0, n));
  }
}

/** A prompt or a message with its links and icons. */
function note(text) {
  if (!text) return;
  const { nodes } = parseLinkedText(text.replace(/\s+/g, ' '));
  return { button: false, nodes: nodes.map(node => typeof node === 'string' ? { parts: statusParts(node) }
    : { parts: [{ text: node.label }], href: node.href,
      title: node.title || (node.href.startsWith('command:') ? `Click to execute command '${node.href.slice(8)}'` : node.href) }) };
}

function titleOf({ title, step, totalSteps }) {
  const steps = step && String(step) + (totalSteps ? '/' + totalSteps : '');
  return title && steps ? `${title} (${steps})` : title || steps || undefined;
}

// QuickInput.show() can be called repeatedly on the same object. Give each
// visible lifetime its own token and each item/button table a fresh revision.
export function liveInputs({ ext, send, folders }) {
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

  /** Closes what is open. */
  const leave = () => hide(visible);

  function set(state, { visible: show, ...changes }) {
    const { id, news } = state;
    const pick = state.type === 'quickPick';
    if ('value' in changes) changes.value ??= '';
    const valueChanged = 'value' in changes && changes.value !== state.value;
    Object.assign(state, changes);
    for (const name of Object.keys(changes)) news.add(name);
    // An extension hears of the value that it set itself, but only in lists.
    const opening = visible !== state;
    if (valueChanged && pick) {
      // An open list first says which rows are active then.
      if (opening) owner(id).$onDidChangeValue(id, state.value);
      else state.untold = true;
    }
    if (show === false) return hide(state);
    if (opening) {
      if (!show) return;
      hide(visible);
      visible = state;
      state.session = ++next;
    }
    state.news = new Set();
    const fresh = opening || news.has('items');
    if (fresh || news.has('buttons')) state.revision++;
    const many = pick && !!state.canSelectMany;
    const items = pick ? choices(state.items, folders?.()) : undefined;
    state.handles = new Set(items?.map(item => item.handle));
    const handles = name => news.has(name) ? state[name] ?? [] : undefined;
    send({
      type: 'pick', requestId: 0, title: titleOf(state), placeholder: state.placeholder,
      initialValue: opening || news.has('value') ? state.value : undefined,
      items, canPickMany: many,
      options: {
        live: { session: state.session, revision: state.revision, opening, fresh },
        disabled: state.enabled === false, busy: !!state.busy,
        ignoreFocusOut: !!state.ignoreFocusOut, password: !pick && !!state.password,
        prompt: state.prompt, buttons: buttons(state.buttons),
        matchDescription: state.matchOnDescription === true, matchDetail: state.matchOnDetail === true,
        matchLabel: state.matchOnLabel !== false, keepOrder: state.sortByLabel === false, keepScroll: !!state.keepScrollPosition,
        activeRows: handles('activeItems'),
        selectedRows: handles('selectedItems') ?? (opening && many ? state.selectedItems : undefined),
        selection: opening || news.has('valueSelection') ? valueSelection(state.valueSelection) : undefined,
        validation: state.validationMessage ? { message: state.validationMessage, severity: state.severity ?? 3 } : undefined,
        note: note(state.validationMessage || state.prompt),
      },
    });
  }

  function update({ id, ...changes }) {
    let state = sessions.get(id);
    if (!state) {
      state = { id, value: '', items: [], activeItems: [], selectedItems: [], revision: 0, news: new Set() };
      sessions.set(id, state);
    }
    if (changes.type) state.type = changes.type;
    const { activeItems, selectedItems, ...others } = changes;
    if (state !== visible || !changes.items || !(activeItems || selectedItems)) return set(state, changes);
    // VS Code takes one property after the other. New rows have their own
    // events, before others become active or selected.
    set(state, others);
    set(state, { ...activeItems && { activeItems }, ...selectedItems && { selectedItems } });
  }

  function onEvent({ session, revision, action, value, handle, item }) {
    const state = visible;
    if (!state || session !== state.session) return;
    if (action === 'hide') return hide(state);
    const { id } = state;
    if (action === 'value') {
      if (typeof value !== 'string' || value === state.value && !state.untold) return;
      state.untold = false;
      state.value = value;
      return owner(id).$onDidChangeValue(id, value);
    }
    if (revision !== state.revision || state.enabled === false && ['button', 'accept'].includes(action)) return;
    if (action === 'button') {
      const list = item === undefined ? state.buttons : state.items.find(row => row.handle === item)?.buttons;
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
      state[action === 'active' ? 'activeItems' : 'selectedItems'] = value;
      if (action === 'active') return owner(id).$onDidChangeActive(id, value);
      return owner(id).$onDidChangeSelection(id, value);
    }
    if (action === 'accept') return owner(id).$onDidAccept(id);
  }

  /** A list or a text field of the workbench itself. `on` has its events. */
  function open(properties, on) {
    const id = 'own-' + ++asked;
    const quiet = () => {};
    own.set(id, {
      $onDidHide: quiet, $onDidAccept: quiet, $onDidTriggerButton: quiet, $onDidTriggerItemButton: quiet,
      $onDidChangeValue: quiet, $onDidChangeActive: quiet, $onDidChangeSelection: quiet, ...on,
    });
    update({ ...properties, id, visible: true });
    return {
      state: sessions.get(id),
      set(changes) { if (own.has(id)) update({ ...changes, id }); },
      /** Whether it was still there. */
      close() {
        if (!own.delete(id)) return false;
        hide(sessions.get(id), false);
        return sessions.delete(id);
      },
    };
  }

  // Show one list and end it with the first answer: what somebody chose, the
  // button of a row, or a step back. Nothing if they left it.
  function choose({ items, many, back, ...options }) {
    const icon = ({ tooltip, icon }, handle) => ({ handle, tooltip, iconPathDto: { id: icon } });
    return new Promise(resolve => {
      const finish = answer => { if (input.close()) resolve(answer); };
      const input = open({
        ...options, type: 'quickPick', canSelectMany: many, sortByLabel: false,
        buttons: back ? [{ handle: -1 }] : [],
        items: items.map(({ separator, label, description, detail, alwaysShow, buttons }, handle) => separator ? { type: 'separator', label }
          : { handle, label, description, detail, alwaysShow, buttons: buttons?.map(icon) }),
        selectedItems: many ? items.flatMap((item, handle) => item.picked ? [handle] : []) : undefined,
      }, {
        $onDidHide: () => finish(),
        $onDidAccept() {
          const chosen = input.state.selectedItems.map(handle => items[handle]);
          if (many || chosen.length) finish({ chosen });
        },
        $onDidTriggerButton: () => finish({ back: true }),
        $onDidTriggerItemButton: (_, item, button) => finish({ item: items[item], button: items[item].buttons[button] }),
      });
    });
  }

  return {
    choose, open, leave,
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
