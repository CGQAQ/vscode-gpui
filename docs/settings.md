# Settings

Press Ctrl+, on Windows and Linux or ⌘, on macOS to open Settings. Choose **User**, **Workspace** or a folder at the top. Each setting shows the value that counts and where it comes from. The settings of a saved workspace are in its `.code-workspace` file, and those of a folder in `.vscode/settings.json`.

Settings opens [above the editors](modal-editor.md). Press Escape to close it, or set `workbench.editor.useModal` to `off` to open it in a tab.

## Find a setting

The categories are to the left of the list. Settings opens with **Commonly Used**. Choose a category to see only its settings. Click the arrow to see the categories inside it. Each extension with settings has its own category under **Extensions**.

A search covers all categories again and counts the matches in each one. Choose a category to see only its matches. In an editor narrower than 700 pixels only the list is shown, with all categories in it.

| Filter | What it finds |
| --- | --- |
| `@modified` | Settings that the selected scope changes |
| `@hasPolicy` | Settings that [your organization manages](policies.md) |
| `@lang:rust` | Settings that Rust can have for itself |
| `@ext:publisher.name` | Settings of one extension |
| `@id:editor.tabSize`, `@id:editor.minimap.*` | One setting, or all that begin like this |
| `@feature:terminal` | Settings of one part of the window |
| `@tag:accessibility` | Settings that matter for [accessibility](accessibility.md) |
| `@tag:advanced` | Settings for experts |
| `@tag:workspaceTrust` | Settings about trust in folders |
| `@tag:requireTrustedWorkspace` | Settings that VS Code ignores in a folder without trust. Here that is true for all settings of the folder |
| `@tag:usesOnlineServices` | Settings that make the window ask a server, or stop it from that |
| `@stable`, `@tag:preview`, `@tag:experimental` | Settings by how finished they are |

Type `@` in the search to choose a filter from a list. After `@lang:` and `@ext:` the list has your languages and extensions. Enter or Tab takes the selected one, and Escape closes the list. Press Ctrl+Space to see all filters. With several filters for extensions, IDs or features, one of them is enough.

Up in the search brings back an earlier one. Down goes to the next one, and from the newest to the list.

## Use the page with the keyboard

| Key | In the list | In the categories |
| --- | --- | --- |
| Up, Down, Home, End | Select a setting. Up from the first one goes to the search | Choose a category |
| Page Up, Page Down | Go five settings up or down | |
| Left | Go to the categories | Close the category, or go to the one around it |
| Right | | Open the category |
| Enter | Edit the setting | Go to the list |
| Delete | Reset the setting after a question | |
| Shift+F9, Shift+F10 | Open the menu of the setting | |
| Escape | Go to the categories | Go to the search |
| Tab | Go to the search | Go to the list |
| Alt+Left, Alt+Right | Change the scope | |
| Alt+M | Show only settings that the scope changes, or all again | The same |
| Alt+L | Show the settings that a language can have for itself, or all again | The same |

In the search, Enter or Down goes to the list. Escape empties the search. Ctrl+F, or ⌘F on macOS, goes back to it from anywhere on the page.

The menu of a setting is also behind its gear and on a right click. It resets the setting, copies its ID, or copies it with its value for `settings.json`. With several [profiles](profiles.md), you can also apply it to all of them there.

Set `workbench.settings.settingsSearchTocBehavior` to `hide` to see only the list while you search. With `filter`, the default, the categories stay.

The keys belong to commands such as `settings.action.focusTOC`, so you can [change them](shortcuts.md). They work in `when` with `inSettingsEditor`, `inSettingsSearch`, `settingRowFocus`, `settingFirstRowFocus` and `settingsTocRowFocus`.

**View: Configure Editors**, **View: Configure Tabs** and **Workspaces: Configure Workspace Trust Settings** open the settings with only those.

Settings for experts are not in the list. Search for `@tag:advanced` or for the whole name of one to see it. Set `workbench.settings.alwaysShowAdvancedSettings` to `true` to see them all the time.

## The words beside a name

| Words | What they say |
| --- | --- |
| **Preview**, **Experimental** | The setting is for something new that can still change |
| **Advanced** | The setting is for experts |
| **Modified in**, **Also modified in** | Another scope or a language has a value, too. Click the link to go there |
| **Modified elsewhere**, **Also modified elsewhere** | There are several such places, or languages with another default. Point at the words for a list of links |
| **Applies to all profiles** | The value stays when you change the [profile](profiles.md) |
| **Requires workspace trust** | The value in the folder doesn't count, because [you don't trust the folder](trust.md). Click the words to change that |
| **Default value changed** | An extension brings another default. Point at the words to see which one |

