# JavaScript and TypeScript

Open a JavaScript or TypeScript file of a trusted folder. The editor starts VS Code's own extension for these languages, with TypeScript 5.9.3 and its server. Nothing is downloaded.

Suggestions, hovers, signatures, definitions, references, renaming, quick fixes, formatting, folding and colors work in `.js`, `.jsx`, `.ts` and `.tsx` files, also with changes that aren't saved. Problems are shown for open files.

Search for `js/ts` in **Settings** to see all settings of the language. A setting for both languages starts with `js/ts.`. The older names with `javascript.` or `typescript.` still work, and they set only one of the two languages. The list shows an old name only where you have set it.

To give one language another value, put the setting into a block for it:

```json
{
  "js/ts.preferences.quoteStyle": "single",
  "[typescript]": { "js/ts.preferences.quoteStyle": "double" }
}
```

## Suggestions

Suggestions include names that the file does not import yet. Accept one to add its import. Type `/**` above a function and accept **/\*\* \*/** to get a comment with all its parameters.

| Setting | What it does |
| --- | --- |
| `js/ts.suggest.completeFunctionCalls` | Insert the whole call, with a field for each parameter |
| `js/ts.suggest.autoImports` | Suggest names that need an import |
| `js/ts.suggest.paths` | Suggest files and folders in an import |
| `js/ts.suggest.jsdoc.enabled` | Suggest a comment for a function |
| `js/ts.suggest.enabled` | Turn all of these off |

## Imports

| Setting | What it does |
| --- | --- |
| `js/ts.preferences.quoteStyle` | Quotes of new imports: `single`, `double`, or those of the file |
| `js/ts.preferences.importModuleSpecifier` | Write the path from the file, from the project, or the shortest of the two |
| `js/ts.preferences.importModuleSpecifierEnding` | Write `index` or `.js` at the end of a path, or leave them out |
| `js/ts.preferences.preferTypeOnlyAutoImports` | Use `import type` where only a type is needed |
| `js/ts.preferences.autoImportFileExcludePatterns` | Files that suggestions never import from |
| `js/ts.preferences.organizeImports` | The order of sorted imports |

**Organize Imports** sorts the imports and removes those that aren't used. To do this on every save, set `"editor.codeActionsOnSave": { "source.organizeImports": "explicit" }`. Use `source.sortImports` or `source.removeUnusedImports` for only one of the two.

Rename or move a file or folder in Explorer while a JavaScript or TypeScript file is open. The editor asks whether to update the imports of the other files. The changes stay unsaved in their tabs, so you can read them first. Choose **Always** or **Never** to stop the question, or set `js/ts.updateImportsOnFileMove.enabled`.

Code that you copy from another file can bring its imports with it. Click the button below the pasted code, or press Ctrl+. (⌘. on macOS), and choose the way with imports. Set `"editor.pasteAs.preferences": ["text.updateImports"]` to do this with every paste.

To see which files import a file, right-click it in Explorer and choose **TypeScript: Find File References**.

Renaming a symbol in an import only changes its name in that file. Set `js/ts.preferences.useAliasesForRenames` to `false` to rename it everywhere.

## Formatting

The settings that start with `js/ts.format.` choose where spaces and braces go. `js/ts.format.semicolons` can add or remove semicolons. Turn the formatter off with `js/ts.format.enabled`, for example to use another one.

## Hints in the code

These are off until you choose them:

| Setting | What it shows |
| --- | --- |
| `js/ts.inlayHints.parameterNames.enabled` | Names of parameters in a call, for `literals` or `all` values |
| `js/ts.inlayHints.variableTypes.enabled` | Types of variables |
| `js/ts.inlayHints.functionLikeReturnTypes.enabled` | What a function returns |
| `js/ts.inlayHints.enumMemberValues.enabled` | Values of an enum |
| `js/ts.referencesCodeLens.enabled` | How often a class, an interface or a method is used, above its name |
| `js/ts.implementationsCodeLens.enabled` | How many implementations an interface has |

## Definitions and tags

**Go to Definition** often leads to a file with types only. **TypeScript: Go to Source Definition** in the editor's menu leads to the code itself. Set `js/ts.preferGoToSourceDefinition` to `true` to always go there.

Type the `>` of a tag in a `.jsx` or `.tsx` file to get its closing tag. Turn this off with `js/ts.autoClosingTags.enabled`. Set `"editor.linkedEditing": true` to change both names of a tag at once.

## Problems

Set `js/ts.validate.enabled` to `false` to see no problems. `js/ts.reportStyleChecksAsWarnings` decides whether unused code and similar findings are warnings or errors.

To see the problems of files that aren't open, [build the project](#build-a-project).

## Projects

A file belongs to the nearest `tsconfig.json` or `jsconfig.json` that includes it. Click `{}` in the status bar to see the project and the version of TypeScript. **Open Config File** opens the project's file.

These commands are in the Command Palette while a JavaScript or TypeScript file is open:

| Command | What it does |
| --- | --- |
| **TypeScript: Go to Project Configuration (tsconfig)** | Open the project's file, or offer to create one |
| **TypeScript: Reload Project** | Read all projects again |
| **TypeScript: Restart TS Server** | Start the server again, for example when its answers are out of date |
| **TypeScript: Open TS Server log** | Open the log of the server. If there is none, the editor offers to turn it on |

The settings that start with `js/ts.implicitProjectConfig.` are for files without a project. For example, `js/ts.implicitProjectConfig.checkJs` also looks for problems in JavaScript files.

## Use another version of TypeScript

The editor uses its own TypeScript. To use the one that is installed in your workspace, choose **Select Version** behind `{}`, or run **TypeScript: Select TypeScript Version...**, and pick **Use Workspace Version**. The editor remembers this for the workspace.

If TypeScript is in another folder, set `js/ts.tsdk.path` to its `lib` folder, such as `tools/node_modules/typescript/lib`. Set `js/ts.tsdk.promptToUseWorkspaceVersion` to `true` to be asked when a workspace has this setting.

A TypeScript in the workspace is code of the workspace. It only runs in a trusted workspace, and only after you chose or allowed it. A path in your own settings that starts at the root of a disk needs no question.

## Settings of the server

| Setting | What it does |
| --- | --- |
| `js/ts.tsserver.maxMemory` | Memory for the server in megabytes. Raise it for a large project |
| `js/ts.tsserver.log` | How much the server writes to its log. It is `off` at first, because a log makes the server slower |
| `js/ts.tsserver.useSyntaxServer` | Whether a second server answers quick questions while a project loads |
| `js/ts.tsserver.watchOptions` | How the server notices changed files. The editor does this for it at first |
| `js/ts.tsserver.automaticTypeAcquisition.enabled` | Download types for packages that have none, with npm. This is off until you turn it on |
| `js/ts.locale` | Language of the messages |

The server starts again when you change one of these.

## Build a project

Choose **Terminal → Run Task…**, then **typescript**. Each `tsconfig.json` has two tasks that you don't need to write: **build** compiles the project once, and **watch** does so after every change. Their problems appear in **Problems**, also for files that aren't open.

The tasks run the `tsc` in `node_modules` of the project, or else the one that is installed for all projects. Set `js/ts.tsc.autoDetect` to `build`, `watch` or `off` to list fewer tasks.

To give a task another name or a shortcut, [write it into `tasks.json`](tasks.md#show-compiler-errors-in-problems).

## Use something else

Set `"codeGPUI.typescript.enabled": false` and reopen the folder to turn the built-in extension off. `--disable-extensions` does that too.
