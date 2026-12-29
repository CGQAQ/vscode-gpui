import { say } from './words.mjs';

const clipboard = [
  { id: 'editor.action.clipboardCutAction', title: say('Cut') },
  { id: 'editor.action.clipboardCopyAction', title: say('Copy') },
  { id: 'editor.action.clipboardPasteAction', title: say('Paste') },
].map((item, index) => ({ ...item, visible: 1, enabled: 1, group: '5_cutcopypaste', order: index + 1 }));

/**
 * The context menu of webviews and custom editors. The page sends what its
 * elements say about themselves in `data-vscode-context`. As in Code - OSS,
 * this decides about the entries and goes to the command as its argument.
 */
export function createPageMenus({ panels, menus, send, dispatch, execute }) {
  let last;

  function build({ panel, context }) {
    const webviewId = panels.viewType(panel);
    if (!webviewId) return;
    const values = { ...context, webviewId };
    const own = context.preventDefaultContextMenuItems ? [] : clipboard;
    return { webviewId, items: menus.page(values, own) };
  }

  return {
    pageMenu({ id, panel, context }) {
      last = { id, panel, context };
      send({ type: 'pageMenu', id, items: build(last)?.items ?? [] });
    },
    // The menu can stay open while its page closes or a condition changes.
    pageCommand({ id, command }) {
      if (last?.id !== id) return;
      const menu = build(last);
      if (menu && menus.enabledCommand(menu.items, command)) {
        dispatch(execute(command, [{ ...last.context, webview: menu.webviewId }]));
      }
    },
  };
}
