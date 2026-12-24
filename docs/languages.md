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

The words on the right are the ones in parentheses in the list of languages. A change works right away in open editors.

## New files

A file without a name gets [its language from the text](language-detection.md) that you paste or type.

## Fold code

Move the mouse beside the lines for arrows that fold a part. The languages that the window colors itself (see below) fold by their syntax. The others fold by their indentation, and between the markers for regions that many of them have:

```sql
-- #region Tables
CREATE TABLE orders (
  id INT
)
-- #endregion
```

**Fold All Regions** closes these parts. With `"editor.foldingStrategy": "indentation"` every language folds this way.

## Colors

The window colors C, C++, CSS, Go, HTML, JavaScript, JSON, Markdown, Python, Rust, shell scripts, TOML, TypeScript and YAML itself. The grammars of VS Code color the other languages, with the same colors as in VS Code. They need the extension host, so files stay plain in Restricted Mode.
