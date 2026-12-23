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

export function activate(context) {
  const { subscriptions } = context;
  const contributions = getMarkdownExtensionContributions(context);
  const logger = new VsCodeOutputLogger();
  const engine = new Engine(contributions, githubSlugifier, logger);
  const client = new Client(registerFeatures(context));
  const security = new ExtensionContentSecurityPolicyArbiter(context.globalState, context.workspaceState);
  const commands = new CommandManager();
  const renderer = new MdDocumentRenderer(engine, context, security, contributions, logger);
  const previews = new MarkdownPreviewManager(renderer, logger, contributions, new MdLinkOpener(client), context.workspaceState);
  const telemetry = { sendTelemetryEvent() {}, dispose() {} };
  subscriptions.push(contributions, logger, previews,
    registerMarkdownCommands(commands, previews, telemetry, security, engine),
    registerDiagnosticSupport(markdownLanguageIds, commands),
    registerFileReferences(client),
    registerResourceDropOrPasteSupport(markdownLanguageIds, engine),
    registerPasteUrlSupport(markdownLanguageIds, engine),
    registerUpdatePastedLinks(markdownLanguageIds, client),
    registerUpdateLinksOnRename(client),
    vscode.workspace.onDidChangeConfiguration(() => previews.updateConfiguration()));
}
