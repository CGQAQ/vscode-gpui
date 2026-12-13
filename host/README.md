# Node extension host

This workbench loads explicitly selected or workspace-installed extensions in a Node.js child process. The [Code - OSS 1.150.0 extension host](https://github.com/microsoft/vscode/tree/1.150.0/src/vs/workbench/api) provides the actual `vscode` module, activation, API objects and extension lifecycle. GPUI owns the workbench and buffers. Native webviews render extension HTML.

**Trust both the extension and the workspace before launching.** The GPUI workbench defers the host until folder trust is granted. Running the host directly from the command line assumes a trusted folder. Extensions can read files, start processes and use the network with your account's privileges. The child process isolates the UI from extension failures but provides no security sandbox. The workspace is reported as trusted. There is no automatic scan of your VS Code profile, workspace extension recommendations or marketplace.

## Build and test

From the repository root, use Node.js 24, npm, curl and tar.

```sh
npm ci --prefix host
npm run build --prefix host
npm test --prefix host
cargo run -- . --extension examples/workbench-extension
```

Open a saved file and run **GPUI: Inspect Active Document** from the Command Palette. Pass `--extension` again for other trusted extension directories or VSIX files. A directory must contain the manifest, compiled entry point and any runtime dependencies. The Rust launcher extracts VSIX files for the session. The native [Extensions sidebar](../README.md#load-or-install-an-extension) searches Open VSX and verifies downloaded packages before requesting consent. Both registry installs and **Install VSIX for Workspace** save private copies in the application profile for this local workspace. Session-only loads remain available. The host never runs an extension's install scripts. Workspace enablement is stored with the installed packages in the app profile. Disabled packages and extensions that require them are omitted from the activation registry and native icon roots. Their manifests remain available for local details and update checks.

The first build fetches the pinned GitHub source archive and verifies its SHA-256. Subsequent builds use `host/.cache`. The generated `host/dist/host.mjs` includes the [Microsoft MIT notice](CODE-OSS-LICENSE.txt). Keep the production npm dependencies next to `dist` when packaging. See [macOS packaging](../scripts/README.md). Use `CODE_GPUI_NODE` to select a Node executable in development. Storage defaults to `~/.code-gpui` and can be relocated with `CODE_GPUI_DATA_DIR`.

The local tests launch the real process with temporary workspaces and isolated state. A separate optional network test caches a checksum-pinned source archive and verifies individual manifests and TypeScript entry points from [Microsoft's extension samples](https://github.com/microsoft/vscode-extension-samples/tree/ea85cf9019d7d777b666445e6988a712096e0cd9), compiles them with esbuild and runs them unmodified in one host.

```sh
npm run test:upstream --prefix host
```

It checks both desktop and web Hello World samples, completion suggestions, Cat Coding webview messages and Calico Colors view activation plus editor edits. This test exercises the host protocol. Rendering and resource loading require a native webview.

## Bundled language services

Explorer file operations wait up to two seconds for pending language activation. The bundled service uses TypeScript’s file rename edits inside one active workspace project. For unconfigured projects it temporarily includes closed importers within the project discovery limits, skipping common build folders. The service skips an update if an edit would create a new file or if the compiler’s copy differs from the current text. Explorer asks for review even with the language setting set to `"always"`.

The workbench enables [JavaScript and TypeScript](builtin/typescript) on the Node host with `CODE_GPUI_BUILTIN_TYPESCRIPT=1`. The service loads TypeScript 5.9.3 from the app, uses open buffers before disk files and limits module resolution to the workspace and the compiler libraries. It reads one root config per workspace folder, isolates nested roots, creates projects on demand and skips workspace SDKs, build tools and plugins. Project discovery scans at most 5,000 entries and includes up to 512 roots or 16 MiB of source. Open files and their imports are handled independently. Auto-import and quick fixes apply single-file text edits. Compound projects are unsupported.

The workbench sets `CODE_GPUI_BUILTIN_JSON=1` for [JSON and JSONC](builtin/json) in trusted workspaces unless `codeGPUI.json.enabled` is false or extensions are disabled. The built-in extension loads the same `vscode-json-languageservice` (6.0.0-next.5) and `vscode-languageserver-textdocument` (1.0.16) versions as the pinned Code OSS JSON server. It provides schema diagnostics, completions, hovers, symbols, formatting, folding, selection ranges and colors. Settings include `json.schemas`, `json.validate.enable`, `json.format.enable` and `json.format.keepLines`.

Each worker request has a three-second limit and a fresh schema registry. Analysis covers documents up to 2,097,152 UTF-16 code units and the first 128 schema associations. The service prioritizes open schemas, with up to 4 MiB of open schema text per request. A request can read up to 16 local JSON or JSONC schema files of at most 512 KiB each. Remote downloads, symlinks, hard links, hidden paths outside `.vscode` and references crossing workspace roots are disabled.

The workbench sets `CODE_GPUI_BUILTIN_CSS=1` for [CSS, SCSS and Less](builtin/css) in trusted workspaces unless `codeGPUI.css.enabled` is false or extensions are disabled. It uses the pinned Code OSS `vscode-css-languageservice` version 7.0.0-next.4. Local features include property and value completion, hover, diagnostics, quick fixes, formatting, symbols, color presentations, folding, selection ranges, highlights, definitions, references and rename. The service receives the current text and scoped settings. It has no filesystem provider or URL resolver, so it cannot navigate across imports. Each language has its own `validate`, `lint`, `hover`, `completion` and `format` settings.

The workbench sets `CODE_GPUI_BUILTIN_HTML=1` for [HTML](builtin/html) in trusted workspaces unless `codeGPUI.html.enabled` is false or extensions are disabled. The pinned Code OSS `vscode-html-languageservice` version 6.0.0-next.3 supplies tag and attribute completions, hover, symbols, highlights, folding, selection ranges, links, rename, linked editing and formatting. Definitions jump to matching tags and same-page anchors. Links resolve syntactically and open through normal workbench checks. The HTML service has no markup validator.

The [embedded language adapter](builtin/html/embedded.mjs) uses the HTML scanner to find CSS stylesheets, style attributes, JavaScript and TypeScript blocks and inline event handlers. Each request maps UTF-16 positions to in-memory documents and rejects edits that cross a region boundary. The same CSS service handles standalone stylesheets and styles inside HTML. The TypeScript compiler sees only the page and bundled declaration libraries. Classic scripts share page scope, each event handler has local scope and each module gets a separate file. External scripts, data blocks, workspace configurations and imports are excluded. Analysis covers up to 4,096 regions and 64 module scripts per page.

The settings `html.validate.styles` and `html.validate.scripts` control embedded diagnostics. CSS lint and completion settings also apply to inline styles. Disable the corresponding service with `codeGPUI.css.enabled` or `codeGPUI.typescript.enabled` to suppress its other providers. Use `CODE_GPUI_HTML_EMBEDDED_PROBE=1` with the desktop smoke test to check both languages' diagnostics and completion edits in the same unsaved page.

Only single-character editor input triggers automatic HTML tags and attribute quotes. Both the host and native editor check the active document, version and selection before applying the result. Use `CODE_GPUI_HTML_PROBE=1` with the desktop smoke test to check activation, completion, automatic tag closing, linked editing and symbols.

The [shared provider adapter](builtin/language.cjs) runs a separate worker for each of the JSON, stylesheet and HTML extensions. All three use version-checked UTF-16 snapshots and the same three-second and 2,097,152-code-unit limits. Use `CODE_GPUI_CSS_PROBE=1` with the desktop smoke test to check automatic SCSS activation, completion, formatting and symbol navigation.

## Compatibility

[Local file encodings](../docs/file-encoding.md) support explicit `workspace.openTextDocument` decoding, `TextDocument.encoding` changes and the `workbench.action.editor.changeEncoding` picker. Save dirty documents before requesting a different decoder.

[Line endings](../docs/editor-eol.md) stay in sync between the status bar, TextDocument.eol, editor edits and workspace edits, including on single-line files.

Local text editors expose resolved indentation through TextEditor.options. Changing tabSize, insertSpaces or indentSize updates the document and notifies onDidChangeTextEditorOptions listeners. File-specific settings feed formatters and folding. These indentation options do not change the user or workspace configuration.

The build pairs [ExtensionHostMain](https://github.com/microsoft/vscode/blob/1.150.0/src/vs/workbench/api/common/extensionHostMain.ts) with a second upstream RPC endpoint in the same process. Both sides share one version of the [private protocol](https://github.com/microsoft/vscode/blob/1.150.0/src/vs/workbench/api/common/extHost.protocol.ts). Build adapters select the browser entry loader and route output to the workbench. Webview resources use `vscode-resource://local/…` on macOS and `https://vscode-resource.local/…` on Windows. Wry intercepts the Windows origin locally. Use `webview.asWebviewUri` and `webview.cspSource` so that URLs and content security policies match on both platforms. Windows webviews accept local drive paths and exclude UNC shares. The upstream API surface is broader than the services implemented by this workbench.

| Area | Implemented scope |
| --- | --- |
| Activation | Desktop CommonJS and ES modules, browser ES modules and bundled CommonJS entries, manifest commands, startup, workspaceContains, language events, tree and webview views and explicitly supplied dependencies |
| Workspace | One or more local folders, workspace files, `window.showWorkspaceFolderPick` with named roots, local filesystem, workspace file search with per-folder settings and ignore rules, configuration defaults, JSONC updates, settings and file change events, workspace and global extension state |
| Editor | Live editor tabs and tab events, open editor pickers and recent-editor cycling, `workbench.action.reopenClosedEditor`, text diffs, range and whole-line decorations, closing clean tabs, saved file changes, active document and selection, range reveal, open and save requests, multi-buffer text edits and diagnostics |
| Snippets | `contributes.snippets`, `editor.action.insertSnippet`, `TextEditor.insertSnippet`, snippet completion items, linked placeholders, Tab and Shift+Tab |
| Languages | Contributed extensions, filenames, filename patterns and first-line rules, startup `files.associations`, Change Language Mode and `setTextDocumentLanguage`. Highlighting uses the shipped grammars |
| Language providers | Automatic and manual completions with lazy resolution, auto-imports and commands, signature help with overloads and parameter documentation, document and selection formatting, Markdown hovers, document and workspace symbols, smart selection, inlay hints, inline suggestions, CodeLens, semantic tokens, document colors, document highlights, definitions, declarations, type definitions, implementations, references, prepared rename and quick fixes including lazy resolution and commands |
| Commands and menus | Platform-specific keybindings, chords, command arguments and enablement, `setContext`, Command Palette conditions, editor, editor tab and Explorer context menus, editor title menu, ordered groups and nested submenus |
| Product icon themes | `contributes.productIconThemes`, localized picker, JSONC, local TrueType, OpenType and WOFF 1 glyphs, named icon overrides on native controls and extension actions, `contributes.icons` aliases and local glyphs (up to 2,048 definitions, 64 font files and 32 lookup steps per icon across all loaded extensions) |
| [Explorer Timeline](../docs/timeline.md) | `workspace.registerTimelineProvider` for local files and `workspace.registerWorkspaceTimelineProvider`, `onView:timeline` activation, per-source cursors, refresh events, cancellation, theme icons, plain-text tooltips, item commands, `timeline/title` actions and `timeline/item/context` actions with provider-scoped selections. The workbench combines file entries with local Git history. |
| File decorations | `window.registerFileDecorationProvider`, text badges, theme colors, tooltips, folder propagation and change events for local Explorer rows and file tabs. At most 1,024 paths are observed at once. Each provider caches up to 4,096 paths and receives batches of up to 64 requests with a five-second timeout. |
| File icon themes | Native picker for `contributes.iconThemes`, file and folder rules, language IDs, light and high contrast overrides, bounded PNG and simple SVG icons, local TrueType, OpenType and WOFF 1 glyphs with font IDs, sizes and colors |
| Color themes | Local `contributes.themes` extensions, JSONC includes, common TextMate and semantic token foreground colors, native picker persistence, user and trusted workspace color overrides, live scripted webview CSS and `window.onDidChangeActiveColorTheme` |
| UI | Native focus changes, recent user activity and `window.onDidChangeWindowState`, notifications, modal message dialogs, action prompts, single and multi-select quick picks with focus previews, live `createQuickPick` and `createInputBox` sessions with steps, buttons, selection and visibility events, plain and masked input with UTF-16 default selections, live async validation and cancellation, status items with alignment, priority, inline icons, CSS and theme colors, warning and error backgrounds, and command arguments, cancellable progress, clipboard consent, native file/folder dialogs and output |
| Source Control | `createSourceControl`, provider selection, group and resource updates, counts, resource commands, `scm/title`, `scm/resourceGroup/context`, `scm/resourceState/context`, quick diff providers, status bar commands, input text, templates, visibility, enablement and accept commands |
| [Tasks](../docs/tasks.md) | Interactive process, shell and custom terminals in the desktop workbench, rerun and restart with fresh review, task commands and identifier filters, JSONC tasks from all folders and saved workspaces, parallel and sequential dependencies, compound tasks, `promptString`, `pickString`, reviewed command inputs and command variables, background readiness, single-line and multiline problem matchers, extension providers, shell, process and custom executions, lifecycle events and cancellation |
| Testing | Test controllers, lazy discovery, profile selection by kind, run, debug, coverage counts, cancellation, output and failure messages. Continuous profiles, per-test cancellation, 32 in-session results, reruns and test observer events. Detailed historical coverage requires a non-continuous run. |
| Terminals | Per-pane scrollback search, seven `workbench.action.terminal` Find commands for the active extension terminal, Split groups with `location.parentTerminal`, independent pane input, focus and dimensions, Bash and Zsh shell integration with [extension quick fixes](../docs/terminal-fixes.md), working directory picker, scoped environment updates, contributed profile picker, link providers in extension-owned terminals, processes and pseudoterminals, session-scoped environment variable collections for new processes, input, output, resize and lifecycle events |
| Trees | Provider activation, native sidebar rows, lazy expansion, single and multiple selection, command arguments, checkboxes, refresh, reveal, title and item menus, drag and drop between compatible extension trees and disposal |
| Accounts | Extension-provided authentication sessions, account selection, per-host consent and `context.secrets` via macOS Keychain or Windows DPAPI |
| [Notebooks](../docs/notebooks.md) | Serializers, document-only opens, group placement, active and visible editor notifications, contributed notebook toolbar and cell title commands, visible cell status items, multiple cell selections, range reveal, selected-cell execution and cancellation, Save As to a new file of the same type, editable cells, notebook-only `workspace.applyEdit` transactions across open notebooks, controllers, execution, cancellation, text, Markdown, PNG, JPEG, renderer inheritance, renderer APIs, static and kernel preloads, dependency selection and messaging |
| Custom editors | Local text and binary models, selectors, Reopen Editor With, Save As, save, undo, redo and provider backups |
| [Debugging](../examples/counter-debug) | Folder and workspace launch configurations, nested inputs, command variables and debugger aliases, reviewed pre-launch and post-debug tasks, independent concurrent launch groups, folder-qualified compounds, extension and DAP child sessions, session switching and group-scoped `stopAll`, session-specific `debug:` documents for stack frames with a positive `sourceReference`, `debug.asDebugSourceUri` for paused frames, a session-specific loaded script picker with `loadedSources` requests and `loadedSource` events, executable and inline adapters, initial configuration and resolution providers, descriptor and tracker factories, session events, custom requests, source breakpoints with conditions, hit counts and log messages, function and data breakpoints with conditions and hit counts, adapter-provided exception filters with conditions and per-session verification, `exceptionInfo` for paused exceptions with nested causes and stack traces, thread selection, paged call stacks, frame restart, step-in targets, variables, stepping, evaluation, watches and adapter-supported value edits |
| Webviews | Panels, contributed views via `<viewId>.focus` in either side bar, dynamic titles, descriptions and badges, secondary view title actions with Codicons and a native overflow menu, script options, local resource roots, JSON and binary messages, visibility, reveal and disposal |

User settings live under `CODE_GPUI_DATA_DIR/settings.json`. A `.code-workspace` file supplies workspace settings and each `.vscode/settings.json` supplies folder overrides. In single-folder mode the folder supplies workspace settings. Updates without an explicit target stay in the workspace or the resource’s folder. Extensions can update both and receive configuration change events. These settings feed the extension API. Native editor preferences are separate. File watchers coalesce bursts of changes. Where recursive OS events are unavailable, a polling fallback checks up to 5,000 entries and skips `.git`, `target` and `node_modules`. Rapid changes and atomic replacements can be coalesced or classified as creates.

The native bridge tracks nested editor groups in visual order and mirrors all selections in local and provider text editors, preserving direction and UTF-16 coordinates. The first range is primary, and remaining ranges follow document order. Extensions can use `TextEditor.selections`, listen for selection changes, invoke native cursor and [line editing commands](../docs/line-commands.md) and gate actions with `editorHasMultipleSelections`. Each file has one editable tab. Completion lists support up to 2,000 items per request. The editor uses the insertion range when both insert and replace ranges are supplied. Automatic requests follow single-character typing after a 100 ms pause. Registered trigger characters take priority over word suggestions. The editor skips multi-cursor and composing input. Webview views retain the previous editor context, which lets them request edits while the sidebar has focus. Webviews retain state when hidden. Standalone panels with `registerWebviewPanelSerializer` also support `onWebviewPanel` activation on restart. Only the same extension ID and view type receive saved JSON. The serializer must recreate HTML and set `webview.options`. Side bar views and custom editors use separate lifecycles. The host mirrors both group selections and the focused group. Explicit `ViewColumn` values up to Nine create any missing editor groups. `ViewColumn.Beside` follows `workbench.editor.openSideBySideDirection` relative to the active group. An already open file moves to the requested group with its edit history. A request to close a group of tabs fails if any tab has unsaved changes or a notebook save is in progress. External HTTPS links require approval. Custom URL callbacks to the app are unavailable. Each extension output channel retains up to 1 MiB or 10,000 writes in memory for the current session. Log channels have individual log levels. Clipboard requests through the extension API require approval for each read and write. Native open dialogs validate file filters after selection. Save dialogs choose a local path and leave writing to the caller.

[Workspace search](src/search) supports `workspace.findFiles` and activation globs across local roots. Local scans respect directory ignore files and folder-specific exclusions, and skip symlinks leading outside the search base. The newer search APIs retain their Code - OSS proposal requirements. Eligible extensions can stream text matches and context from disk or unsaved buffers, and use registered providers for explicit virtual folder queries.

File and text query globs default to case-sensitive matching. The proposed APIs can opt into `caseInsensitive` for globs separately from text matching. Regular expressions run one line at a time unless the query requests multiline matching or Code - OSS detects a multiline expression such as `alpha\W+beta`.

Local text queries skip disk files above 2 MiB and text above 2,097,152 UTF-16 code units. Queries default to 20,000 matches with limits of 50,000 matches and 16,777,216 preview characters. Regular expressions use JavaScript syntax with a 40 ms per-file timeout and patterns up to 4,096 characters. Global ignore files and ignore files above the search base are unsupported.

The [language adapter](src/language.mjs) routes provider registrations and requests through Code - OSS. Extensions can also invoke `vscode.executeCompletionItemProvider`, `vscode.executeSignatureHelpProvider`, `vscode.executeHoverProvider`, `vscode.executeDefinitionProvider`, `vscode.executeDeclarationProvider`, `vscode.executeTypeDefinitionProvider`, `vscode.executeImplementationProvider`, `vscode.executeReferenceProvider`, `vscode.executeCodeActionProvider`, `vscode.prepareRename` and `vscode.executeDocumentRenameProvider`. Code action queries filter by kind and resolve the requested number of actions. Navigation and rename queries cancel if the model changes. The command registry also exposes supported API aliases, recursive navigation queries and `vscode.resolveNotebookContentProviders`. Extensions with access to the structural diff proposal can query typed changes computed off the main host thread. The diff editor still displays text changes. Navigation opens local files only.

[Rename suggestions](src/rename-suggestions.mjs) use the proposed `languages.registerNewSymbolNamesProvider` API. Extensions declare `newSymbolNamesProvider` in `enabledApiProposals`. Automatic requests require `supportsAutomaticTriggerKind`. Explicit requests query all matching providers using the original prepared range. The picker retains up to 100 unique single-line names (1 KiB each) and marks AI-generated entries. Generation stops after five seconds and keeps completed results. Typing or stopping generation cancels the request. Moving to another editor, changing the source selection or editing the document cancels the rename.

[Workspace saves](src/workspace-save.mjs) support `workspace.save`, `workspace.saveAs` and `workspace.saveAll`. Save As joins the native modal prompt queue, checks model identity and revision after the picker, and waits for notebook serialization or binary provider completion before reporting the selected URI. Cancellation returns `undefined`. `saveAll(true)` also asks for local paths for dirty untitled tabs. A cancelled or failed save returns false and keeps earlier saves.

Text-only workspace edits check every open buffer version and compare staged disk snapshots for closed targets before changing any buffer. The editor opens affected files as dirty tabs and leaves saving to the user. Undo applies per editor. Workspace transactions can include `SnippetTextEdit` and ordinary text edits. Matching placeholders across ranges are linked in the focused local editor, and other tabs receive the rendered text. Existing writable provider tabs can participate. Unavailable provider targets reject the batch.

For local `WorkspaceEdit` operations, the host follows regular files through ordered `createFile`, `renameFile`, `deleteFile` and text edits. It supports initial bytes, overwrite and ignore options. A picker asks before deletion, replacement or edits marked `needsConfirmation`. The workbench rechecks versions and SHA-256 snapshots, keeps dirty tabs on rename, rolls back failed moves when the paths are still available and sends successful file events to extensions. Replaced and deleted files go to the system Trash or Recycle Bin under recovery names. File operations require existing parent directories in the trusted workspace, with each move inside one root. Links, folder operations, provider resources, notebook edits, file operations during save and discarding unsaved edits are unsupported. The limit is 16 MiB per file and 64 MiB per batch.

For [web extensions](https://code.visualstudio.com/api/extension-guides/web-extensions), the loader selects `main` when both entry points are present. Browser-only extensions can use `require('vscode')` in CommonJS bundles or import `vscode` in ES modules. The workbench launches Node with `--experimental-vm-modules` for static and dynamic imports. Local ES modules must use explicit file names. Bare packages still need bundling. File-backed classic and module workers run in Node threads and support local asset fetch, message ports and transferable data. Classic scripts can use `importScripts`. Extension files and worker scripts run in trusted Node VM contexts with the same privileges as other extensions. The VM provides no security isolation. Browser storage, DOM APIs, remote and blob workers, and a separate web host remain unavailable.

Other gaps include remote hosts, additional menu locations and context keys, language service features beyond the table, Windows shell integration and some product icon aliases. A registered extension can still require an unsupported service during activation or later. Check **Output** for errors. Native addons must work with the selected Node runtime and platform.

Explorer and extension file operations dispatch `onWillCreateFiles`, `onWillRenameFiles` and `onWillDeleteFiles` before mutation. Listeners can use `waitUntil` to propose workspace text edits. The workbench checks open versions and closed disk snapshots before committing a reviewed batch. Slow participants time out after five seconds. The review itself has no time limit. Nested file operations in returned edits are unsupported. After an asynchronous move to Trash, stale additional edits are skipped with a warning.

### File icon fonts

The loader looks up localized labels in `package.nls.json`. It reads font sources relative to the theme file and keeps them inside the extension directory. The first font is the default. A definition can set `fontId`, `fontSize`, `fontColor` and a single Unicode character or CSS hexadecimal escape in `fontCharacter`. An `iconPath` takes precedence. The loader limits each font to 4 MiB and each theme to 12 MiB of asset data, counting both compressed and expanded WOFF tables. A local Seti installation can exercise the native picker and pixel checks with `CODE_GPUI_SETI_PROBE=/path/to/theme-seti cargo run --features smoke -- --smoke-test`.

### Hierarchies and editor providers

The host implements `vscode.prepareCallHierarchy`, `vscode.provideIncomingCalls`, `vscode.provideOutgoingCalls`, `vscode.prepareTypeHierarchy`, `vscode.provideSupertypes` and `vscode.provideSubtypes`. The native hierarchy sidebar keeps provider items in the host, supports changing direction and navigating back, and drops stale results when the view closes. Commands also expose folding ranges, inline values and format-on-type edits. GPUI uses folding ranges for the active and visible editors, invalidates stale requests on document changes and reveals folded lines during navigation. The debugger also uses [inline values](#debug-inline-values) to annotate the selected frame. The linked editing command uses matching non-overlapping ranges with identical text.

### Saving text files

A `prepareSave` request carries the path, version, session and reason. Code actions and formatting can edit the file before `onWillSaveTextDocument` listeners run. Each edit needs a native acknowledgement and carries the session. The final `preparedSave` reply must match the current version. Typing, closure or timeout cancels the request. Participant edits are restricted to that document. The native app checks disk contents again before writing.

### Document drops

`languages.registerDocumentDropEditProvider` handles Shift-drops onto local text documents. The provider receives the UTF-16 drop position, a `text/uri-list` and file items. Matching accepts MIME wildcards and `files`. File bytes are read on demand for regular files, with a 16 MiB total limit per drop. The workbench checks the original file identity before and after reading.

The picker honors `yieldTo` and resolves the chosen action before combining inserted text or a snippet with additional workspace edits. Changing selections, switching documents, unregistering the provider or starting a second transfer cancels the old request.

### Paste As

`languages.registerDocumentPasteEditProvider` supports explicit `editor.action.pasteAs` on local text files. The workbench prompts for clipboard access, matches `text/plain` and MIME wildcards, passes UTF-16 selections, honors `yieldTo`, and resolves the chosen edit. Pass `{ "kind": "text.plain" }` or an ordered `preferences` array to target a kind. Extensions calling `editor.action.pasteAsText` also need clipboard consent. An opted-in editor paste uses the Automatic trigger, selects the first ordered edit matching `editor.pasteAs.preferences` and falls back to the first action. Empty results and timeouts use plain text. The host only advertises matching providers for the active document. Opting in also runs `prepareDocumentPaste` for selected text. The latest copy keeps provider items in the host, reuses their original IDs on a matching paste and honors declared MIME types across source and destination languages. A new copy, disabling permission or provider disposal cancels preparation. Explicit Paste As also supports images through `DataTransferItem.asFile()` and copied files through MIME entries and `text/uri-list`. File data is available only during the originating request. Clipboard images have a generated name and no URI. Normal paste and `env.clipboard.readText()` remain text-only.

### Completion queries

Extensions can call `vscode.executeCompletionItemProvider(uri, position, triggerCharacter?, itemResolveCount?)` for a local file. Provider results retain snippet templates, command arguments, insertion and replacement ranges, commit characters and additional edits. The command resolves up to the requested number of items after sorting. A query can load another file into a background tab without dismissing an existing suggestion list. The query itself does not accept a suggestion, edit the document or run the returned commands.

### Signature help

Extensions can register document and range formatters. `editor.action.formatDocument` and `editor.action.formatSelection` apply edits to the current editor. When several providers match, the host checks `editor.defaultFormatter` including language overrides, then offers a single-use choice if needed. The public `vscode.executeFormatDocumentProvider` and `vscode.executeFormatRangeProvider` commands return the provider's proposed edits without applying them or minimizing the replacements.

`languages.registerSignatureHelpProvider` supplies opening and retrigger characters. `editor.action.triggerParameterHints` opens the native hint manually. The bridge preserves a provider’s prior result and selected overload across edits for the next `SignatureHelpContext`. The native view displays up to 32 signatures with up to 48 parameters each. Parameter labels can be strings or UTF-16 offsets. The documentation renderer supports basic Markdown formatting and treats links and images as inert text.

### Snippets

The [snippet loader](src/snippet-files.mjs) reads language-specific files and global `.code-snippets` files on demand. It supports JSON with comments, multiple prefixes, language scopes, and filename or path filters through `include` and `exclude`. Files must be regular files under the extension directory. The loader skips symlinks and caps each file at 2 MiB, with a total of 256 files, 16 MiB of input and 10,000 prefix entries per host session. Reload extensions to pick up file changes.

Use `editor.action.insertSnippet` with no arguments to open the picker. Pass `{ name, langId? }` to use a named snippet or `{ snippet }` to provide the template directly. A pending picker choice is discarded if the active file, version, language or selection no longer matches. Variables include the selection, file and directory names, workspace name and folder, relative file path, current line and word, cursor index and number, date and time, random values and UUIDs. The current word uses the default Code - OSS word pattern. Common language IDs provide comment delimiters for open documents. Clipboard access, custom language comment rules and user-defined snippet files are unavailable.

Variable transforms support regular expression captures, replacement flags, case conversions and conditional formats. For example, `${TM_FILENAME_BASE/(.*)/${1:/pascalcase}/}` converts `user-profile.ts` to `UserProfile`. A malformed transform, timeout or size violation aborts the edit. Each pattern is limited to 1,024 UTF-16 units, with 1 MiB of input, 65,536 matches and 262,144 nonempty output fragments per transform. Rendering a snippet with transforms has a 100 ms budget shared by all cursors.

GPUI tracks linked fields for single-range insertions with up to 512 stops. A choice on the first occurrence opens a local suggestion list. Selecting an option changes all linked occurrences in one undo step and advances to the next field. Choices support 2 to 128 single-line options of up to 1 KiB each and a total of 64 KiB per snippet. Larger or multiline lists use their first value as editable text. Workspace snippet edits can link fields across multiple ranges in a document. Nested placeholders, touching linked selections and multiple simultaneous TextEditor insertions fall back to rendered defaults. An individual template is limited to 1 MiB and its expanded result to 16 MiB.

Numbered placeholder transforms use the current text of each transformed occurrence when **Tab**, **Shift+Tab** or a choice leaves the field. The host runs the same formatters and limits as variable transforms, with a shared 100 ms budget per field exit and 64 KiB of transform metadata per snippet. The native editor checks the session, document version and selections before applying the replacements in one undo step. A timeout or invalid result keeps the typed text and advances without transforming it. **Escape** cancels snippet mode without transforming the current field. To exercise this flow in a disposable project, run `CODE_GPUI_SNIPPET_PLACEHOLDER_PROBE=1 cargo run --features smoke -- --smoke-test` from the project root.

### Concurrent debug sessions

Each launch creates a group containing one session or the selected compound. The workbench reviews configurations, input prompts and debug tasks one at a time. Once approved, adapters can initialize concurrently, including adapters waiting for a subsequent launch. A failed startup rolls back the affected group. Each group releases its own pre-launch watcher after its final member exits. Post-debug tasks still require review and wait for any debug watcher to release the shared task runner.

`workbench.action.debug.start`, `workbench.action.debug.selectandstart` and `debug.startFromConfig` use the launch picker. `workbench.action.debug.selectDebugSession` selects a session or starts another one. `workbench.action.debug.focusProcess` accepts a session ID or an object with an `id`. `workbench.action.debug.continue` and `workbench.action.debug.stop` use the selected session or a call stack context. Ending the selected session returns focus to the most recently focused survivor. Numbered display labels disambiguate duplicate configurations without modifying `DebugSession.name`.

`vscode.debug.startDebugging` preserves `parentSession`. For `lifecycleManagedByParent` children, an explicit stop delegates to the parent, and parent shutdown ends managed descendants. `vscode.debug.stopDebugging(session)` targets that session. Omitting the argument cancels pending launches and stops every group. DAP `startDebugging` requests inherit the parent debugger type and require configuration and task approval. Adapter `runInTerminal` requests remain unsupported.

The Debug Console combines output with session labels while multiple adapters are live. Separate console modes, compact child presentation and per-session toolbar suppression remain unavailable. There is one task runner. A second pre-launch task cannot start while a watcher owns it.

### Debug Console

The console sends `evaluate` with `context: "repl"` and the selected frame ID when available. The same input is available while running. Some adapters only evaluate when paused. History keeps the last 100 unique expressions up to 32 KiB each in memory until the user switches sessions or debugging stops.

An adapter advertising `supportsCompletionsRequest` receives the complete input, one-based line and UTF-16 column and the selected frame ID. The console uses `completionTriggerCharacters` (default `.`), word characters and **Ctrl+Space**. A request accepts up to 8,192 UTF-16 units. The menu shows up to 100 single-line edits including replacement ranges and post-insertion selections. Changes of input, caret, frame, session or capability invalidate suggestions. Adapters supporting `supportsCancelRequest` receive `cancel` for superseded requests.

Extensions can invoke `workbench.debug.action.focusRepl`, `workbench.debug.action.toggleRepl` and `workbench.debug.panel.action.clearReplAction`. **Copy All** is a local workbench action.

### Debug hover

In the selected paused frame’s local file, pointer hovers and `editor.debug.action.showDebugHover` query matching `languages.registerEvaluatableExpressionProvider` contributions. The first valid single-line range in selector order supplies the expression or the source text in that range. With no matching provider, the host looks for a simple identifier. When a provider declines, ordinary hover documentation remains available.

With `supportsEvaluateForHovers`, the adapter receives `evaluate` with `context: "hover"`, the frame ID, source, line and column. Other adapters use an exact match in the first loaded local scope. A hover shows a text preview of up to 4,096 UTF-16 units. New lookups, edits, changes of frame or capability, and resuming cancel pending work. Adapters with `supportsCancelRequest` receive `cancel`.

### Debug inline values

The selected paused frame’s local file displays labels at line ends. With `debug.inlineValues` set to `auto` (the default), matching `languages.registerInlineValuesProvider` extensions receive the document, requested range, frame ID, stopped location and cancellation token. `InlineValueText` supplies literal text. `InlineValueVariableLookup` resolves names in non-expensive scopes, preferring narrower containing scopes. `InlineValueEvaluatableExpression` uses DAP `evaluate` in the selected frame with `context: "watch"`. An omitted name or expression uses the provider’s single-line source range.

With `on`, files without a matching provider get whole-name matching through the stopped line, using the first 100 variables per scope and skipping lines longer than 500 UTF-16 units. This fallback never evaluates source text. `off` hides all debug values independently of `editor.inlayHints.enabled`. The bridge also accepts legacy booleans. Ordinary inlay hint commands and `_executeInlineValueProvider` retain their separate results.

Each request combines up to 1,000 provider items, consults up to 16 scopes and evaluates up to 64 distinct expressions with four concurrent requests. A three-second deadline limits debugger work. Provider changes, settings changes, edits, replacement requests and debug transitions invalidate old results and cancel outstanding work, including DAP requests on adapters with cancellation support.

### Debug threads

Each debug session tracks up to 1,024 threads. The workbench uses DAP `threads`, `thread`, `stopped` and `continued` to keep paused and running threads distinct. Selecting a paused thread requests its stack, restores the selected frame by ID if available and refreshes scopes and watches. Extensions receive `debug.onDidChangeActiveStackItem` for the focused thread and stack frame. Switching threads invalidates outstanding frame and variable requests. Running threads have a pause control. Individual continue and single-thread stepping require `supportsSingleThreadExecutionRequests`.

When the adapter advertises `supportsStepBack`, the commands `workbench.action.debug.stepBack` and `workbench.action.debug.reverseContinue` act on the selected paused thread, including a stop with no frames. Step Back uses the same single-thread policy as forward stepping. Reverse Continue resumes all threads by default. A thread row can request `singleThread: true` independently. The workbench tracks changes in `supportsStepBack` and exposes `stepBackSupported`, `inDebugMode` and `debugState` to keybindings and menus. An adapter supplies its own history.

### Debug frames

Adapters advertising `supportsDelayedStackTraceLoading` receive `stackTrace` requests in pages of 50 frames. **Navigate to Bottom of Call Stack** can request the remaining frames in one batch. Other adapters receive one unpaged request. The client keeps up to 1,000 frames per stack. Keyboard navigation wraps at the ends and skips label and subtle rows. The commands `workbench.action.debug.callStackTop`, `callStackBottom`, `callStackUp` and `callStackDown` all use the same prefix.

`editor.debug.action.runToCursor` uses the active text editor and selected debugger. For an idle workbench, it runs the usual launch picker and task approvals and targets the first session of the chosen group. While paused, it waits for verification before resuming. A temporary breakpoint exists only in that adapter and is removed on stop or failed resume. Changes to persistent breakpoints during the run are preserved. `debug.jumpToCursor` requires `supportsGotoTargetsRequest`, queries `gotoTargets`, and sends the chosen target ID to `goto` for the selected thread. Both actions accept local files and sources owned by the selected debugger.

`workbench.action.debug.restartFrame` uses the focused frame. The native row menu can restart a different frame without selecting it. This requires `supportsRestartFrame` and a regular frame without `canRestart: false`. With `supportsStepInTargetsRequest`, `workbench.action.debug.stepIntoTarget` opens a picker for the focused frame and sends the chosen ID in `stepIn`. The picker closes on frame, thread or session changes, capability loss or resume. Canceling leaves the debugger paused.

### Data breakpoints

Adapters advertising `supportsDataBreakpoints` can return opaque IDs and access types through `dataBreakpointInfo`. The workbench sends the enabled set using `setDataBreakpoints`. Only IDs marked `canPersist` survive the end of the session and restoration is scoped to the debugger type. The bundle applies a checked correction to the pinned Code - OSS debug service for condition ordering and change notifications. The upstream cache remains unchanged. Raw memory ranges are unsupported.

### Document links

Visible local text editors merge automatic links with `languages.registerDocumentLinkProvider` results. The native editor displays up to 5,000 links per document, resolves lazy targets on activation and cancels stale requests after edits. `editor.action.openLink` uses the caret. `vscode.executeLinkProvider` can request resolved results independently of `editor.links`. Local file and HTTPS links also work without an extension host. Registered provider resources can open in native tabs. Command URIs and remote filesystem paths are unsupported.

### Virtual editors

`window.showTextDocument`, `vscode.open` and `vscode.openWith` using `default` open provider resources as native text tabs. The host resolves `TextDocumentContentProvider` and `FileSystemProvider` content up to 16 MiB. Provider change events update the text without reopening a tab. A full URI including query and fragment identifies each document. Selection, range reveal, tab events, group placement, previews and editor menu contexts work with these URIs. Writable filesystem providers support native typing, `TextEditor.edit`, text edits in `workspace.applyEdit` for open provider tabs, `TextDocument.save`, `workspace.save`, Save All and Auto Save. The host checks registration and file permissions and compares the original bytes before calling `writeFile` with creation disabled. This check cannot prevent a concurrent write during the provider’s own write call. UTF-8 and BOM-marked UTF-16 files keep their encoding. Content providers and protected files stay read-only. Dirty provider files block extension restarts. A disconnected host leaves their edits in untitled tabs. Provider saves do not yet run local file formatting or will-save participants.

### Source control change ranges

Extensions opting into the corresponding proposed APIs can use `window.createSourceControlDiffInformation`, `TextEditor.diffInformation`, editor change events and `commands.registerDiffInformationCommand`. Ranges use the Code - OSS line diff algorithm. Registered observers also track hidden open documents. Editor comparisons use the original provider and include unsaved text. Automatic comparisons skip inputs above 2 Mi UTF-16 code units combined or 100,000 lines on either side, and discard results if the 100 ms calculation budget expires. Chat edit overlays are unavailable.

Visible local files in trusted workspaces also share comparisons with the native gutter. `scm.diffDecorations` supports `all`, `gutter`, `overview` and `none`. Minimap-only mode draws no marks. An empty provider diff clears existing marks. A missing original allows a comparison against the Git index.

### Diffs and decorations

`vscode.diff` resolves unsaved buffers, local UTF-8 and BOM-marked UTF-16 files and registered virtual document or filesystem providers into native read-only snapshots. Reopening the same URI pair refreshes its tab. Extensions see `TabInputTextDiff` and can use the modified virtual document as the active editor. Local comparison panes are snapshots without a separate text editor API. The workbench evaluates `editor/title` against the modified URI and passes that URI to the selected command. Review actions and writes belong to the contributing extension.

`TextEditor.setDecorations` supports up to 100,000 ranges per call on each visible local text editor. Native colors, line backgrounds, emphasis, underlining, strikethrough, overview ruler marks and gutter strips follow light and dark themes. Gutter images, hover text, attachments, CSS borders, per-range overrides and decorations on comparison panes are unsupported.

### Extension messages

`window.showInformationMessage`, `showWarningMessage` and `showErrorMessage` with `modal: true` use GPUI window prompts and share a queue with extension file dialogs and clipboard consent. The prompt shows the message, optional `detail` and action labels. The last item marked `isCloseAffordance` handles dismissal. Without one, Cancel or the default OK returns `undefined`. Selecting an action returns the original string or `MessageItem`, including when labels repeat. Nonmodal messages still use notifications or a Quick Pick for choices.

### Menu conditions and shortcuts

The [menu adapter](src/menus.mjs) uses Code - OSS’s `ContextKeyExpr` and `KeybindingParser`. An extension can contribute `commandPalette`, `editor/context`, `editor/title` and `explorer/context` items. Menus pass the clicked resource as a `vscode.Uri`. Disabled commands are omitted from the palette and shown disabled in native menus.

For local text files, provider documents and diffs, the active group shows up to nine `editor/title` actions in the `navigation` group. It uses themed Codicons and local PNG or simple SVG command artwork, including light and dark variants. The toolbar inlines a submenu with one visible command. Actions without a usable icon, other groups and overflow appear in **…**. Title commands receive the active resource URI and `{ groupId }`. Both the native tab and the current menu conditions are checked on activation.

[Extension trees](src/tree-menus.mjs) support `view/title` and `view/item/context`. The host evaluates `view` and `viewItem` using the tree ID and the row’s `TreeItem.contextValue`. Up to three Codicon actions appear in the header (`navigation`) or on a hovered or selected row (`inline`). Remaining actions and submenus are available in the header overflow menu or the row’s context menu. Item commands receive the original provider element, and title commands receive the focused element when one exists. Trees opting into `canSelectMany` support Ctrl-click (⌘-click on macOS) and Shift-click. The host reports selection changes through `TreeView.onDidChangeSelection` and tracks the focused element separately.

When multiple items are selected, the context menu for a selected row shows commands shared by the selection. Its commands, inline commands on selected rows and title commands receive the selected provider elements as a second argument. Actions on unselected rows target only that row. The menu context includes `listSupportsMultiselect`, `listHasSelectionOrFocus`, `listMultiSelection` and `listDoubleSelection`. Dragging a selected row sends the selection at drag start to the provider.

Supported contexts cover platform constants, trusted local folders, file and language information, focus, selection, dirty state, Explorer resource type, `config.*` values and extension-defined keys set with `vscode.commands.executeCommand('setContext', key, value)`. Other keys may be undefined. Shortcuts use logical keys with per-platform overrides and a five-second chord timeout. Physical scan codes, custom keyboard layouts, modifier-only shortcuts, user keybinding files, arbitrary image icons and alternate commands are outside this implementation.

### Color themes

The [theme loader](src/themes.mjs) accepts theme-only packages without a JavaScript entry point. A theme can use `vs`, `vs-dark`, `hc-light` or `hc-black`. Paths, including referenced JSONC and tmTheme files, must resolve inside the extension. An invalid theme is skipped and logged to Output.

The workbench applies `workbench.colorCustomizations` and the comments, strings, numbers, keywords, types, functions and variables groups in `editor.tokenColorCustomizations`. Theme IDs support bracketed lists and leading or trailing wildcards. Each settings change starts with the original contributions.

The [native palette](../src/theme.rs) maps common workbench surfaces and Tree-sitter captures. Complex TextMate selectors, font decorations and per-language token rules are outside this implementation. Light and dark high-contrast themes inherit their corresponding base palette for omitted colors. Webviews receive validated hex colors as `--vscode-*` CSS variables, the theme class and body metadata. Switching themes updates running scripted pages without reloading them.

## GPUI protocol

One UTF-8 JSON object per line. The launcher writes to stdin and reads from stdout. Console logs are forwarded on stderr. Closing stdin starts extension deactivation. Editor coordinates use zero-based lines and UTF-16 characters. Debug messages use one-based DAP lines and columns. Paths are absolute. The numeric `requestId` correlates workbench replies. IDs for commands, panels and status entries are strings.

Placement for `open`, `diff`, `panel` and `reveal` uses optional `column` and `preserveFocus` fields. The first nine groups are numbered 0 through 8. Use −2 to open beside the active group. A document load with `background` set keeps the current tab selected until the extension requests an editor. For text files, `preview` records the explicit preference from `showTextDocument`, `vscode.open` or `vscode.openWith`.

| From GPUI | Fields and behavior |
| --- | --- |
| `document` | `path, text, languageId, version, dirty, active, anchor, activePosition` opens or updates a snapshot |
| `selection` | `path, anchor, activePosition` where both positions contain `line, character` |
| `save`, `close` | `path` identifies the saved or closed document |
| `blur` | No active text editor, except while a contributed view has focus |
| `command` | `id, args, resource?, resourceUri?` activates and executes a command. A path or full resource URI supplies a single URI argument |
| `editorTitleCommand` | `command, groupId, mask, resource?, resourceUri?` runs a visible and enabled editor title command for the active resource. The mask identifies the current focus, selection and dirty state. |
| `explorerMenu` | `id, path, folder, root, languageId?` evaluates conditions against a clicked Explorer item |
| `debug` | `action` is `start` or `selectSession` with an optional active `file`, `focus` with `id`, `stopAll`, `stopGroup`, `stop`, `pause`, `continue`, `next`, `stepIn`, `stepOut`, `stepBack` or `reverseContinue` with `sessionId, threadId, revision`, `thread`, `pauseThread`, `continueThread` or `reverseContinueThread` with `sessionId, id, revision`, `evaluate`, `repl` with `context, expression`, `completions` with `context, id, text, offset` (UTF-16), `cancelCompletions` with `id`, `frame`, `restartFrame` or `variables` with `id, context`, `stepIntoTarget` or `callStackTop/Bottom/Up/Down/More` with `context`, `runToCursor` or `jumpToCursor` with `context, line, column` and `path` or `uri`, `toggle` with `path, line`, `edit` with `path, line, field, value`, or `sync` with `points` |
| `format` | `path, selectionOnly?` requests formatting for the document or primary selection. An empty selection expands to the current line |
| `complete` | `path, session, version, anchor, position` and optional `automatic, triggerCharacter` |
| `workspaceSymbols`, `resolveWorkspaceSymbol`, `dismissWorkspaceSymbols` | Search with `session, query`, resolve an `index` in that session, or cancel the session |
| `documentHighlights`, `dismissDocumentHighlights` | Request `session, path, version, position` for the active file, cancel by session |
| `documentColors`, `dismissDocumentColors` | Query a document with `session, path, version` or cancel by session |
| `semanticTokens`, `dismissSemanticTokens` | Query `session, path, version, start, end` for a saved file or cancel by session |
| `codeLenses`, `dismissCodeLenses`, `runCodeLens` | Query `session, path, version` for each visible editor. Dismiss by session or run the selected `session, index`. |
| `inlineCompletions`, `shownInlineCompletion`, `dismissInlineCompletions`, `acceptInlineCompletion` | Query `session, path, version, position, automatic`. Show or choose by `session, index`, optionally accept `partial` (`word` or `line`), and cancel by `session, rejected`. |
| `inlayHints`, `dismissInlayHints` | Request `session, path, version, start, end, debugContext?` for a visible document, including the current pause context for inline values. Cancel by session |
| `selectionRanges`, `dismissSelectionRanges` | Request `session, path, version, position` at the caret, cancel by session |
| `documentSymbols`, `dismissDocumentSymbols` | Request `session, path, version` for a saved document or cancel by `session` |
| `signature` | `session, path, version, position, automatic, triggerCharacter?, previous?, activeSignature?` requests hints at a UTF-16 position. The previous visible session identifies retriggers |
| `dismissSignature` | `session` cancels the query and releases its cached provider result |
| `acceptCompletion`, `dismissCompletion` | Both take `session`. Acceptance uses the selected zero-based `index`. Pass `alternative: true` to invert `editor.suggest.insertMode` for paired ranges. Escape and superseding requests cancel the provider |
| `renameSuggestions` | `session, revision, value, cancel` requests fresh names or stops generation for an active rename prompt. |
| `language` | `path, version, feature, position, anchor?, id?, debugContext?` requests hover, definition, declaration, typeDefinition, implementation, references, renameSymbol or codeAction. An optional ID correlates mouse and editor previews |
| `cancelLookup` | `id` cancels the matching editor preview |
| `prepareFileOperation` | `session, operation, path, newPath?, folder` collects extension edits for an Explorer operation |
| `fileOperation` | `operation, path, newPath?, folder` reports a successful Explorer or workspace edit create, rename or move to Trash. Code - OSS publishes `workspace.onDidCreateFiles`, `onDidRenameFiles` or `onDidDeleteFiles` separately from raw file watchers |
| `colorTheme` | `id, kind, persist?` updates the Code - OSS color theme and optionally saves the ID in user settings |
| `tabs` | `active, tabs, groups` describes the layout. Each group has a one-based `id`, ordered `indices` into the global tab list, a count of leading `pinned` tabs and a global `active` index. The count determines `Tab.isPinned` for each tab. The optional global `preview` index determines `Tab.isPreview`. Tabs have stable IDs, titles, dirty flags and typed inputs. An active index of -1 means no active tab |
| `cancelProgress` | `id` requests cancellation of a running operation |
| `treeAction` | Row clicks send `action: "open"` or `"toggle"`, tree `id`, `version`, row `handle`, and flags `toggle` and `range`. Menu actions send `action: "menu"`, tree `id`, snapshot `token`, optional row `handle` and `command`. The host rechecks conditions and ignores stale targets. |
| `panelFocus` | `id` is the current panel or null. `editors` lists visible panel IDs by group, `columns` maps panel IDs to zero-based columns, and `sidebar` and `secondary` identify the visible views in each side bar. Send before `blur` or the new active document |
| `webviewMessage`, `dispose` | `id` identifies the panel. Messages include `message` and optional base64 `buffers` |
| `result` | `requestId, ok, value?` replies to an open, edit, save request or picker |

| From the host | Fields and behavior |
| --- | --- |
| `consent` | `requestId, extension, provider, account?, scopes` requests permission to share a session |
| `secret` | `requestId, extension, operation` reads or writes an extension-specific dictionary. Windows encrypts files in the profile’s `secrets` directory for the current Windows user. Never log the payload or result |
| `ready` | `extensions` lists `id, name, version, commands`. Each command has `id, title` |
| `menus` | `path?, palette, editor, title, explorer, bindings` replaces the active document’s command visibility, native menu entries and shortcut rules |
| `explorerMenu` | `id, items` returns the Explorer context menu for that request |
| `themes` | `items, selected?` provides contributed theme IDs, names, source extensions, kinds, colors and token mappings |
| `quickInput` | For `pick` with `options.live`, send the current session and revision with value, active item, selection, button, accept or hide events. Accept keeps the prompt open until the extension hides or disposes it. Theme icon buttons use the native icon theme. File icons use a fallback with a tooltip. |
| `windowState` | Independent `focused` and `active` booleans. Each window tracks keyboard and pointer input, including supported scripted webviews. Two quiet 30-second checks and a 10-second grace period set activity to false. |
| `selectTheme` | Opens the native color theme picker |
| `outputChannel`, `channelAppend` | Register, show, hide, clear, replace and dispose individual channels. Appends include the byte offset in the original stream. The workbench sends `visibleOutput` and `outputLevel` when the active channel or log level changes. |
| `message`, `output` | `text`. Messages include `level` of `info`, `warn` or `error` |
| `diff` | `requestId, original, modified, title, before, after, preserveFocus` opens two snapshots identified by full URIs. Send the tabs update before the reply |
| `decorations` | `update` registers a style, sets versioned document ranges, clears an editor or disposes a style |
| `open`, `saveRequest` | `requestId, path` requests a native open or save |
| `edit` | `requestId, path, version, text, tabstops?, selection?` proposes a full replacement against an exact base version. Range formatting supplies `before` and `after` anchor/caret pairs. Each snippet stop has `{index, start, end, choices?}` with absolute UTF-16 offsets into the LF-normalized result |
| `fileOperationReview`, `fileOperationReady` | Start user review for a `session`, then return versioned `changes` or cancel by omitting them |
| `resourceEdit` | `requestId, snapshots, operations, changes` stages local file and text changes in one ordered request |
| `workspaceEdit` | `requestId, changes` proposes a batch of `path, text` with either an open document `version` or the closed file’s `original` text including its BOM and optional `encoding` for UTF-16 |
| `renameSuggestions` | `session, revision, names` updates the matching rename prompt. Each entry contains `name` and `ai`. |
| `lookup` | `id?, path, version, feature, markdown?, range?, debugContext?, links?` returns hover Markdown or local LSP LocationLinks. Rename and quick fix use picker and edit requests |
| `selection` | `path, anchor, activePosition` requests the native selection |
| `pick` | `requestId, title?, placeholder?, initialValue?, items?, canPickMany?`. Return the selected numeric handle, an array of checked handles for a multi-select picker, or a string when items are absent. Cancel with `ok: false` |
| `tree`, `treeMenus` | Tree snapshots include an array of selected handles in `selection`, a `token` and `actions` tables. Table zero belongs to the header. Each row’s `menu` selects its table. A menu update with the same token preserves the rows. |
| `secondaryViews` | `views` lists available secondary webviews with `viewId, title, extensionId, actions?`. Each action has `id, title` and an optional `icon` containing a single Codicon character |
| `secondaryBar` | `visible?` sets visibility or toggles the secondary side bar when omitted |
| `modalMessage` | `requestId, level, text, detail?, buttons`. Each button has `handle, label, isCloseAffordance`. Return its original handle or `ok: false` for dismissal. |
| `clipboard`, `fileDialog` | `requestId, operation` asks for a clipboard read or write, or a native path selection |
| `progress` | `id, title, message, percent?, cancellable, done` reports the current state of an operation |
| `closeTabs` | `requestId, ids, preserveFocus` requests closure by stable tab ID |
| `revealRange` | `path, start, end, kind` scrolls the active document while retaining its selection |
| `openExternal` | `requestId, url` asks for approval to open an HTTPS link in the system browser |
| `panel` | `id, title, html, enableScripts, roots, viewId?, secondary?` creates or updates a webview |
| `viewMetadata` | `id, title, description, badge` updates a sidebar view without reloading it. `badge` holds `value, tooltip`. A null description or badge clears it |
| `postMessage`, `reveal`, `dispose` | `id` identifies the panel. Messages include `message` and optional base64 `buffers` |
| `languageStatus` | `revision, items` for the current editor from `languages.createLanguageStatusItem`. Match selectors, order by severity, show busy states and Codicons. The workbench can send `languageStatusAction` with `id, revision` to run a current action. Arguments stay in the host. |
| `status` | `id, text, command?, tooltip?` updates an item. Empty text removes it |
| `diagnostics` | `items` replaces the complete list of `path, line, character, endLine, endCharacter, severity, message, source?` entries. The end position is exclusive |
| `debug` | `update.kind` is `sessions` with `selected?, sessions` (IDs, names, status, group and parent relationships), `state` with `name, status, reason?`, `points` with all source breakpoints, `threads` with `session, revision, rows, selected?, singleThread, stepBack`, `stack` with `frames, selected, context, more, reveal`, `frameSupport` with `context, restart, targets, jump`, `variables` with `parent, items`, `console` with `session, context, triggers?`, `consoleItems` with `context, id, items` (UTF-8 byte ranges), or `output` with `text` |
| `showAllSymbols` | Open workspace symbol search |
| `workspaceSymbols`, `workspaceSymbol` | `session, items` returns up to 500 ranked local file results from the first 5,000 candidates per provider. Selection returns `session, item` with a resolved range or null. `vscode.executeWorkspaceSymbolProvider` also returns non-file symbols without these limits |
| `highlightProviders`, `documentHighlights` | Refresh provider availability (`enabled`) and return `session, path, version, position, items` with up to 5,000 occurrences. Native kinds use LSP values 1, 2 and 3. `vscode.executeDocumentHighlights` preserves the original enum values |
| `triggerHighlight`, `navigateHighlight` | Request highlights manually or navigate to the next or previous occurrence using `previous` |
| `refreshDocumentColors`, `documentColors` | `enabled` on provider and settings changes. Returns `session, path, version, items` with up to 10,000 validated RGBA ranges. `vscode.executeDocumentColorProvider` and `vscode.executeColorPresentationProvider` support background queries and presentation edits. |
| `refreshSemanticTokens`, `semanticTokens` | `enabled` changes and `session, path, version, legend, data` with up to 100,000 tokens in UTF-16 delta encoding. Uses full snapshots and falls back to range providers. The four public token and legend commands retain the original types and modifiers. Native colors use common type names and ignore modifier-specific styles. |
| `refreshCodeLenses`, `codeLenses` | `enabled` and `session, path, version, items` with up to 500 resolved actions per document. Commands retain their original arguments in the host. `vscode.executeCodeLensProvider` supports lazy resolution with a count. |
| `refreshInlineCompletions`, `inlineCompletions`, `inlineCompletionEdit`, `inlineAction` | Registration and setting changes, previews, acknowledged edits and `editor.action.inlineSuggest` commands. Up to 20 insertion previews of 8,192 UTF-16 units and 128 lines each. Plain text allows partial acceptance. The acknowledged snapshot advances the session and displays `remaining` at index zero. `dismissInlinePreview` clears a stale remainder. Snippets commit atomically. Commands run on full acceptance. |
| `refreshInlayHints`, `inlayHints` | Registration and refresh events publish `enabled`. Each response contains `session, path, version, items` with up to 2,000 read-only labels of 256 UTF-16 units each. `vscode.executeInlayHintProvider` retains rich label parts, commands, tooltips and edits |
| `smartSelect`, `selectionRanges` | Expand or shrink the primary selection. A `session, path, version, items` response supplies up to 256 nested UTF-16 ranges. `vscode.executeSelectionRangeProvider` returns typed chains for multiple positions |
| `gotoSymbol` | Open the document symbol picker |
| `documentSymbols` | `session, path, version, items` returns up to 2,000 names, kinds, containers and UTF-16 selections. `vscode.executeDocumentSymbolProvider` retains the full tree |
| `signatureTriggers` | `open, retrigger` contain the characters registered by providers |
| `triggerSignature` | Request parameter hints for the focused editor |
| `signatures` | `session, path, version, signatures, activeSignature, activeParameter` updates the current popup. An empty list hides it |
| `triggerSuggest` | Request a suggestion list for the focused text editor |
| `completions` | `session, path, version, items, preferred?` returns `label, detail?, kind?` choices ordered by score and sort text for automatic suggestions. `preferred` is the zero-based preselected index among equally ranked matches. The host retains the provider list to resolve the selected item |
| `acceptSuggestion` | `acceptSelectedSuggestion` and `acceptSelectedSuggestionOnEnter` choose the current item. `acceptAlternativeSelectedSuggestion` inverts the insert mode. |
| `completionEdit` | `requestId, session, path, version, text, position, tabstops?` replaces the buffer in one undo step if the accepted session and selection still match. Publish the new snapshot and caret before returning success so any follow-up command sees the change |

Menu visibility and enablement use 16-bit masks so GPUI can respond to a keypress or selection change without a host round trip. Test bit `4 * focus + 2 * dirty + hasSelection`, where focus values 0 through 3 mean editor, search input, terminal and other respectively. A switch of document or language, or a `setContext` call, recomputes the masks.

GPUI validates proposed edits against the current buffer version. For successful opens, edits and saves, send the matching document or save event before the result. This keeps a command awaiting an edit synchronized with the updated document. Workbench state changes are serialized, while commands and provider calls may wait for replies on the same pipe.

## Custom editors

[Checklist and hex examples](../examples/custom-editors) exercise `contributes.customEditors`, `onCustomEditor`, `vscode.openWith`, the native editor picker and the upstream `ExtHostCustomEditors` service. The webview receives the same script and local-resource restrictions as other panels. A text custom editor keeps the native buffer and undo history. A binary provider owns its bytes and edit callbacks.

The workbench sends `openEditor` with a local path and either `auto` or `pick`. A resolved `panel` includes `custom` with the path, binary flag and activation mode. Binary editors receive `customAction` events for save, Save As, discard, undo and redo. Save As uses `saveCustomDocumentAs` for editable models and copies the original bytes for read-only providers. The native workbench confirms the destination panel is attached before retiring the original. Edits made during the save keep the original tab dirty. The host sends `customState` with the dirty flag and any confirmed close after save. A dirty provider-initiated close requests the native prompt via `closeCustom`.

In a trusted workspace with the session lock, `customRecovery` supplies saved drafts and enables `backupCustomDocument` on editable binary files. The host waits 250 ms after edits. It keeps the previous backup until GPUI has checked the open document and revision and recorded the next ID in `custom-backups.json` in the profile. A restart passes `backupId` to the original provider. The file identity, size and modification time are checked before save. A missing host-assigned file requires native confirmation of the exact stale record before reopening the disk version. Other provider IDs are opaque. Extension-owned backups may contain unencrypted edits.
