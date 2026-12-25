# Languages

The languages of VS Code are part of the editor. You can edit their files without an extension.

## What each language has

Every language brings its name and its files, and most bring comments and brackets. Commands such as **Toggle Line Comment** and the indentation of new lines follow it. Some also have settings of their own. Go and makefiles use tabs, for example.

Batch, C, C#, C++, CoffeeScript, F#, Groovy, HTML, Java, JavaScript, Markdown, PHP, Swift, TypeScript and Visual Basic have [snippets](snippets.md).

| Group | Languages |
| --- | --- |
| Web | CSS, Handlebars, HTML, JavaScript, JavaScript JSX, Less, PHP, Pug, Razor, SCSS, TypeScript, TypeScript JSX |
| Data and settings | Compose, Dotenv, Ignore, Ini, JSON, JSON Lines, JSON with Comments, Properties, TOML, XML, XSL, YAML |
| Text | BibTeX, LaTeX, Log, Markdown, reStructuredText, TeX |
| Programs | C, C#, C++, Clojure, CoffeeScript, CUDA C++, Dart, F#, Go, Groovy, Java, Julia, Lua, Objective-C, Objective-C++, Perl, Python, R, Raku, Ruby, Rust, Swift, Visual Basic |
| Graphics | HLSL, ShaderLab |
| Tools | Batch, Code Snippets, Diff, Docker, Git Commit Message, Git Rebase Message, Makefile, MS SQL, PowerShell, Search Result, Shell Script |

Haml, Julia Markdown, Kotlin, Sass, Slim and Stylus are in the list too, but have no colors without an extension. Install one for any other language, or to get more than colors.

## Choose a language

The status bar shows the language of the file. Click it, or press **⌘K** then **M** on macOS and **Ctrl+K** then **M** elsewhere, for the list. You can search for a name or for the ending of a file, such as `.hlsl`.

The first rows of the list do more:

| Row | What it does |
| --- | --- |
| **Auto Detect** | Goes back to the language that the file has by itself |
| **Configure File Association for '.xyz'...** | Uses the language you choose next for all files with this ending |
| **Configure '...' language based settings...** | Opens Settings for this language |
| **Search Marketplace Extensions for '.xyz'...** | Looks for extensions for this ending |

## How a file gets its language

1. The language you chose for this editor
2. `files.associations` in your settings
3. The name of the file, then its ending
4. The first line, such as `#!/usr/bin/env python3`

Use `files.associations` for names that the editor doesn't know:

```json
"files.associations": {
  "*.custom": "ruby",
  "**/deploy/*.conf": "ini"
}
```

The words on the right are the ones in parentheses in the list of languages. A change works right away in open editors. You can also edit this list as a table in the settings.

## New files

A file without a name gets [its language from the text](language-detection.md) that you paste or type.

Set `files.defaultLanguage` to start all new files with one language, such as `markdown`. With `${activeEditorLanguage}` they take the language of the editor in front.

## Fold code

Move the mouse beside the lines for arrows that fold a part. Most languages that the window colors itself (see below) fold by their syntax. Those where nothing closes a block, such as Python and YAML, and all others fold by their indentation, and between the markers for regions that many of them have:

```sql
-- #region Tables
CREATE TABLE orders (
  id INT
)
-- #endregion
```

**Fold All Regions** closes these parts. With `"editor.foldingStrategy": "indentation"` every language folds this way.

**Fold Level 1** to **Fold Level 7** fold all parts on one level, except those with a cursor. In `keybindings.json`, `editor.fold` and `editor.unfold` take the number of levels, the direction and the lines, counted from 0. This folds the part at the cursor and the one around it:

```json
{ "key": "ctrl+k f", "command": "editor.fold", "args": { "levels": 2, "direction": "up" } }
```

You can also choose the lines yourself. Select them and press **Ctrl+K Ctrl+,** (macOS: **⌘K ⌘,**), and they fold into the first one. Such a part takes the place of others that it overlaps. It moves along when you change the text, and it is still there when you open the file again. **Ctrl+K Ctrl+.** (macOS: **⌘K ⌘.**) removes the one at the cursor. With a selection it removes all parts in it, and with the cursor outside of them it removes all of the file.

These commands move the cursor. They have no keys until you give them some in Keyboard Shortcuts.

| Command | Where it goes |
| --- | --- |
| **Go to Parent Fold** | To the start of the part, and from there to the part around it |
| **Go to Next Folding Range** | To the next part on the same level |
| **Go to Previous Folding Range** | To the previous part on the same level |

If several extensions tell what can be folded, all of them count. To listen to only one, put its ID into `editor.defaultFoldingRangeProvider`. This can differ for each language.

## Colors

The window colors C, C++, CSS, Go, HTML, JavaScript, JSON, Markdown, Python, Rust, shell scripts, TOML, TypeScript and YAML itself. The grammars of VS Code color the other languages, with the same colors as in VS Code. They work in Restricted Mode, too.

The window tells the parts of a text apart as the grammars of VS Code do, and each part has the color that your theme gives it there. A few parts still differ:

- The tags in a JSDoc comment and the groups in a regular expression look like the rest of the comment or the expression.
- Formulas in Markdown are plain, and so is code in a block whose language the window doesn't color itself.
- In C, C++ and Python, variables have the color for variables. VS Code leaves many of them plain.

An extension that brings a grammar for one of these languages replaces the colors of the window. **Developer: Inspect Editor Tokens and Scopes** shows [why a word has its color](developer-tools.md#find-out-why-text-has-its-color).
