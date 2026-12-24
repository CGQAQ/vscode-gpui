# Settings

Press Ctrl+, on Windows and Linux or ⌘, on macOS to open Settings. The [readme](../README.md#preferences-and-keyboard-shortcuts) explains how to edit values, lists and language groups.

Settings opens [above the editors](modal-editor.md). Press Escape to close it, or set `workbench.editor.useModal` to `off` to open it in a tab.

## Find a setting

The categories are to the left of the list. Settings opens with **Commonly Used**. Choose a category to see only its settings. Click the arrow to see the categories inside it. Each extension with settings has its own category under **Extensions**.

A search covers all categories again and counts the matches in each one. Choose a category to see only its matches. In an editor narrower than 700 pixels only the list is shown, with all categories in it.

| Filter | What it finds |
| --- | --- |
| `@modified` | Settings that the selected scope changes |
| `@lang:rust` | Settings that Rust can have for itself |
| `@ext:publisher.name` | Settings of one extension |
| `@id:editor.tabSize` | One setting |
| `@tag:accessibility` | Settings that matter for [accessibility](accessibility.md) |
| `@tag:advanced` | Settings for experts |
| `@tag:workspaceTrust` | Settings about trust in folders |

| Key | In the list | In the categories |
| --- | --- | --- |
| Up, Down, Home, End | Select a setting | Choose a category |
| Left | Go to the categories | Close the category, or go to the one around it |
| Right | | Open the category |
| Enter | Edit the setting | Go to the list |
| Escape | Go to the categories | Go to the search |
| Alt+Left, Alt+Right | Change the scope | |

Set `workbench.settings.settingsSearchTocBehavior` to `hide` to see only the list while you search. With `filter`, the default, the categories stay.

**View: Configure Editors**, **View: Configure Tabs** and **Workspaces: Configure Workspace Trust Settings** open the settings with only those.

Settings for experts are not in the list. Search for `@tag:advanced` or for the whole name of one to see it. Set `workbench.settings.alwaysShowAdvancedSettings` to `true` to see them all the time.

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

## Use JSON files instead of the page

Set `workbench.settings.editor` to `json` to open `settings.json` with Ctrl+, (⌘, on macOS) and with the commands for user, workspace and folder settings. **Configure Language Specific Settings...** then adds a part for the language to the file and puts the cursor into it. A search for settings still opens the page. So does **Preferences: Open Settings (UI)**.

| Setting | What it does |
| --- | --- |
| `workbench.settings.editor` | `ui` opens the page, `json` the file |
| `workbench.settings.useSplitJSON` | Shows all default settings beside your own, in the same tab |
| `workbench.settings.openDefaultSettings` | Does the same |
| `workbench.settings.openDefaultKeybindings` | Shows all default shortcuts beside `keybindings.json` |

Your `settings.json`, or that of the workspace, opens on the right and all defaults on the left. Click the defaults and press Ctrl+F, or Cmd+F on macOS, to search them. Shortcuts have a group of their own next to the defaults.

The documents with defaults are read-only. Run the command again to update them after you install an extension.

Names, texts and values appear [while you write](built-in-extensions.md#settings-and-other-configuration-files) in these files.

## Add a shortcut in JSON

Run **Preferences: Open Keyboard Shortcuts (JSON)** and place the cursor between two rules. Press Ctrl+K Ctrl+K on Windows and Linux or ⌘K ⌘K on macOS, or click **Define Keybinding** in the lower right corner. Press the keys for the shortcut and then Enter. Escape clears the keys, and a second Escape closes the box.

The new rule goes next to the cursor. Type the command, press Tab, and type the condition.

## Defaults of extensions

An extension can change the default of a setting, for everything or for some languages. For example, the built-in JSON support shows suggestions while you type in a string. Settings shows the changed default. What you set yourself wins, but a default for a language only gives way to a setting for that language, such as one in a `"[json]"` block.

Extensions can't change the defaults of settings that count for the whole computer or that protect you, such as `http.proxy` and those that start with `security.`.
