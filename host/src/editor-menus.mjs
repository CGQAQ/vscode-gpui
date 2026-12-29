import { URI } from 'vs/base/common/uri.js';
import { gutterMenus } from './diff-gutter.mjs';
import { resource } from './diff-documents.mjs';
import { codicon } from './extensions.mjs';
import { tabResource } from './tabs.mjs';
import { say } from './words.mjs';

/** Menus that need a proposal, and only extensions fill. */
export const editorProposals = new Map([
  ['editor/context/share', 'contribShareMenu'],
  ['editor/title/context/share', 'contribShareMenu'],
  ['explorer/context/share', 'contribShareMenu'],
  ['file/share', 'contribShareMenu'],
  ['editor/content', 'contribEditorContentMenu'],
  ['multiDiffEditor/resource/title', 'contribMultiDiffEditorMenus'],
]);

/** Places with buttons in an editor. The window says which ones it shows. */
export const buttonMenus = ['editor/content', 'multiDiffEditor/content', 'multiDiffEditor/resource/title', ...gutterMenus];

/** Menus inside those of the menu bar, by their names in the window. */
export const barMenus = { share: 'file/share', copy: 'menuBar/edit/copy' };

/** A text of a comparison knows on which side it is. */
export function sideKeys(side) {
  if (!side) return;
  const old = side === 'original';
  return { inDiffEditor: true, isInDiffEditor: true, isInDiffLeftEditor: old, isInDiffRightEditor: !old, ...old && { editorReadonly: true } };
}

/** What a command in such a place is about. `text` is the address of a side. */
export const placeResource = ({ tab, uri, side, text }) => text ? resource(text, side === 'original' ? 'old' : 'new')
  : uri ? URI.parse(uri, true) : tabResource(tab);

// Where VS Code has them (clipboard.ts, editor.contribution.ts, debug.contribution.ts).
const inner = [
  { parent: 'editor/title', menu: 'editor/title/run', title: say('Run or Debug...'), icon: 'debug-run', group: 'navigation@-1', split: true },
  { parent: 'editor/context', menu: 'editor/context/copy', title: say('Copy As'), group: '9_cutcopypaste@3' },
  { parent: 'editor/context', menu: 'editor/context/share', title: say('Share'), group: '11_share@-1', when: 'resourceScheme != output && editorTextFocus' },
  { parent: 'editor/title/context', menu: 'editor/title/context/share', title: say('Share'), group: '11_share@-1', when: '!multipleEditorsSelectedInGroup' },
  { parent: 'explorer/context', menu: 'explorer/context/share', title: say('Share'), group: '11_share@-1' },
];

/** Puts these menus into their parents, when an extension has something for them. */
export function nestMenus(menus, labels) {
  for (const { parent, menu, title, icon, group, when, split } of inner) {
    if (!menus.has(menu)) continue;
    labels.set(menu, { title, ...(icon && { ...codicon('$(run)'), iconId: icon }) });
    if (!menus.has(parent)) menus.set(parent, []);
    menus.get(parent).push({ submenu: menu, group, when, split });
  }
}

/** The keyboard is in the text beside a line with this number. */
export const lineKeys = editorLineNumber =>
  ({ editorLineNumber, editorFocus: true, editorTextFocus: true, textInputFocus: true, inputFocus: true });
