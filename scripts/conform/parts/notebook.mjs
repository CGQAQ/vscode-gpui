// Commands and searches in a notebook, each after the other: what they leave
// of the cells, the selection, what is folded, where the user types, and which
// match is the current one.
import purify from 'vs/base/browser/dompurify/dompurify.js';
import { CommandsRegistry } from 'vs/platform/commands/common/commands.ts';
import { IBulkEditService, ResourceTextEdit } from 'vs/editor/browser/services/bulkEditService.ts';
import { ILanguageService } from 'vs/editor/common/languages/language.ts';
import { IModelService } from 'vs/editor/common/services/model.ts';
import { ITextModelService } from 'vs/editor/common/services/resolverService.ts';
import { ITreeSitterLibraryService } from 'vs/editor/common/services/treeSitter/treeSitterLibraryService.ts';
import { TestTreeSitterLibraryService } from 'vs/editor/test/common/services/testTreeSitterLibraryService.ts';
import { Position } from 'vs/editor/common/core/position.ts';
import { Selection } from 'vs/editor/common/core/selection.ts';
import { IConfigurationService } from 'vs/platform/configuration/common/configuration.ts';
import { INotificationService } from 'vs/platform/notification/common/notification.ts';
import { ITelemetryService } from 'vs/platform/telemetry/common/telemetry.ts';
import { UndoRedoGroup } from 'vs/platform/undoRedo/common/undoRedo.ts';
import { IUriIdentityService } from 'vs/platform/uriIdentity/common/uriIdentity.ts';
import { extUri } from 'vs/base/common/resources.ts';
import { IFileService } from 'vs/platform/files/common/files.ts';
import { TextModelResolverService } from 'vs/workbench/services/textmodelResolver/common/textModelResolverService.ts';
import { IClipboardService } from 'vs/platform/clipboard/common/clipboardService.ts';
import { Emitter } from 'vs/base/common/event.ts';
import { Disposable, DisposableStore } from 'vs/base/common/lifecycle.ts';
import { IEditorService } from 'vs/workbench/services/editor/common/editorService.ts';
import { IEditorGroupsService } from 'vs/workbench/services/editor/common/editorGroupsService.ts';
import { INotebookService } from 'vs/workbench/contrib/notebook/common/notebookService.ts';
import { INotebookKernelHistoryService } from 'vs/workbench/contrib/notebook/common/notebookKernelService.ts';
import { CellKind, CellUri, SelectionStateType } from 'vs/workbench/contrib/notebook/common/notebookCommon.ts';
import { CellEditState, CellFocusMode } from 'vs/workbench/contrib/notebook/browser/notebookBrowser.ts';
import { BaseCellViewModel } from 'vs/workbench/contrib/notebook/browser/viewModel/baseCellViewModel.ts';
import { CellDragAndDropController } from 'vs/workbench/contrib/notebook/browser/view/cellParts/cellDnd.ts';
import { FoldingController } from 'vs/workbench/contrib/notebook/browser/controller/foldingController.ts';
import { setupInstantiationService, withTestNotebook } from 'vs/workbench/contrib/notebook/test/browser/testNotebookEditor.ts';
import { FindReplaceState } from 'vs/editor/contrib/find/browser/findState.ts';
import { USUAL_WORD_SEPARATORS } from 'vs/editor/common/core/wordHelper.ts';
import { NotebookFindFilters } from 'vs/workbench/contrib/notebook/browser/contrib/find/findFilters.ts';
import { FindModel } from 'vs/workbench/contrib/notebook/browser/contrib/find/findModel.ts';
import { NotebookFindScopeType } from 'vs/workbench/contrib/notebook/common/notebookCommon.ts';
import 'vs/workbench/contrib/notebook/browser/contrib/cellCommands/cellCommands.ts';
import 'vs/workbench/contrib/notebook/browser/contrib/clipboard/notebookClipboard.ts';
import 'vs/workbench/contrib/notebook/browser/contrib/navigation/arrow.ts';
import 'vs/workbench/contrib/notebook/browser/controller/editActions.ts';
import 'vs/workbench/contrib/notebook/browser/controller/executeActions.ts';
import 'vs/workbench/contrib/notebook/browser/controller/insertCellActions.ts';

