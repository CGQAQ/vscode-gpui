# Find and update extensions

Shortcuts are for Windows unless noted. On macOS use **⌘** for **Ctrl**. The [README](../README.md#load-or-install-an-extension) explains how to install an extension and what is checked before it runs.

Press **Ctrl+Shift+X** to open the Extensions view. Text in the search field goes to [Open VSX](https://open-vsx.org/) while you type. Words that start with `@` are filters.

## Filters

Type `@` to see the filters. Keep typing to narrow the list, choose with **↑** and **↓**, and take one with **Enter**, **Tab** or a click. **Escape** closes the list and **Ctrl+Space** opens it again. The filter button next to the search field has the same choices in a menu.

These filters list what is on your computer. They send nothing.

| Filter | Shows |
| --- | --- |
| `@installed` | Packages of this workspace or profile. Words after it also search the descriptions |
| `@enabled` | Extensions that are loaded, including those you opened for this session |
| `@disabled` | Extensions that you disabled, or that need a disabled one |
| `@builtin` | Extensions that are part of the editor |
| `@outdated` | Extensions with a newer version, after a check for updates |
| `@recentlyUpdated` | Packages that replaced another version within the last week |
| `@updates` | The two lists above |
| `@recommended` | [Suggestions of the workspace](../README.md#workspace-recommendations) |
| `@workspaceUnsupported` | Extensions that don't run in Restricted Mode, which are all of them |

These search Open VSX.

| Filter | Shows |
| --- | --- |
| `@popular` | Extensions with the most downloads |
| `@recentlyPublished` | Extensions with the newest versions |
| `@tag:theme` | Extensions that mention a tag. Open VSX has no exact search for tags |
| `@ext:py` | Extensions for a type of file |
| `@id:publisher.name` | One extension. Repeat the filter for more of them |

Two filters work for both. `@category:"programming languages"` shows one category, and `@category:none` lists local extensions without any. Put `-` in front, as in `@installed -category:themes`, to leave a local category out. `@sort:` changes the order:

| Order | Installed extensions | Open VSX |
| --- | --- | --- |
| `@sort:installs`, `@sort:rating`, `@sort:publishedDate` | By name | Highest or newest first |
| `@sort:name` | By name | Not available |
| `@sort:updateDate` | Last installed or updated first | Not available |

Add words to any filter, and combine filters: `@enabled @category:themes`, `@popular rust`. A local filter wins over a search on Open VSX. A filter that isn't complete, such as `@cat`, is never sent.

## Commands

The Command Palette has these under **Extensions**:

- **Show Installed**, **Enabled**, **Disabled**, **Built-in**, **Popular**, **Recently Published** and **Recommended Extensions**, **Show Extension Updates** and **Show Extensions Unsupported By Workspace** fill in the filter.
- **Focus on Extensions View** opens the view with an empty search field. **Clear Extensions Search Results** empties it.
- **Refresh** searches again and reads the workspace suggestions again.

Extensions can run them too. `workbench.extensions.search` takes the text to search for, `workbench.extensions.action.showExtensionsForLanguage` a file type and `workbench.extensions.action.showExtensionsWithIds` a list of IDs.

## Check for updates

**Extensions: Check for Extension Updates** sends the IDs of your installed extensions to Open VSX. It downloads nothing. If there are newer stable versions that fit this editor, the view lists them and its icon shows how many. The result stays until you close the window.

Click **Update** next to an extension to download the new version. You see its details and confirm before it replaces the old one. **Extensions: Update All Extensions** checks and updates all of them in one step.
