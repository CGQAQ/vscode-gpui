# Find and update extensions

Shortcuts are for Windows unless noted. On macOS use **⌘** for **Ctrl**. The [README](../README.md#load-or-install-an-extension) explains how to install an extension and what is checked before it runs.

Press **Ctrl+Shift+X** to open the Extensions view. Text in the search field goes to [Open VSX](https://open-vsx.org/) while you type. Words that start with `@` are filters.

## The views

Without a search, the Extensions view has these views, one above the other:

| View | Shows |
| --- | --- |
| **Installed** | Packages of this workspace or of the named profile |
| **Loaded for Session** | Extensions that you loaded from a folder or file until the window closes |
| **Popular** | The most downloaded extensions of Open VSX, while nothing is installed. It is closed at first, and only opening it sends the search |
| **Recommended** | [Suggestions of the workspace](../README.md#workspace-recommendations) |
| **Enabled**, **Disabled** | Extensions that run, and those that you disabled. They are hidden at first |

Click a header to close or open its view. Drag the line above a header to change the heights, and drag a header onto another one to change the order. Right-click a header to hide its view, to show another one, or to move it up or down. The **…** button above the view has the same list under **Views**, and also the actions for all extensions. The hidden views and the order apply to all your windows. The heights, and which views are closed, belong to the folder.

Rest the pointer on an extension to see its version, how long its start took, errors that it didn't catch, a newer version and why it doesn't run. The button with the gear and a right click have its actions.

Drop VSIX files from another program on the view to install them. You review them first.

| Key | What it does |
| --- | --- |
| **↓** or **Ctrl+↓** in the search field | Go to the rows |
| **↑**, **↓**, **Home**, **End**, **Page Up**, **Page Down** | Choose a row |
| **Enter** | Open the page of the extension |
| **Space** | Open the page and stay in the list |
| **Ctrl+↑** | Go back to the search field |
| **←**, **→**, **Enter** on a header | Close or open the view |

## Filters

Type `@` to see the filters. Keep typing to narrow the list, choose with **↑** and **↓**, and take one with **Enter**, **Tab** or a click. **Escape** closes the list and **Ctrl+Space** opens it again. The filter button next to the search field has the same choices in a menu.

These filters list what is on your computer. They send nothing.

| Filter | Shows |
| --- | --- |
| `@installed` | Packages of this workspace or profile. Words after it also search the descriptions |
| `@enabled` | Extensions that are loaded, including those you opened for this session |
| `@disabled` | Extensions that you disabled, or that need a disabled one |
| `@builtin` | Extensions that are [part of the editor](built-in-extensions.md) |
| `@outdated` | Extensions with a newer version, after a check for updates |
| `@recentlyUpdated` | Packages that replaced another version within the last week |
| `@updates` | The two lists above |
| `@deprecated` | Installed extensions that Open VSX calls deprecated, after a check for updates |
| `@recommended` | [Suggestions of the workspace](../README.md#workspace-recommendations) |
| `@workspaceUnsupported` | Extensions that don't run in Restricted Mode, which are all of them |

These search Open VSX.

| Filter | Shows |
| --- | --- |
| `@popular` | Extensions with the most downloads |
| `@recentlyPublished` | Extensions with the newest versions |
| `@recommended:keymaps`, `@recommended:languages` | The most popular extensions with shortcuts of other editors, or for programming languages |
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
- **Focus on Extensions View** opens the view with an empty search field. **Clear Extensions Search Results** empties it. **Install Extensions** opens the view as it is.
- **Focus on Installed View** and the same for **Popular**, **Recommended**, **Enabled** and **Disabled View** show a view and give it the keyboard. The one for **Popular** also sends its search.
- **Refresh** searches again and reads the workspace suggestions again.

**Preferences: Keymaps** and **Preferences: Language Extensions** search Open VSX for such extensions.

Extensions can run these commands too. `workbench.extensions.search` takes the text to search for, `workbench.extensions.action.showExtensionsForLanguage` a file type and `workbench.extensions.action.showExtensionsWithIds` a list of IDs.

## Install, enable and disable

Right-click an extension in the view for its actions: install it, choose another version, enable, disable or uninstall it, or copy its details, its ID or its link on Open VSX.

- **Extensions: Install from VSIX…** takes one or more files. You review them together, and the extension host restarts once. In Explorer, right-click selected VSIX files and choose **Install Extension VSIX**.
- **Extensions: Install Specific Version of Extension…** lists your installed extensions. Choose one, then a version from Open VSX.
- **Extensions: Enable All Extensions** and **Extensions: Disable All Installed Extensions** ask once and then change all packages of this workspace or profile. The commands that end in **for this Workspace** do the same, and are only there while no named profile is active.
- **Developer: Open Extensions Folder** shows where the packages of this workspace or profile are.
- **Developer: Restart Extension Host** starts all extensions again. It closes their panels and terminals.

## Search the page of an extension

Click an extension to read about it. Press **Ctrl+F** on its page to search the text under **Details** or **Changelog**.

The page goes to the first match while you type and marks all others. **Enter** goes to the next one and **Shift+Enter** to the previous one. **Escape** closes the search. Capital letters make no difference.

## Recommend extensions

A folder can recommend extensions in `.vscode/extensions.json`, and a saved workspace in the `extensions` section of its file. [Which files are read](../README.md#workspace-recommendations) is in the README.

When you open a trusted folder and some of its recommended extensions are missing, a question appears in the corner. It sends nothing.

- **Install** first shows the IDs. If you agree, it sends them to Open VSX and downloads the newest stable versions. You then review all packages before they are installed. One installation holds up to 12 packages. Extensions that Open VSX doesn't have are left out, and the review names them.
- **Show Recommendations** lists them in the Extensions view.
- **Don't Show Again for this Repository** turns the question off for this folder or workspace. The close button hides it until you open the folder again.

**Extensions: Install Workspace Recommended Extensions** and the arrow in the header of **Recommended** do the same as **Install**.

To change the lists, right-click an extension in the view:

- **Add to Workspace Recommendations** and **Remove from Workspace Recommendations** edit the file. If there are several folders, choose one or more with **Space**. Comments and the other parts of the file stay as they are. Save the file first if you have it open with changes.
- **Ignore Recommendation** hides one for you in all workspaces, without changing a file. **Undo Ignored Recommendation** brings it back.

The Command Palette can add the extension whose page is open to the recommendations or to the ignored recommendations, which hide it for everyone. **Extensions: Configure Recommended Extensions (Workspace Folder)** opens the file of a folder and creates it if there is none. **(Workspace)** opens the workspace file.

| Setting | What it does |
| --- | --- |
| `extensions.ignoreRecommendations` | Turn on to never see the question |
| `extensions.showRecommendationsOnlyOnDemand` | Turn on to see recommendations only when you search for `@recommended` |

## Check for updates

**Extensions: Check for Extension Updates** sends the IDs of your installed extensions to Open VSX. It downloads nothing. If there are newer stable versions that fit this editor, the view lists them and its icon shows how many. It also marks deprecated extensions, which nobody maintains any more. The result stays until you close the window.

To have this done for you, turn on `extensions.autoCheckUpdates` in your user settings. Code GPUI then sends the IDs when a window opens and every 12 hours. Only the number on the icon and the **Update** buttons tell you about the result. If a check fails, the reason is in Output. The setting is off at first, and a workspace can't turn it on.

Click **Update** next to an extension to download the new version. You see its details and confirm before it replaces the old one. Updates are never installed on their own, because that closes terminals and panels of extensions. **Extensions: Update All Extensions** checks and updates all of them in one step.

## Close pages with the view

Turn on `extensions.closeExtensionDetailsOnViewChange` to close the pages of extensions when you go from the Extensions view to another view in the side bar. Other editors stay open.
