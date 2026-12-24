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
  let uri, language, revision = 0;
  let visible = [];

  function refresh(changedDocument = false) {
    const matching = uri ? [...entries.values()].filter(status =>
      score(status.selector, uri, language, true) > 0) : [];
    matching.sort((a, b) => b.severity - a.severity ||
      a.source.localeCompare(b.source) || a.id.localeCompare(b.id));
    // A new provider object can have identical text and a different command.
    // Updates from unrelated languages must not invalidate the current menu.
    if ((!changedDocument || !matching.length) && matching.length === visible.length &&
        matching.every((item, index) => item === visible[index])) return;
    visible = matching;
    send({ type: 'languageStatus', revision: ++revision, items: matching.map(present) });
  }

  return {
    select(doc) {
      const next = doc && (doc.uri ?? resourceOf(doc.path));
      if (uri?.toString() === next?.toString() && language === doc?.languageId) return;
      uri = next;
      language = doc?.languageId;
      refresh(true);
    },
    click(event) {
      if (event.revision !== revision) return;
      const command = visible.find(item => item.id === event.id)?.command;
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
