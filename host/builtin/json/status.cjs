// What the status bar says about the schemas of the file in front.
const v = require('vscode');
const downloads = require('./downloads.cjs');
const trusted = require('./trusted.cjs');

const resolveError = 0x10000;
const problem = item => typeof item.code === 'number' && item.code >= resolveError;
const about = item => item.relatedInformation?.[0]?.location.uri;
const open = (setting, title) => ({ command: 'workbench.action.openSettings', arguments: [setting], title });
const gear = tooltip => ({ iconPath: new v.ThemeIcon('gear'), tooltip });

/** Trust the place of a schema, or change the setting if it isn't known. */
function trustCommand(item, title) {
  const uri = about(item);
  return uri ? { command: '_json.configureTrustedDomains', arguments: [uri.toString(true)], title } : open(trusted.setting, title);
}

function showSchemas(associations) {
  return async ({ schemas, uri }) => {
    const all = await associations.all();
    const groups = [[], [], []];
    for (const schema of schemas) {
      const parsed = v.Uri.parse(schema);
      const known = all.find(item => v.Uri.parse(item.uri).toString() === parsed.toString());
      if (known?.extension) {
        groups[0].push({ label: known.label, detail: 'Configured by extension: ' + known.extension, uri: parsed,
          buttons: [{ iconPath: new v.ThemeIcon('extensions'), tooltip: 'Open Extension' }],
          press: () => v.commands.executeCommand('workbench.extensions.action.showExtensionsWithIds', [known.extension]) });
      } else if (known?.label) {
        groups[1].push({ label: known.label, detail: known.folder ? 'Configured in workspace settings' : 'Configured in user settings',
          uri: parsed, buttons: [gear('Open Settings')],
          press: () => v.commands.executeCommand(known.folder ? 'workbench.action.openWorkspaceSettingsFile' : 'workbench.action.openSettingsJson') });
      } else groups[2].push({ label: schema, uri: parsed });
    }
    const items = groups.flat();
    if (!items.length) {
      items.push({ label: 'No schema configured for this file', buttons: [gear('Open Settings')],
        press: () => v.commands.executeCommand('workbench.action.openSettingsJson') });
    }
    items.push({ label: '', kind: v.QuickPickItemKind.Separator }, { label: 'Learn more about JSON schema configuration...',
      uri: v.Uri.parse('https://code.visualstudio.com/docs/languages/json#_json-schemas-and-settings') });
    const pick = v.window.createQuickPick();
    pick.placeholder = 'Select the schema to use for ' + uri;
    pick.items = items;
    pick.onDidAccept(() => {
      const target = pick.selectedItems[0]?.uri;
      if (!target) return;
      pick.dispose();
      v.commands.executeCommand('vscode.open', target);
    });
    pick.onDidTriggerItemButton(({ item }) => item.press());
    pick.onDidHide(() => pick.dispose());
    pick.show();
  };
}

module.exports = function createStatus(context, { languages, associations, schemasOf }) {
  const issues = new Map(), limits = new Map();
  const status = v.languages.createLanguageStatusItem('json.projectStatus', languages);
  status.name = 'JSON Validation Status';
  let issue, limit, asked = 0;
  const front = () => v.window.activeTextEditor?.document;
  const key = doc => doc.uri.toString();

  function entry(id, name, text, detail, severity, command) {
    const item = v.languages.createLanguageStatusItem(id, languages);
    Object.assign(item, { name, text, detail, severity, command });
    return item;
  }
  function showIssue() {
    issue?.dispose();
    const doc = front(), found = doc && issues.get(key(doc));
    issue = undefined;
    if (!found) return;
    let detail = 'Unable to resolve schema', command = { command: '_json.retryResolveSchema', title: 'Retry' };
    // This extension only runs in a trusted window, so there is nothing to say about that.
    if (!v.workspace.getConfiguration().get(downloads.enabled)) {
      detail = 'Download disabled';
      command = open(downloads.enabled, 'Configure');
    } else if (found.code === resolveError + downloads.codes.location) {
      detail = 'Location untrusted';
      command = trustCommand(found, 'Configure Trusted Domains');
    }
    issue = entry('json.schemaStatus', 'JSON Schema Status', 'Schema download issue', detail, v.LanguageStatusSeverity.Error, command);
  }
  function showLimit() {
    limit?.dispose();
    const doc = front(), count = doc && limits.get(key(doc));
    limit = count && entry('json.documentSymbolsStatus', 'JSON Outline Status', 'Outline',
      `only ${count} document symbols shown for performance reasons`, v.LanguageStatusSeverity.Warning, open('json.maxItemsComputed', 'Configure'));
  }
  async function update() {
    const doc = front(), turn = ++asked;
    if (!doc || !languages.includes(doc.languageId)) return;
    const schemas = await schemasOf(doc) ?? [];
    if (turn !== asked) return;
    status.text = schemas.length ? 'Schema validated' : 'No schema validation';
    status.detail = !schemas.length ? 'no JSON schema configured'
      : schemas.length === 1 ? 'JSON schema configured' : 'multiple JSON schemas configured';
    status.command = { command: '_json.showAssociatedSchemaList', title: 'Show Schemas', arguments: [{ schemas, uri: key(doc) }] };
  }
  context.subscriptions.push(
    status, { dispose() { issue?.dispose(); limit?.dispose(); } },
    v.commands.registerCommand('_json.showAssociatedSchemaList', showSchemas(associations)),
    v.window.onDidChangeActiveTextEditor(() => {
      showIssue();
      showLimit();
      void update();
    }),
    v.workspace.onDidCloseTextDocument(doc => {
      issues.delete(key(doc));
      limits.delete(key(doc));
    }),
    v.languages.registerCodeActionsProvider(languages, {
      provideCodeActions(_doc, _range, { diagnostics }) {
        return diagnostics.flatMap(item => {
          let command;
          if (item.code === resolveError + downloads.codes.location) command = trustCommand(item, 'Configure Trusted Domains...');
          if (item.code === resolveError + downloads.codes.disabled) command = open(downloads.enabled, 'Enable Schema Downloading...');
          if (!command) return [];
          const action = new v.CodeAction(command.title, v.CodeActionKind.QuickFix);
          return [Object.assign(action, { command, diagnostics: [item], isPreferred: true })];
        });
      },
    }, { providedCodeActionKinds: [v.CodeActionKind.QuickFix] }),
  );
  void update();

  return {
    /** The problems of a file without those that the user doesn't want to see. */
    validated(doc, problems) {
      const found = problems.find(problem), old = issues.get(key(doc));
      if (found) issues.set(key(doc), found);
      else issues.delete(key(doc));
      if (doc === front()) {
        if (found?.message !== old?.message || found?.code !== old?.code) showIssue();
        void update();
      }
      return v.workspace.getConfiguration().get(downloads.enabled) ? problems : problems.filter(item => !problem(item));
    },
    /** The outline of a file, with one more entry than it may have. */
    outlined(doc, items, most) {
      const count = list => list.reduce((sum, item) => sum + 1 + count(item.children ?? []), 0);
      const full = count(items) > most ? most : undefined;
      if (limits.get(key(doc)) === full) return;
      if (full) limits.set(key(doc), full);
      else limits.delete(key(doc));
      if (doc === front()) showLimit();
    },
  };
};
