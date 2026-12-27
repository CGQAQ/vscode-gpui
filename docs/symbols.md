# Symbols, parameters and names

What this page describes comes from the extension for a language. The editor has such help for [JavaScript and TypeScript](typescript.md), [HTML and CSS](web-languages.md), [JSON](json.md), [Markdown](markdown.md) and [PHP](built-in-extensions.md#php). For others, install an extension.

## See the parameters of a function

Type `(` after the name of a function, or press Ctrl+Shift+Space (⇧⌘Space on macOS). A box shows the parameters, with the current one marked and explained. Up and Down show other forms of the same function. Escape closes the box.

| Setting | What it does |
| --- | --- |
| `editor.parameterHints.enabled` | `false` shows the box only when you ask for it |
| `editor.parameterHints.cycle` | `false` closes it when you go past the last form |

## See where a name is used

Rest the cursor on a name to mark its other places in the file. Places that change the value have another color. F7 and Shift+F7 go to the next and the previous one.

| Setting | What it does |
| --- | --- |
| `editor.occurrencesHighlight` | `multiFile` also marks other files that you see, if the extension knows them. `off` marks nothing |
| `editor.occurrencesHighlightDelay` | How many milliseconds to wait, up to 2,000 |

[Definitions and references](definitions.md) explains how to go to a definition or list all uses.

## Go to a symbol

Press Ctrl+Shift+O (⇧⌘O on macOS) for the symbols of the file and Ctrl+T (⌘T) for those of the workspace. After a space you can type a part of the class or the path. See [Quick Open](quick-open.md#go-to-a-line-character-or-symbol).

## Rename a symbol

Press F2 on a name, type the new one and press Enter. Files that change stay open so that you can look at them, and [one Undo](refactoring.md) takes back all of it.

Some extensions suggest names. Click **Suggest Names** or press Ctrl+Space in the field, and choose with Up, Down and Enter. **Stop** ends the search for names.

## See who calls a function

Choose **Peek → Peek Call Hierarchy** in the menu of a function, or press Shift+Alt+H (⌥⇧H on macOS). **Peek Type Hierarchy** shows the types above and below a type. Choose the direction at the top.

| Key | Action |
| --- | --- |
| Up, Down | Choose a row |
| Right | Look into it |
| Left | Go back |
| Enter | Open its place. The list stays in the Activity Bar |
| Escape | Close the list |

[References and calls](built-in-extensions.md#references-and-calls) keeps such a list in a side bar.

## Commands above a line

Some extensions write actions such as **Run Test** above a function. Click one to run it. Set `editor.codeLens` to `false` to hide them.

## Format a part of a file

**Format Selection**, Ctrl+K Ctrl+F (⌘K ⌘F on macOS), formats the selected text or the current line. **Format Document** does the whole file. With `editor.formatOnType`, the editor formats while you type, if the extension can do that. [Save files](saving.md#choose-a-formatter) tells how to choose between several formatters.

## Colors by meaning

Extensions can color names by what they are, for example a parameter or a constant. Set `editor.semanticHighlighting.enabled` to `false` to have only the colors of the grammar.

Extensions with a TextMate grammar bring colors for more languages, and can add to the languages that the editor has. Themes and `editor.tokenColorCustomizations` can name nested scopes in `textMateRules`:

| Scope | What it colors |
| --- | --- |
| `source.js string.quoted` | Strings anywhere in JavaScript |
| `comment > entity.name.function` | Functions right inside a comment |

An empty `fontStyle` takes away bold and italic from the scope around it.

## Tools of a language

The icon with braces beside the language in the status bar shows how the tools for this file are doing. Problems come first. A row can have an action, for example to build an index again. Click its pin to keep a row in the status bar for all files that it is for.