// Without a page there is nothing to clean. Names of headings only lose their tags.
Object.assign(purify, { addHook() {}, removeAllHooks() {}, sanitize: text => String(text).replace(/<[^>]*>/g, '') });
// There are no editors. Each would start at the beginning of its text.
BaseCellViewModel.prototype.getSelectionsStartPosition = function () { return this.focusMode === CellFocusMode.Editor ? [new Position(1, 1)] : undefined; };
const { Preview, Editing } = CellEditState, MARSHALLED_CELL = 13;
const kindOf = language => language === 'markdown' ? CellKind.Markup : CellKind.Code;

/** What the real editor has and the one of the tests does not. */
function complete(editor, model, services, store) {
  const { eventDispatcher } = model._viewContext;
  const changed = store.add(new Emitter()), clicked = store.add(new Emitter());
  Object.assign(editor, {
    onDidChangeModel: changed.event, onDidChangeCellState: eventDispatcher.onDidChangeCellState, onMouseUp: clicked.event,
    isReadOnly: false, activeKernel: undefined, codeEditors: [], hasEditorFocus: () => true, focus() {}, setOptions() {}, focusView() {},
    getPreviousVisibleCellIndex: index => model.getPreviousVisibleCellIndex(index), executeNotebookCells: async () => {},
    getSelectionViewModels: () => [...new Set(model.getSelections().flatMap(({ start, end }) => model.viewCells.slice(start, end)))],
    focusElement: cell => model.updateSelectionsState({ kind: SelectionStateType.Handle, primary: cell.handle, selections: [cell.handle] }),
    async focusNotebookCell(cell, item) {
      if (item === 'editor') cell.isInputCollapsed = false;
      editor.focusElement(cell);
      cell.updateEditState(item === 'editor' ? Editing : Preview, 'focusNotebookCell');
      for (const other of model.viewCells) if (other !== cell) other.focusMode = CellFocusMode.Container;
      cell.focusMode = item === 'editor' ? CellFocusMode.Editor : CellFocusMode.Container;
    },
  });
  const folding = store.add(new FoldingController(editor));
  changed.fire();
  editor.getContribution = id => id === FoldingController.id && folding;
  const pane = { getId: () => 'workbench.editor.notebook', getControl: () => editor };
  services.stub(IEditorService, { activeEditorPane: pane, activeEditor: {} });
}

/** The services that commands ask for. */
function serve(store) {
  const services = setupInstantiationService(store);
  let copied;
  const languages = services.get(ILanguageService);
  for (const id of ['plaintext', 'markdown', 'python', 'rust']) store.add(languages.registerLanguage({ id }));
  services.stub(IUriIdentityService, { asCanonicalUri: uri => uri, extUri });
  services.stub(ITreeSitterLibraryService, new TestTreeSitterLibraryService());
  services.stub(IFileService, { hasProvider: () => false });
  services.stub(ITextModelService, store.add(services.createInstance(TextModelResolverService)));
  services.stub(ITelemetryService, { publicLog2() {} });
  services.stub(INotificationService, { warn() {} });
  services.stub(IEditorGroupsService, {});
  services.stub(INotebookKernelHistoryService, { getKernels: () => ({ all: [] }) });
  services.stub(INotebookService, { setToCopy(items) { copied = { items, isCopy: true }; }, getToCopy: () => copied });
  services.stub(IClipboardService, { writeText() {} });
  return services;
}

/** Edits of texts and cells that are one step of Undo. */
function bulk(services, editor) {
  return { async apply(edits) {
    const group = new UndoRedoGroup(), { textModel } = editor;
    const texts = edits.filter(edit => edit instanceof ResourceTextEdit);
    for (const { resource, textEdit } of texts) {
      const cell = editor.getViewModel().viewCells.find(cell => cell.uri.toString() === resource.toString());
      const model = await cell.resolveTextModel();
      model.pushStackElement();
      model.pushEditOperations(null, [textEdit], () => null, group);
      model.pushStackElement();
    }
    const cells = edits.filter(edit => !texts.includes(edit)).map(edit => edit.cellEdit);
    const before = { kind: SelectionStateType.Index, focus: editor.getFocus(), selections: editor.getSelections() };
    if (cells.length) textModel.applyEdits(cells, true, before, () => undefined, group, true);
  } };
}

