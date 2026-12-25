# Languages from the text

A new file has no name that tells its language. Paste or type some code, and the editor sets the language about half a second after you stop. It goes on doing so while you write, until you choose a language yourself or an extension does.

A file without an ending, such as `deploy`, gets its language in the same way if neither its name nor anything else tells it. A file with an ending never changes by itself.

## When you chose another language

If the text of a new file looks like another language than the one you chose, a light bulb appears next to the language in the status bar. Click it to accept that language.

**Detect Language from Content** does the same for any text that has the cursor. Press **⇧⌥D** on macOS or **Shift+Alt+D** elsewhere. It says so if it can't tell the language.

## In notebooks

A light bulb also appears beside the language of a cell once you have changed its text or its language and the text looks like another one. Click it to accept that language. It only offers Markdown and languages that the kernel can run, so there is none before a notebook has a kernel.

**Notebook: Accept Detected Language for Cell** does the same for the selected cell, with the same shortcut.

## How it works

The editor looks at the first 10,000 characters. It counts words and signs that are frequent in one language and rare in others, and it reads marks at the start, such as `#!/bin/sh`, `<?php` or `diff --git`. Everything happens on your computer.

This is a small table, not the trained model that VS Code has. It is made for texts of ten lines and more, and it is wrong now and then, mostly with shorter ones. Languages that look alike need more, such as C and C++, or JavaScript and TypeScript. If two languages are too close, the file stays as it is.

Languages of files that you use here count more: the ones you had open in this window, the ones in view in the Explorer, and the ones of recent files.

## Settings

| Setting | Default | What it does |
| --- | --- | --- |
| `workbench.editor.languageDetection` | `true` | Sets the language of new files and of files without an ending |
| `workbench.editor.languageDetectionHints` | `{"untitledEditors": true, "notebookEditors": true}` | Shows the light bulb for new files and for cells of notebooks |
| `workbench.editor.historyBasedLanguageDetection` | `true` | Prefers languages of files that you use here |
| `workbench.editor.preferHistoryBasedLanguageDetection` | `false` | Lets these languages decide first |

To keep a language once a new file has it, turn detection off for that language:

```json
"[markdown]": { "workbench.editor.languageDetection": false }
```
