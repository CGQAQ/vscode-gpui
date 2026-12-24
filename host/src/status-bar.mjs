import { CancellationToken } from 'vs/base/common/cancellation.js';
import { hash } from 'vs/base/common/hash.js';
import { ExtensionIdentifier } from 'vs/platform/extensions/common/extensions.js';
import { asStatusBarItemIdentifier } from 'vs/workbench/api/common/extHostTypes.js';
import { statusLabel, statusParts } from './item-icons.mjs';
import { plainTip } from './rich-tips.mjs';

const isText = value => value === undefined || typeof value === 'string';
const fits = item => item && typeof item.id === 'string' && item.id && typeof item.name === 'string' && typeof item.text === 'string'
  && ['left', 'right'].includes(item.alignment) && isText(item.command) && isText(item.tooltip)
  && (item.priority === undefined || typeof item.priority === 'number')
  && (item.accessibilityInformation === undefined || typeof item.accessibilityInformation?.label === 'string');

/** What a screen reader says: icons by their names, and the tooltip. */
function spokenOf(text, tooltip, information) {
  if (information) return information.label;
  const words = text.replace(/\$\((.*?)\)/g, ' $1 ').trim();
  return [words, tooltip?.value ?? tooltip].filter(Boolean).join(', ');
}

/** The entries of extensions, and those that they have before they run. */
export function statusBar({ ext, extensions, log, send, execute, dispatch }) {
  const entries = new Map();
  let nextRevision = 0;

  const service = {
    $setEntry(entryId, statusId, extension, name, text, tooltip, provides, command,
      color, backgroundColor, alignLeft, priority, accessibilityInformation) {
      const id = String(entryId);
      const placement = entries.get(id)?.placement ?? {
        left: alignLeft, priority: priority ?? 0, secondary: hash(extension ?? statusId),
      };
      const revision = ++nextRevision;
      // Commands with arguments can refer to private objects cached by
      // ExtHostCommands. Keep their delegate and arguments in this process.
      entries.set(id, { entryId, placement, revision, command: text ? command : undefined, tooltip, provides });
      const label = statusLabel(text, name);
      send({ type: 'status', id, ...label, parts: statusParts(text, label.text),
        ...placement, revision, command: command?.id, ...provides ? { asks: true } : plainTip(tooltip),
        spoken: spokenOf(text, provides ? undefined : tooltip, accessibilityInformation),
        color: typeof color === 'string' ? color : color && { id: color.id },
        background: backgroundColor?.id });
    },
    $disposeEntry(entryId) {
      const id = String(entryId);
      entries.delete(id);
      send({ type: 'status', id, text: '' });
    },
  };

  return {
    service,
    click({ id, revision }) {
      const entry = entries.get(id);
      if (!entry || revision !== entry.revision || !entry.command?.id) return;
      dispatch(execute(entry.command.id, entry.command.arguments ?? []));
    },
    tip({ id }) {
      const entry = entries.get(id);
      return entry?.provides ? ext.ExtHostStatusBar.$provideTooltip(entry.entryId, CancellationToken.None) : entry?.tooltip;
    },
    /** `contributes.statusBarItems`, which are there before an extension runs. */
    start() {
      const added = [];
      for (const { identifier, displayName, name, contributes, enabledApiProposals } of extensions) {
        if (!contributes?.statusBarItems) continue;
        if (!enabledApiProposals?.includes('contribStatusBarItems')) {
          log('The statusBarItems is proposed API · ' + identifier.value);
          continue;
        }
        for (const item of [contributes.statusBarItems].flat()) {
          if (!fits(item)) {
            log('Invalid status bar item contribution. · ' + identifier.value);
            continue;
          }
          const id = asStatusBarItemIdentifier(identifier, item.id);
          const alignLeft = item.alignment === 'left', priority = item.priority ?? 0;
          const title = item.name || displayName || name;
          service.$setEntry(id, id, ExtensionIdentifier.toKey(identifier), title, item.text, item.tooltip, false,
            item.command ? { id: item.command, title } : undefined, undefined, undefined, alignLeft, priority, item.accessibilityInformation);
          added.push({ entryId: id, alignLeft, command: item.command, priority, name: title, text: item.text,
            tooltip: item.tooltip, accessibilityInformation: item.accessibilityInformation });
        }
      }
      ext.ExtHostStatusBar.$acceptStaticEntries(added);
    },
  };
}