/** The commands of the find box. The matches in what is only formatted need a page. */
function finder(editor, model, store) {
  // VS Code counts the cells with matches here where it means all matches.
  FindModel.prototype._updateCurrentMatch = function (matches, position) {
    this._currentMatch = position % matches.reduce((sum, match) => sum + match.length, 0);
    this.set(matches, false);
    const { index, remainder } = this._findMatchesStarts.getIndexOf(this._currentMatch);
    this.highlightCurrentFindMatchDecoration(index, remainder);
  };
  editor.changeModelDecorations = change => change({ deltaDecorations: (_, all) => all.map(({ ownerId, decorations }) => ({ ownerId, decorations })) });
  editor.deltaCellDecorations = () => [];
  editor.find = async (text, options) => {
    // As if every cell was on the screen: a search in the others has other rules for the end of a line.
    for (const cell of model.viewCells) await cell.resolveTextModel(), cell.assertTextModelAttached = () => true;
    return model.find(text, options).filter(match => match.length > 0);
  };
  editor.setCellEditorSelection = () => {};
  editor.revealInView = async () => {};
  editor.revealRangeInCenterIfOutsideViewportAsync = async () => {};
  const state = store.add(new FindReplaceState());
  const find = store.add(new FindModel(editor, state, { inspect: () => ({ value: USUAL_WORD_SEPARATORS }) }));
  const settle = async () => { await find.research(); await new Promise(done => setTimeout(done)); };
  return {
    async change({ text, scope, only, ...options }) {
      const names = { case: 'matchCase', word: 'wholeWord', regex: 'isRegex' };
      const change = { isRevealed: true, ...(text !== undefined && { searchString: text }) };
      for (const [name, value] of Object.entries(options)) change[names[name]] = value;
      const place = scope ? { findScopeType: NotebookFindScopeType.Cells, selectedCellRanges: editor.getSelections() } : { findScopeType: NotebookFindScopeType.None };
      change.filters = new NotebookFindFilters(only !== 'code', false, only !== 'markup', false, place);
      state.change(change, false);
      await settle();
    },
    async step(previous) { await settle(); find.find({ previous }); await new Promise(done => setTimeout(done)); },
    async found() {
      await settle();
      const count = find.findMatches.reduce((sum, match) => sum + match.length, 0);
      if (!count || find.currentMatch < 0) return { count };
      const { cell, match: { range } } = find.getCurrentMatch();
      return { count, now: [model.getCellIndex(cell), range.startLineNumber - 1, range.startColumn - 1, range.endLineNumber - 1, range.endColumn - 1] };
    },
  };
}

/** As if a cell came down on another one, such as `drop 1 3 below copy`. */
function drop(editor, model, [from, over, direction, copy]) {
  const [cell, target] = [from, over].map(at => model.cellAt(Number(at)));
  if (cell === target) return;
  const notebookEditor = new Proxy(editor, { get: (editor, name) => ({
    getDomNode: () => ({ getBoundingClientRect: () => ({ height: 100 }) }),
    notebookOptions: { computeBottomToolbarDimensions: () => ({ bottomToolbarGap: 0 }) },
  })[name] ?? (typeof editor[name] === 'function' ? editor[name].bind(editor) : editor[name]) });
  const list = { getCellViewScrollTop: () => 0, elementHeight: () => 0, scrollTop: 0 }, held = copy === 'copy';
  const controller = Object.create(CellDragAndDropController.prototype, { notebookEditor: { value: notebookEditor }, list: { value: list } });
  controller._dropImpl(cell, direction, { ctrlKey: held, altKey: held }, target);
}

