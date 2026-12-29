// VS Code's Markdown extension with the language features of features.cjs in
// place of its language server. build-markdown.mjs bundles it.
import * as vscode from 'vscode';
import { CommandManager } from 'upstream/commandManager';
import { registerMarkdownCommands } from 'upstream/commands/index';
import { registerResourceDropOrPasteSupport } from 'upstream/languageFeatures/copyFiles/dropOrPasteResource';
import { registerPasteUrlSupport } from 'upstream/languageFeatures/copyFiles/pasteUrlProvider';
import { registerDiagnosticSupport } from 'upstream/languageFeatures/diagnostics';
import { registerUpdateLinksOnRename } from 'upstream/languageFeatures/linkUpdater';
import { registerUpdatePastedLinks } from 'upstream/languageFeatures/updateLinksOnPaste';
import { VsCodeOutputLogger } from 'upstream/logging';
import { MarkdownItEngine } from 'upstream/markdownEngine';
import { getMarkdownExtensionContributions } from 'upstream/markdownExtensions';
import { MdDocumentRenderer } from 'upstream/preview/documentRenderer';
import { createSharedLinkPresentationService, registerLinkPresentationProvider } from 'upstream/preview/linkPresentation/linkPresentationService';
import { MarkdownEditorProvider } from 'upstream/preview/markdownEditorProvider';
import { MarkdownPreviewManager } from 'upstream/preview/previewManager';
import { ExtensionContentSecurityPolicyArbiter } from 'upstream/preview/security';
import { githubSlugifier } from 'upstream/slugify';
import { markdownLanguageIds } from 'upstream/util/file';
import { MdLinkOpener } from 'upstream/util/openDocumentLink';
import { Client } from './client.mjs';
import { registerFeatures } from './features.cjs';
import { registerFileReferences } from './file-references.mjs';
import { colorMissing } from './highlight.mjs';

class Engine extends MarkdownItEngine {
  async render(input, resources) {
    const output = await super.render(input, resources);
    return await colorMissing() ? super.render(input, resources) : output;
  }
}

/** The editor for Markdown in its finished form, as extension.shared.ts registers it. */
function registerEditor(context, opener, contributions, logger, telemetry) {
  const links = createSharedLinkPresentationService(logger);
  const provider = new MarkdownEditorProvider(context.extensionUri, context.globalState, opener, contributions, logger,
    (href, from) => links.openLink(href, from), telemetry);
  const more = ['rename', 'triggerSuggest', 'zoomIn', 'zoomOut', 'resetZoom'].map(name => 'markdown.editor.' + name);
  const own = context.extension.packageJSON.contributes.commands.filter(command => command.$generated).map(({ command }) => command);
  return vscode.Disposable.from(links, registerLinkPresentationProvider(links), provider,
    vscode.window.onDidChangeWindowState(({ focused }) => { if (focused) links.refresh(); }),
    ...[...own, ...more].map(id => vscode.commands.registerCommand(id, () => provider.executeCommand(id))),
    vscode.window.registerCustomEditorProvider(MarkdownEditorProvider.viewType, provider, {
      webviewOptions: { retainContextWhenHidden: true }, supportsMultipleEditorsPerDocument: true,
    }));
}

export function activate(context) {
  const { subscriptions } = context;
  const contributions = getMarkdownExtensionContributions(context);
  const logger = new VsCodeOutputLogger();
  const engine = new Engine(contributions, githubSlugifier, logger);
  const client = new Client(registerFeatures(context));
  const security = new ExtensionContentSecurityPolicyArbiter(context.globalState, context.workspaceState);
  const commands = new CommandManager();
  const renderer = new MdDocumentRenderer(engine, context, security, contributions, logger);
  const opener = new MdLinkOpener(client);
  const previews = new MarkdownPreviewManager(renderer, logger, contributions, opener, context.workspaceState);
  const telemetry = { sendTelemetryEvent() {}, dispose() {} };
  subscriptions.push(contributions, logger, previews,
    registerMarkdownCommands(commands, previews, telemetry, security, engine),
    registerEditor(context, opener, contributions, logger, telemetry),
    registerDiagnosticSupport(markdownLanguageIds, commands),
    registerFileReferences(client),
    registerResourceDropOrPasteSupport(markdownLanguageIds, engine),
    registerPasteUrlSupport(markdownLanguageIds, engine),
    registerUpdatePastedLinks(markdownLanguageIds, client),
    registerUpdateLinksOnRename(client),
    vscode.workspace.onDidChangeConfiguration(() => previews.updateConfiguration()));
}
