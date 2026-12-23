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

Code that you copy from another file can bring its imports with it. Set `"editor.pasteAs.preferences": ["text.updateImports"]` to do this with every paste.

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

## Problems

Set `js/ts.validate.enabled` to `false` to see no problems. `js/ts.reportStyleChecksAsWarnings` decides whether unused code and similar findings are warnings or errors.

## Use something else

Set `"codeGPUI.typescript.enabled": false` and reopen the folder to turn the built-in extension off. `--disable-extensions` does that too.