async function play({ cells, at: [focus, ...ranges], fold = [], typing, steps }) {
  const store = new DisposableStore(), services = serve(store), results = [];
  const edits = {};
  services.stub(IBulkEditService, edits);
  await withTestNotebook(cells.map(([language, text]) => [text, language, kindOf(language), [], {}]), async (editor, model) => {
    Object.assign(edits, bulk(services, editor));
    complete(editor, model, services, store);
    const texts = services.get(ITextModelService), models = services.get(IModelService), languages = services.get(ILanguageService);
    store.add(texts.registerTextModelContentProvider(CellUri.scheme, { async provideTextContent(uri) {
      const cell = model.viewCells.find(cell => cell.uri.toString() === uri.toString());
      return models.getModel(uri) ?? models.createModel({ create: () => ({ textBuffer: cell.textBuffer, disposable: Disposable.None }) }, languages.createById(cell.language), uri);
    } }));
    const run = (id, ...args) => services.invokeFunction(CommandsRegistry.getCommand(id).handler, ...args);
    const select = () => {
      const selections = ranges.map(([start, end]) => ({ start, end }));
      model.updateSelectionsState({ kind: SelectionStateType.Index, focus: { start: focus, end: focus + 1 }, selections });
    };
    for (const index of fold) await run('notebook.fold', { index });
    select();
    if (typing) {
      await editor.focusNotebookCell(model.cellAt(focus), 'editor');
      select();
      await model.cellAt(focus).resolveTextModel();
      const places = typing.map(([line, column]) => new Selection(line + 1, column + 1, line + 1, column + 1));
      Object.defineProperty(model.cellAt(focus), 'getSelectionsStartPosition', { value: () => places.map(place => place.getStartPosition()) });
    }
    const state = () => {
      const list = model.viewCells, hidden = model.getHiddenRanges().flatMap(({ start, end }) => Array.from({ length: end - start + 1 }, (_, i) => start + i));
      const active = editor.getActiveCell();
      return {
        cells: list.map(cell => [cell.language, cell.getText().replaceAll('\r\n', '\n')]), at: [model.getFocus().start, ...model.getSelections().map(({ start, end }) => [start, end])],
        hidden, editing: list.flatMap((cell, index) => cell.cellKind === CellKind.Markup && cell.getEditState() === Editing ? [index] : []),
        typing: active?.focusMode === CellFocusMode.Editor,
      };
    };
    let last = state(), find;
    const first = last;
    for (const step of steps) {
      const [id, on] = [].concat(step);
      if (id === 'undo' || id === 'redo') await model[id]();
      else if (id === 'next' || id === 'previous') await find.step(id === 'previous');
      else if (id.startsWith?.('drop ')) drop(editor, model, id.split(' ').slice(1));
      else if (typeof id === 'object') await (find ??= finder(editor, model, store)).change(id);
      else await run(id, ...(on === undefined ? [] : [{ $mid: MARSHALLED_CELL, ui: true, cell: model.cellAt(on), notebookEditor: editor }]));
      const now = state(), result = { run: id, ...(on !== undefined && { on }) };
      for (const [key, value] of Object.entries(now)) if (JSON.stringify(value) !== JSON.stringify(last[key])) result[key] = value;
      if (find) {
        const found = await find.found();
        if (JSON.stringify(found) !== JSON.stringify(last.found)) result.found = found;
        now.found = found;
      }
      results.push(result);
      last = now;
    }
    results.first = first;
  }, services);
  return results;
}

/** Each case with what its steps leave, as one line of JSON for conform-parts.mjs. */
export async function tell(given) {
  const cases = [];
  for (const item of given) {
    const { cells, at, fold, typing } = item;
    // A few random ones stop VS Code itself.
    const steps = await play(item).catch(error => console.error(`Left out: ${JSON.stringify(item)}\n${error.message.split('\n')[0]}`));
    if (!steps) continue;
    cases.push({ cells, at, ...(fold && { fold }), ...(typing && { typing }), steps });
  }
  // Timers of the editor would go on.
  process.stdout.write(JSON.stringify({ cases }), () => process.exit());
}
