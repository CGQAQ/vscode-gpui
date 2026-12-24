// Code OSS editor commands that run on the native text editor. The Rust
// editor_commands module accepts the same list and checks every argument.
export const editorCommands = new Set([
  'type', 'default:type', 'replacePreviousChar', 'default:replacePreviousChar',
  'compositionType', 'default:compositionType', 'compositionStart', 'default:compositionStart',
  'compositionEnd', 'default:compositionEnd', 'paste', 'default:paste', 'cut', 'default:cut',
  'undo', 'default:undo', 'redo', 'default:redo', 'editor.action.selectAll',
  'deleteLeft', 'deleteRight', 'outdent', 'lineBreakInsert',
  'deleteWordLeft', 'deleteWordStartLeft', 'deleteWordEndLeft',
  'deleteWordRight', 'deleteWordStartRight', 'deleteWordEndRight',
  'deleteInsideWord', 'deleteWordPartLeft', 'deleteWordPartRight',
  'editor.action.moveCarretLeftAction', 'editor.action.moveCarretRightAction',
  'editor.action.transposeLetters', 'editor.action.insertFinalNewLine',
  'editor.action.reindentlines', 'editor.action.reindentselectedlines',
  'editor.action.inPlaceReplace.up', 'editor.action.inPlaceReplace.down',
  'editorScroll', 'scrollLineUp', 'scrollLineDown', 'scrollPageUp', 'scrollPageDown',
  'scrollEditorTop', 'scrollEditorBottom', 'scrollLeft', 'scrollRight', 'revealLine',
  'cursorUndo', 'cursorRedo', 'expandLineSelection', 'cancelSelection', 'setSelection',
  'editor.action.setSelectionAnchor', 'editor.action.goToSelectionAnchor',
  'editor.action.selectFromAnchorToCursor', 'editor.action.cancelSelectionAnchor',
  'cursorColumnSelectLeft', 'cursorColumnSelectRight', 'cursorColumnSelectUp',
  'cursorColumnSelectDown', 'cursorColumnSelectPageUp', 'cursorColumnSelectPageDown',
  'columnSelect', 'createCursor', 'lastCursorWordSelect',
]);
const typing = new Set(['type', 'replacePreviousChar', 'compositionType', 'paste']);

/** Reject arguments that Code OSS would, instead of quietly doing nothing. */
export function editorArguments(id, args) {
  const base = id.replace(/^default:/, '');
  const value = args ?? {};
  if (typeof value !== 'object') throw new Error(`Illegal argument for ${id}.`);
  if (typing.has(base) && typeof value.text !== 'string') throw new Error(`${id} needs a text argument.`);
  if (base === 'editorScroll' && typeof value.to !== 'string') throw new Error('editorScroll needs a direction in "to".');
  if (base === 'revealLine' && !['number', 'string'].includes(typeof value.lineNumber)) {
    throw new Error('revealLine needs a lineNumber.');
  }
  return value;
}

/** Fields that tell native which text a command was meant for. */
export const editorTarget = doc => ({
  path: doc.path, tabId: doc.tabId, uri: doc.uri?.toString(), model: doc.model, version: doc.version,
});

/**
 * Commands on the native editor run one after another, as in Code OSS. A key
 * sent before the last one has been typed would otherwise name an old version.
 */
export function createEditorCommands({ active, request }) {
  let last = Promise.resolve();
  function run(message) {
    const turn = last.then(async () => {
      // The user may type while an extension's request is on its way. Native
      // sends the newer text first, so another attempt sees the current version.
      for (let attempt = 0; attempt < 3; attempt++) {
        const doc = active();
        const version = doc?.version;
        const event = message(doc?.path || doc?.uri ? doc : undefined);
        if (!event) return;
        const { ok } = await request(event);
        if (ok || !version || (active() === doc && doc.version === version)) return;
      }
    });
    last = turn.catch(() => {});
    return turn;
  }
  return {
    run,
    /** Run a command on the native editor that currently shows the document. */
    async command(id, args) {
      const value = editorArguments(id, args);
      return run(doc => doc
        ? { type: 'editorCommand', command: id, args: value, ...editorTarget(doc) }
        : { type: 'nativeCommand', id, arg: value });
    },
  };
}
