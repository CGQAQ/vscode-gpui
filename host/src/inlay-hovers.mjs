import { isMacintosh } from 'vs/base/common/platform.js';
import { MarkdownString } from 'vs/base/common/htmlContent.js';
import { hoverPart } from './hovers.mjs';
import { say } from './words.mjs';

const text = value => typeof value === 'string' ? new MarkdownString().appendText(value) : value;

export const partOf = (hint, index) => Array.isArray(hint.label) ? hint.label[index] ?? {} : {};

/** The link that starts a command. */
function commandLink({ id, title, arguments: args }) {
  const uri = `command:${encodeURIComponent(id)}${args?.length ? '?' + encodeURIComponent(JSON.stringify(args)) : ''}`;
  return title ? `${uri} "${title.replace(/["\\\n]/g, ' ')}"` : uri;
}

/** What a hover over a part of an inlay hint says, in the order of VS Code.
 *  `more` asks for hovers at the place that the part leads to. */
export async function hintHovers(hint, index, settings, more) {
  const { location, command, tooltip } = partOf(hint, index);
  const byAlt = settings.getValue('editor.multiCursorModifier') !== 'ctrlCmd';
  const click = (byAlt ? isMacintosh ? 'cmd' : 'ctrl' : isMacintosh ? 'option' : 'alt') + ' + click';
  const help = location ? { value: `Go to Definition (${click})${command ? ', right click for more' : ''}` } : command && {
    value: `[Execute Command](${commandLink(command)}) (${click})`, isTrusted: { enabledCommands: [command.id] },
  };
  return [
    hoverPart([text(hint.tooltip)]), hoverPart([text(tooltip)]),
    ...location ? await more(location) : [],
    help && hoverPart([help]),
    hint.textEdits?.length && hoverPart([{ value: say('Double-click to insert') }]),
  ].filter(Boolean);
}
