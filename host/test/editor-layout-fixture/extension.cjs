const {
  commands, window, workspace, Range, Selection, TextEditorRevealType, TextEditorSelectionChangeKind, Uri,
} = require('vscode');

exports.activate = context => {
  const respond = value => window.showInformationMessage(JSON.stringify(value));
  const groups = () => window.tabGroups.all.map(group => group.tabs.map(tab => tab.label));
  const identities = new WeakMap();
  let nextId = 1;
  const identity = value => {
    if (!identities.has(value)) identities.set(value, nextId++);
    return identities.get(value);
  };
  const position = point => [point.line, point.character];
  const viewport = ranges => ranges.map(range => [...position(range.start), ...position(range.end)]);
  const selections = values => values.map(s => [...position(s.anchor), ...position(s.active)]);
  let selectionEvents;
  const events = new WeakMap();
  function splitState(ok) {
    const editors = window.visibleTextEditors.slice().sort((a, b) => a.viewColumn - b.viewColumn);
    const first = editors[0]?.document;
    return {
      focused: window.tabGroups.activeTabGroup.viewColumn, active: window.activeTextEditor?.viewColumn ?? null,
      shared: !!first && editors.every(e => e.document === first), ok,
      documents: workspace.textDocuments.filter(d => d.uri.toString() === first?.uri.toString()).length,
      views: editors.map(({ viewColumn, document, selection }, index) => ({
        column: viewColumn, editor: identity(editors[index]), document: identity(document),
        anchor: position(selection.anchor), cursor: position(selection.active),
        text: document.getText().slice(0, 128).toWellFormed(), version: document.version, dirty: document.isDirty,
      })),
    };
  }
  const focus = () => {
    const active = window.tabGroups.activeTabGroup;
    if (!active.isActive || (!active.tabs.length && active.activeTab !== undefined)) throw new Error('Invalid tab group focus');
    return { focused: active.viewColumn, editor: window.activeTextEditor?.document.fileName ?? null, groups: groups() };
  };
  context.subscriptions.push(
    window.onDidChangeTextEditorSelection(event => {
      if (!selectionEvents) return;
      const kind = ['Mouse', 'Keyboard', 'Command'].find(name => TextEditorSelectionChangeKind[name] === event.kind);
      selectionEvents.push({
        editor: identity(event.textEditor), column: event.textEditor.viewColumn,
        kind: kind ?? 'Unknown', selections: selections(event.selections),
      });
    }),
    commands.registerCommand('test.layoutSelectionSource', async op => {
      try {
        if (op === 'virtual') await window.showTextDocument(Uri.parse('layout-viewport:/pointer.txt'));
        const changes = selectionEvents ?? [];
        selectionEvents = [];
        const editors = window.visibleTextEditors.slice().sort((a, b) => a.viewColumn - b.viewColumn);
        return respond({
          focused: window.tabGroups.activeTabGroup.viewColumn, changes,
          views: editors.map(editor => ({
            editor: identity(editor), scheme: editor.document.uri.scheme, selections: selections(editor.selections),
          })),
        });
      } catch (error) {
        return respond({ error: error.message });
      }
    }),
    commands.registerCommand('test.layoutMotion', async (...moves) => {
      const editor = window.activeTextEditor;
      let observed = [];
      const changes = window.onDidChangeTextEditorSelection(event => observed.push(event));
      try {
        const steps = [];
        for (const move of moves) {
          const [id, ...args] = Array.isArray(move) ? move : [move];
          const before = selections(editor.selections);
          observed = [];
          const result = await commands.executeCommand(id, ...args);
          // Read synchronously at command completion, before yielding to the
          // next extension event or querying the native workbench.
          const after = selections(editor.selections);
          const changed = JSON.stringify(before) !== JSON.stringify(after);
          if (result !== undefined || window.activeTextEditor !== editor) {
            throw new Error(id + ' returned a value or changed editors');
          }
          if (observed.length !== Number(changed) || observed.some(event =>
            event.textEditor !== editor || event.kind !== TextEditorSelectionChangeKind.Command
            || JSON.stringify(selections(event.selections)) !== JSON.stringify(after))) {
            throw new Error(id + ' selection event mismatch: ' + JSON.stringify({
              before, after, events: observed.map(event => [event.kind, selections(event.selections)]),
            }));
          }
          steps.push(after);
        }
        return respond({ focused: editor.viewColumn, steps });
      } catch (error) {
        return respond({ error: error.message });
      } finally {
        changes.dispose();
      }
    }),
    window.onDidChangeTextEditorVisibleRanges(({ textEditor, visibleRanges }) => {
      const previous = events.get(textEditor);
      const last = viewport(visibleRanges);
      const current = JSON.stringify(last);
      events.set(textEditor, {
        count: (previous?.count ?? 0) + 1, last,
        duplicate: previous?.duplicate || current === JSON.stringify(previous?.last),
        stale: previous?.stale || current !== JSON.stringify(viewport(textEditor.visibleRanges)),
      });
    }),
    workspace.registerTextDocumentContentProvider('layout-viewport', {
      provideTextDocumentContent(uri) {
        if (uri.path === '/wrap.txt') return 'ab😀 '.repeat(6000);
        if (uri.path === '/mixed.txt') return 'ab😀 '.repeat(6000) + '\nrow 001 😀';
        const rows = Array.from({ length: 200 }, (_, i) => 'row ' + String(i).padStart(3, '0') + ' 😀');
        if (uri.path === '/before.txt') {
          // One pure deletion and one replacement. Splice in reverse so both
          // offsets refer to the corresponding lines in the modified resource.
          rows.splice(60, 0, ...Array.from({ length: 45 }, (_, i) => 'deleted ' + i));
          rows.splice(5, 6, ...Array.from({ length: 15 }, (_, i) => 'old ' + i));
        }
        return rows.join('\n');
      },
    }),
    commands.registerCommand('test.layoutDiff', async () => {
      try {
        const before = Uri.parse('layout-viewport:/before.txt');
        const after = Uri.parse('layout-viewport:/after.txt');
        await commands.executeCommand('vscode.diff', before, after, 'Viewport comparison');
        const editor = window.activeTextEditor;
        return respond({
          focused: editor.viewColumn, editor: identity(editor), document: identity(editor.document),
          uri: editor.document.uri.toString(), lines: editor.document.lineCount,
        });
      } catch (error) {
        return respond({ error: error.message });
      }
    }),
    commands.registerCommand('test.layoutDiffDocument', async op => {
      try {
        const modified = Uri.joinPath(workspace.workspaceFolders[0].uri, 'local-diff.txt');
        const matches = doc => doc.uri.toString() === modified.toString();
        const count = () => workspace.textDocuments.filter(matches).length;
        if (op === 'closed') {
          return respond({ focused: window.tabGroups.activeTabGroup.viewColumn, documents: count() });
        }
        if (op === 'open') {
          if (count()) throw new Error('Modified file was already open');
          await commands.executeCommand('vscode.diff', Uri.parse('layout-viewport:/before.txt'),
            modified, 'Local comparison');
        }
        let editor = window.activeTextEditor;
        if (!editor || !matches(editor.document)) throw new Error('Expected the modified file');
        if (op === 'cached' && await workspace.openTextDocument(modified) !== editor.document) {
          throw new Error('Opening the URI created a second TextDocument');
        }
        if (op === 'show') {
          editor = await window.showTextDocument(editor.document, { preview: false });
        }
        const doc = editor.document;
        if (window.activeTextEditor !== editor || !matches(doc) || doc.isClosed) {
          throw new Error('Expected an active editor backed by the modified file');
        }
        return respond({
          focused: editor.viewColumn, editor: identity(editor), groups: groups(),
          documents: count(), dirty: doc.isDirty, encoding: doc.encoding, lines: doc.lineCount, length: doc.getText().length,
          first: doc.lineAt(0).text, sample: doc.lineAt(Math.min(146, doc.lineCount - 1)).text,
        });
      } catch (error) {
        return respond({ error: error.message });
      }
    }),
    commands.registerCommand('test.layoutVisibleRanges', async (column, line, atTop = false) => {
      try {
        if (column === 'provider' || column === 'mixed') {
          const file = column === 'provider' ? 'wrap' : 'mixed';
          const editor = await window.showTextDocument(Uri.parse('layout-viewport:/' + file + '.txt'));
          return respond({ focused: editor.viewColumn });
        }
        // Both sides of a comparison are editors. The original isn't looked at here.
        const editors = window.visibleTextEditors.filter(e => !e.document.uri.path.endsWith('/before.txt'))
          .sort((a, b) => a.viewColumn - b.viewColumn);
        if (column !== undefined) {
          const editor = editors.find(e => e.viewColumn === column);
          editor.revealRange(new Range(line, 0, line, 0),
            atTop ? TextEditorRevealType.AtTop : TextEditorRevealType.InCenter);
        }
        return respond({
          focused: window.tabGroups.activeTabGroup.viewColumn,
          views: editors.map(editor => ({
            editor: identity(editor), document: identity(editor.document), cursor: position(editor.selection.active),
            ranges: viewport(editor.visibleRanges), events: events.get(editor) ?? { count: 0 },
          })),
        });
      } catch (error) {
        return respond({ error: error.message });
      }
    }),
    commands.registerCommand('test.layoutCommands', async requested => {
      const available = await commands.getCommands(true);
      if (Array.isArray(requested)) return respond(available.filter(id => requested.includes(id)).sort());
      return respond(available.filter(id => id.startsWith('workbench.action.editorLayout')
        || id === 'vscode.getEditorLayout' || id === 'vscode.setEditorLayout' || id === 'layoutEditorGroups').sort());
    }),
    commands.registerCommand('test.layoutSettings', () => {
      const settings = workspace.getConfiguration('workbench.editor');
      return respond(['closeEmptyGroups', 'openSideBySideDirection', 'openPositioning', 'focusRecentEditorAfterClose']
        .map(key => settings.get(key)));
    }),
    commands.registerCommand('test.layoutFocus', async (id, ...args) => {
      if (id === 'preload') {
        await workspace.openTextDocument(Uri.joinPath(workspace.workspaceFolders[0].uri, 'src', 'main.rs'));
      } else if (id) await commands.executeCommand(id, ...args);
      return respond(focus());
    }),
    commands.registerCommand('test.layoutSplit', async (op, column, ...args) => {
      try {
        let ok = true;
        if (op?.startsWith('workbench.action.')) {
          await commands.executeCommand(op);
        } else if (op === 'show') {
          const old = window.activeTextEditor;
          const opened = await window.showTextDocument(old.document, {
            viewColumn: column, preserveFocus: true, preview: false
          });
          ok = window.activeTextEditor === old && opened !== old && opened.viewColumn === args[0];
        } else if (op === 'closeAll') {
          ok = !await window.tabGroups.close(window.tabGroups.all.map(group => group.activeTab), true);
        } else if (op) {
          const editor = window.visibleTextEditors.find(e => e.viewColumn === column);
          if (!editor) throw new Error('No text editor in column ' + column);
          if (op === 'select') {
            editor.selection = new Selection(...args);
            editor.revealRange(editor.selection);
          } else if (op === 'edit') {
            ok = await editor.edit(builder => builder.replace(editor.selection, args[0]));
          } else if (op === 'save') {
            ok = await editor.document.save();
          } else if (op === 'close') {
            const group = window.tabGroups.all.find(group => group.viewColumn === column);
            ok = await window.tabGroups.close(group.activeTab, true);
          } else throw new Error('Unknown split operation: ' + op);
        }
        return respond(splitState(ok));
      } catch (error) {
        return respond({ error: error.message });
      }
    }),
    commands.registerCommand('test.layoutCloseGroup', async (...columns) => {
      const targets = columns.map(column => window.tabGroups.all.find(group => group.viewColumn === column));
      const closed = targets.length > 0 && targets.every(Boolean)
        && await window.tabGroups.close(targets.length === 1 ? targets[0] : targets);
      return respond({ ...focus(), closed });
    }),
    commands.registerCommand('test.layout', async (id = 'vscode.getEditorLayout', ...args) => {
      try {
        const value = await commands.executeCommand(id, ...args);
        if (id !== 'vscode.getEditorLayout' && value !== undefined) throw new Error('Expected a void layout command');
        const layout = id === 'vscode.getEditorLayout' ? value : await commands.executeCommand('vscode.getEditorLayout');
        return respond({ layout, groups: groups() });
      } catch (error) {
        return respond({ error: error.message });
      }
    }),
  );
};
