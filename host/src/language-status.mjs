import { score } from 'vs/editor/common/languageSelector.js';
import { statusLabel, statusParts } from './item-icons.mjs';
import { resourceOf } from './texts.mjs';

function present(status) {
  const text = status.label?.value ?? status.label;
  const label = statusLabel(text, status.name);
  const short = status.label?.shortValue;
  return {
    id: status.id, name: status.name, source: status.source, severity: status.severity,
    busy: !!status.busy, detail: status.detail,
    parts: statusParts(text, label.text),
    short: short ? statusParts(short, label.text) : [],
    command: status.command?.id ? statusLabel(status.command.title, status.name).text : undefined,
    tooltip: status.command?.tooltip,
  };
}

export function createLanguageStatus({ send, dispatch, execute }) {
  const entries = new Map();
  // Every window tells about its own active editor. As long as there is only
  // one, it has no number.
  let front, windows = new Map([[front, { visible: [] }]]);
  let revision = 0;

  function look(view, changedDocument = false) {
    const { uri, language, visible, window } = view;
    const matching = uri ? [...entries.values()].filter(status =>
      score(status.selector, uri, language, true) > 0) : [];
    matching.sort((a, b) => b.severity - a.severity ||
      a.source.localeCompare(b.source) || a.id.localeCompare(b.id));
    // A new provider object can have identical text and a different command.
    // Updates from unrelated languages must not invalidate the current menu.
    if ((!changedDocument || !matching.length) && matching.length === visible?.length &&
        matching.every((item, index) => item === visible[index])) return;
    view.visible = matching;
    view.revision = ++revision;
    send({ type: 'languageStatus', ...window !== undefined && { window }, revision, items: matching.map(present) });
  }

  function show(view, uri, language) {
    // Nobody has told anything about a new window yet.
    if (view.visible && view.uri?.toString() === uri?.toString() && view.language === language) return;
    Object.assign(view, { uri, language });
    look(view, true);
  }

  const refresh = () => { for (const view of windows.values()) look(view); };

  return {
    select(doc) { show(windows.get(front), doc && (doc.uri ?? resourceOf(doc.path)), doc?.languageId); },
    /** The window with the focus, and what the others show. */
    follow(event) {
      const next = new Map();
      const add = (window, uri, language) => {
        next.set(window, windows.get(window) ?? { window });
        show(next.get(window), uri, language);
      };
      // `select` says when the editor there is another one.
      const { uri, language } = windows.get(event.front) ?? windows.get(front);
      add(event.front, uri, language);
      for (const { window, path, language } of event.others) add(window, path ? resourceOf(path) : undefined, language);
      ({ front } = event);
      windows = next;
    },
    click(event) {
      const view = [...windows.values()].find(view => view.revision === event.revision);
      const command = view?.visible.find(item => item.id === event.id)?.command;
      if (command?.id) dispatch(execute(command.id, command.arguments ?? []));
    },
    service: {
      $setLanguageStatus(handle, status) {
        entries.set(handle, status);
        refresh();
      },
      $removeLanguageStatus(handle) {
        if (entries.delete(handle)) refresh();
      },
    },
  };
}