The menu of the setting has the same links, so you can also go there with the keyboard. A screen reader reads the words after the value of the setting.

## Lists and tables

Settings with several entries, such as `files.associations` or `workbench.editor.customLabels.patterns`, open as a table when you edit them. The arrow keys select an entry. Press A to add one, Enter to change it and Delete to remove it. Ctrl+Enter, or ⌘Enter on macOS, saves the table, and Escape leaves everything as it was. In a list, drag an entry to put it before or after another one.

Settings with a deeper structure can only be changed in the file, and Enter opens it. Examples are `launch`, `editor.codeActionsOnSave`, `workbench.colorCustomizations` and `editor.language.brackets`.

Numbers have a field. The page says so if a number is too small or too large. For some settings, such as `search.maxResults`, an empty field means `null`, which is no limit.

A list replaces the one from another place. A table such as `files.exclude` only saves your own entries and keeps the others. To turn off an entry from another place, set it to `false`. **Reset** takes away the whole setting here, after a question.

The page takes up to 128 entries and 16 KiB for a setting. **Open Settings (JSON)** opens the file for everything else.

## One value for several languages

Search for `@lang:[rust][go] @id:editor.tabSize` to set the tab size of Rust and Go together. Enter shows the value of each language and where it comes from. The file then has a block `"[rust][go]"`. **Language groups** lists the blocks that you have. A block for one language wins over a block for several, also over one in a folder.

## Which files a setting can be in

Some settings are only for you or for your computer, such as the path of a program or a proxy. In the `settings.json` of a folder or in a workspace file they do nothing, so that a folder from somebody else can't change them. Extensions can say this about their settings, too.

| The setting is for | You | The workspace | One folder of several |
| --- | --- | --- | --- |
| the app or the computer | Yes | No | No |
| a window | Yes | Yes | No |
| a file or a language | Yes | Yes | Yes |

