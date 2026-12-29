# Display language

Code GPUI is in English. With a language pack, an extension with translations for VS Code, many of its texts appear in another language.

## Change the language

1. Install a language pack. **Configure Display Language** in the Command Palette ends with **Find Language Packs in Extensions…**, which lists what Open VSX has.
2. When the pack is installed, a message offers its language. You can also choose it later with **Configure Display Language**.
3. Confirm the question. The texts change at once in all windows. The extensions of all windows start again, which closes their panels and terminals.

The list marks the language that is in use. **English** needs no pack.

The page of a language pack also has a button for this: **Set Display Language**. While its language is in use, the button is **Clear Display Language**.

**Clear Display Language Preference** forgets your choice. Code GPUI then uses the language of the system if there is a pack for it, and English otherwise. The same happens before you choose a language.

The choice is the value `locale` in the file `argv.json` in the data folder. All windows and profiles share it. To try a language once, start the app with `code-gpui --locale fr`, or set `CODE_GPUI_LOCALE` before. This wins over the choice.

If a pack only has the language and not your country, for example `de` and not `de-AT`, it is used too.

## What changes

A pack knows the texts of VS Code. A text of Code GPUI changes if VS Code has the same words and the pack translates them. Everything else stays in English, so both languages can appear next to each other.

| Part of the window | What can change |
| --- | --- |
| Menus | The menu bar and context menus |
| Command Palette | The names of commands, the hint in the box and the names of groups |
| Source Control | What Git asks and reports, the states of files, the buttons for a commit, and the names of groups |
| Views | Names in the activity bar, headers, tabs of the panel, buttons and their hints, and what a view says when it is empty |
| Editor | The start page, names and buttons of pages such as those of extensions, profiles and comparisons, notes about a file or a line, and the status bar |
| Text fields | What a field says before you type, and what is wrong with a text |
| Questions and messages | Whole sentences, also with names of files in them |
| Lists and boxes | What they ask for, for example when you run a task, choose a debugger or insert a snippet, and messages about them |
| Settings and Keyboard Shortcuts | Categories, descriptions of settings and of their values, names of commands, and buttons |
| Files with settings, tasks, shortcuts, themes and the like | The hints about what you write there |

You can still find commands by their English names.

These texts stay in English:

- Names of settings, as in VS Code
- Descriptions of settings that work differently in Code GPUI
- The dialogs of the system for files, except for their titles. They are in the language of your system.
- Texts that Code GPUI has and VS Code has not
- Texts from the extension host of another computer, when you work [on a remote computer](remote.md)

## Extensions

Extensions get the language in `vscode.env.language` and can bring translations of their own, for the names of their commands and views as well as for their messages. Where a language pack has names for an extension, they count more than those of the extension. The messages of built-in extensions can only come from a pack.