Settings only offers the scopes that a setting can have. A window for another computer has one more, for [your settings on that computer](remote.md#settings).

An administrator can [fix some settings for everybody](policies.md). They say **Managed by your organization**, and nobody else can change them.

If an extension declares a setting that VS Code or another extension already has, its declaration does nothing.

## Open settings by command

| Command | What it opens |
| --- | --- |
| Preferences: Open Settings (UI) | The page with all settings |
| Preferences: Open User Settings | Settings for you, in every window |
| Preferences: Open Workspace Settings | Settings for this folder or workspace |
| Preferences: Open Folder Settings | Settings for one folder of a workspace |
| Preferences: Open User Settings (JSON) | `settings.json` of your [profile](profiles.md) |
| Preferences: Open Application Settings (JSON) | `settings.json` of the Default profile, in a window with other settings |
| Preferences: Open Workspace Settings (JSON) | `.vscode/settings.json`, or the workspace file |
| Preferences: Open Folder Settings (JSON) | `.vscode/settings.json` of one folder |
| Preferences: Configure Language Specific Settings... | Settings that one language can have for itself |
| Preferences: Open Accessibility Settings | Settings that matter for accessibility |
| Preferences: Open Default Settings (JSON) | All settings with their texts and defaults |
| Preferences: Open Default Keyboard Shortcuts (JSON) | All default shortcuts, and commands without one |

The two folder commands are for workspaces with several folders and ask for one. You can also right-click a folder of the workspace in Explorer and choose **Open Folder Settings**. In a window with one folder this opens the workspace settings.

**Open Settings (JSON)** on the page opens the file of the selected scope. If you search for just one setting, the cursor goes to it. The menu **File > Preferences > Online Services Settings** shows the settings that make the window ask a server.

## Use JSON files instead of the page

Set `workbench.settings.editor` to `json` to open `settings.json` with Ctrl+, (⌘, on macOS) and with the commands for user, workspace and folder settings. **Configure Language Specific Settings...** then adds a part for the language to the file and puts the cursor into it. A search for settings still opens the page. So does **Preferences: Open Settings (UI)**, or the button **Open Settings (UI)** beside the tabs while you are in the `settings.json` of yourself or of a folder. `keybindings.json` has a button for the page of [shortcuts](shortcuts.md).

| Setting | What it does |
| --- | --- |
| `workbench.settings.editor` | `ui` opens the page, `json` the file |
| `workbench.settings.useSplitJSON` | Shows all default settings beside your own, in the same tab |
| `workbench.settings.openDefaultSettings` | Does the same |
| `workbench.settings.openDefaultKeybindings` | Shows all default shortcuts beside `keybindings.json` |

Your `settings.json`, or that of the workspace, opens on the right and all defaults on the left. Click the defaults and press Ctrl+F, or Cmd+F on macOS, to search them. Shortcuts have a group of their own next to the defaults.

The documents with defaults are read-only. Run the command again to update them after you install an extension.

Names, texts and values appear [while you write](built-in-extensions.md#settings-and-other-configuration-files) in these files.

If a file has a mistake, a message names the file. Everything that can be read around the mistake still applies, and so do the settings of all other files. The settings page and extensions can only write to the file again after you correct it. The same is true for `keybindings.json`.

Settings can also be in groups: `"editor": { "tabSize": 2 }` means `"editor.tabSize": 2`. If a file has both, the later one counts.

## Settings from an earlier version

A `settings.json` that you bring from VS Code can have names and values that VS Code has replaced, such as `"editor.wordWrap": true` or `"editor.renderIndentGuides"`. They count as if they had the new ones, in every file and for each language. If a file has the old and the new name of a setting, the new one counts.

When a window starts, your own `settings.json` also gets the new names and values. Its comments stay. If you have unsaved edits in it, it waits for the next start. Files of workspaces and folders stay as they are, because others may use them with other versions.

## Add a shortcut in JSON

Run **Preferences: Open Keyboard Shortcuts (JSON)** and place the cursor between two rules. Press Ctrl+K Ctrl+K on Windows and Linux or ⌘K ⌘K on macOS, or click **Define Keybinding** in the lower right corner. Press the keys for the shortcut and then Enter. Escape clears the keys, and a second Escape closes the box.

The new rule goes next to the cursor. Type the command, press Tab, and type the condition.

## Conditions for shortcuts

A shortcut with `when` only works while its condition is true:

```json
[
    { "key": "ctrl+alt+7", "command": "editor.action.joinLines", "when": "editorTextFocus && config.editor.wordWrap == 'off'" },
    { "key": "ctrl+s", "command": "-workbench.action.files.save", "when": "resourceFilename =~ /^draft/" }
]
```

| In a condition | What it means |
| --- | --- |
| `editorTextFocus` | The name is true, or not empty |
| `config.editor.wordWrap` | The value of a setting |
| `==`, `!=` | The value is this text, or another one |
| `<`, `<=`, `>`, `>=` | Compares numbers |
| `=~ /^draft/` | The value matches a regular expression |
| `in`, `not in` | The value is in a list or object that an extension sets |
| `!`, `&&`, `\|\|`, `( )` | Not, and, or, groups |

The app knows the names that VS Code has for its views, lists and editors. These are some of them:

| Name | When it is true |
| --- | --- |
| `cursorInIndentation` | Only spaces and tabs are before the cursor |
| `editorHasCompletionItemProvider` | An extension has suggestions for this file. There are such names for other features, too |
| `isTopRightEditorGroup` | The editor is in the upper right corner |
| `searchResultListFocused` | You are in the list of results in Search |
| `openEditorsSelectedFileOrUntitled` | A file is selected in **Open Editors** |
| `outlineFollowsCursor` | **Follow Cursor** is on in **Outline** |

Names that extensions set work, too. To see the names for a place in the window, run [**Developer: Inspect Context Keys**](developer-tools.md). Settings, names of extensions, numbers, `=~` and `in` need the extension host. While it starts, shortcuts with them do nothing.

A minus before the command takes the key away from it. Extensions can do the same with the default shortcuts and with those of other extensions, but not with yours.

## Defaults of extensions

An extension can change the default of a setting, for everything or for some languages. For example, the built-in JSON support shows suggestions while you type in a string. Settings shows the changed default. What you set yourself wins, but a default for a language only gives way to a setting for that language, such as one in a `"[json]"` block.

Extensions can't change the defaults of settings that count for the whole computer or that protect you, such as `http.proxy` and those that start with `security.`.
