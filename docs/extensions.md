# Find and update extensions

Shortcuts are for Windows unless noted. On macOS use **⌘** for **Ctrl**. [Install extensions](install-extensions.md) explains how to install one and what is checked before it runs.

Press **Ctrl+Shift+X** to open the Extensions view. Text in the search field goes to [Open VSX](https://open-vsx.org/) while you type. Words that start with `@` are filters.

## The views

Without a search, the Extensions view has these views, one above the other:

| View | Shows |
| --- | --- |
| **Installed** | Packages of this workspace or of the named profile. Deprecated ones come first, then those with an update, those that wait for a restart, those that run, and those that are off |
| **Loaded for Session** | Extensions that you loaded from a folder or file until the window closes |
| **Popular** | The most downloaded extensions of Open VSX, while nothing is installed. It is closed at first, and only opening it sends the search |
| **Recommended** | [Suggestions of the workspace](install-extensions.md#recommended-extensions) |
| **Enabled**, **Disabled** | Extensions that run, and those that you disabled. They are hidden at first |

Click a header to close or open its view. Drag the line above a header to change the heights, and drag a header onto another one to change the order. Right-click a header to hide its view, to show another one, or to move it up or down. The **…** button above the view has the same list under **Views**, and also the actions for all extensions. Right-click the button beside it to hide it. It is in the menu then. The hidden views and the order apply to all your windows. The heights, and which views are closed, belong to the folder.

Rest the pointer on an extension to see its version, how long its start took, errors that it didn't catch, a newer version and why it doesn't run. A right click has its actions, and so has the button with the gear of an installed extension.

The number at the icon of the view counts extensions with an update and those that wait for a restart. Rest the pointer on the icon to see how many of each. Extensions that are off do not count.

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
| `@disabled` | Extensions that you disabled, that need a disabled one, or that are off in Restricted Mode |
| `@builtin` | Extensions that are [part of the editor](built-in-extensions.md) |
| `@contribute:themes` | Extensions that add themes, also those of the editor. Instead of `themes` you can use `commands`, `configuration` (settings), `languages`, `views` and more; the list of filters has them all |
| `@outdated` | Extensions with a newer version, after a check for updates |
| `@recentlyUpdated` | Packages that replaced another version within the last week |
| `@updates` | The two lists above |
| `@deprecated` | Installed extensions that Open VSX calls deprecated, after a check for updates |
| `@restartRequired` | Extensions with an update that starts with the next restart |
| `@recommended` | [Suggestions of the workspace](install-extensions.md#recommended-extensions), and extensions that suit your files. `@recommended:workspace` shows only the first |
| `@workspaceUnsupported` | Extensions that [need a trusted workspace](#extensions-that-need-more-than-any-folder), or can do less without |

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
- **Focus on Installed View** and the same for **Popular**, **Recommended**, **Enabled** and **Disabled View** show a view and give it the keyboard. The one for **Popular** also sends its search. Views that only a search shows have such a command while they are there, for example **Focus on Available Updates View** after a search for `@outdated`.
- **Refresh** searches again and reads the workspace suggestions again.

**Preferences: Keymaps** and **Preferences: Language Extensions** search Open VSX for such extensions.

Extensions can run these commands too. `workbench.extensions.search` takes the text to search for, `workbench.extensions.action.showExtensionsForLanguage` a file type and `workbench.extensions.action.showExtensionsWithIds` a list of IDs.

## Install, enable and disable

Right-click an extension in the view for its actions, or press **Shift+F10**: enable, disable or uninstall it, choose another version, or copy its details, its ID or its link on Open VSX. Extensions can add entries of their own. **Install** is a button in the row of an extension that you don't have.

Packages belong to the folder or workspace that is open. A [profile](profiles.md#extensions-of-a-profile) can have extensions of its own instead, for all folders that use it.

- **Extensions: Install from VSIX…** takes one or more files. You review them together, and they start together. In Explorer, right-click selected VSIX files and choose **Install Extension VSIX**.
- **Extensions: Install Specific Version of Extension…** lists your installed extensions. Choose one, then a version from Open VSX.
- **Extensions: Enable All Extensions** and **Extensions: Disable All Installed Extensions** ask once and then change all packages of this workspace or profile. The commands that end in **for this Workspace** do the same, and are only there while no named profile is active.
- **Developer: Open Extensions Folder** shows where the packages of this workspace or profile are.
- **Developer: Restart Extension Host** starts all extensions again. It closes their panels and terminals.

## The page of an extension

Click an extension to open its page. It has these tabs:

| Tab | Shows |
| --- | --- |
| **Details** | The README |
| **Extension Info** | ID, version, license, categories and more |
| **Features** | What it adds, one kind at a time: commands with their shortcuts and menus, settings with their defaults, languages, themes, colors, views and more. **Runtime Status** says if it runs, what started it, how long that took and how many errors it didn't catch |
| **Changelog** | What changed in its versions |
| **Dependencies**, **Extension Pack** | The extensions that it needs, or that come with it. Below an installed one is what that one needs. The tabs are only there if the extension names any |

**Features** of an extension that isn't installed come from Open VSX when you open the tab. Some texts may only show their names there, such as `%command.title%`.

If the extension runs and has themes, the page has buttons for them: **Set Color Theme**, **Set File Icon Theme** and **Set Product Icon Theme**. Each opens a list with the themes of this extension only. Move through the list to see them, press **Enter** to keep one or **Escape** to go back. The page of a language pack has **Set Display Language**, or **Clear Display Language** while [its language is in use](display-language.md). Tick **Auto Update** to let the extension [update itself](#extensions-that-update-themselves).

The button with the gear has the menu of a right click in the view, without what the page has buttons for. **Settings** and **Keyboard Shortcuts** are there if the extension has some. They open those lists with a filter such as `@ext:publisher.name`, which you can also type yourself. **Show Pre-Release Version** and **Show Release Version** open the page of the other kind of version. They install nothing. The Command Palette has the same commands for the extension whose page is open.

## Search the page of an extension

Press **Ctrl+F** on the page to search the text under **Details** or **Changelog**.

The page goes to the first match while you type and marks all others. **Enter** goes to the next one and **Shift+Enter** to the previous one. **Escape** closes the search. Capital letters make no difference.

## Recommend extensions

A folder can recommend extensions in `.vscode/extensions.json`, and a saved workspace in the `extensions` section of its file. There are [limits](install-extensions.md#recommended-extensions) for these files.

When you open a trusted folder and some of its recommended extensions are missing, a question appears in the corner. It sends nothing.

- **Install** first shows the IDs. If you agree, it sends them to Open VSX and downloads the newest stable versions. You then review all packages before they are installed. One installation holds up to 12 packages. Extensions that Open VSX doesn't have are left out, and the review names them.
- **Show Recommendations** lists them in the Extensions view.
- **Don't Show Again for this Repository** turns the question off for this folder or workspace. The close button hides it until you open the folder again.

**Extensions: Install Workspace Recommended Extensions** and the arrow in the header of **Recommended** do the same as **Install**.

To change the lists, right-click an extension in the view:

- **Add to Workspace Recommendations** and **Remove from Workspace Recommendations** edit the file. If there are several folders, choose one or more with **Space**. Comments and the other parts of the file stay as they are. Save the file first if you have it open with changes.
- **Ignore Recommendation** hides one for you in all workspaces, without changing a file. **Undo Ignored Recommendation** brings it back.

**Recommended** also has extensions that suit your files, for example one for Rust if there is a `Cargo.toml` in the folder or if you open a file that ends with `.rs`. A search for `@recommended` shows them as **Other Recommendations**. Rest the pointer on one to see which file it is for. The list is a part of Code GPUI, so nobody hears about your files. Recommendations that you or the workspace ignore aren't there.

The Command Palette can add the extension whose page is open to the recommendations or to the ignored recommendations, which hide it for everyone. **Extensions: Configure Recommended Extensions (Workspace Folder)** opens the file of a folder and creates it if there is none. **(Workspace)** opens the workspace file.

| Setting | What it does |
| --- | --- |
| `extensions.ignoreRecommendations` | Turn on to never see the question |
| `extensions.showRecommendationsOnlyOnDemand` | Turn on to see recommendations only when you search for `@recommended` |

## Check for updates

**Extensions: Check for Extension Updates** sends the IDs of your installed extensions to Open VSX. It downloads nothing. If there are newer versions that fit this editor, the view lists them and its icon shows how many. It also marks deprecated extensions, which nobody maintains any more. The result stays until you close the window.

To have this done for you, turn on `extensions.autoCheckUpdates` in your user settings. Code GPUI then sends the IDs when a window opens and every 12 hours. Only the number on the icon and the **Update** buttons tell you about the result. If a check fails, the reason is in Output. The setting is off at first, and a workspace can't turn it on.

Click **Update** next to an extension to download the new version. You see its details and confirm before it replaces the old one. **Extensions: Update All Extensions** checks and updates all of them in one step.

### Save data on a metered connection

If your connection costs by volume, run **Configure Metered Connection** and choose **On**. Code GPUI then doesn't look for new versions of itself or of extensions, no extension updates itself, and Git doesn't fetch by itself. What you start yourself still works. Extensions can ask about this too, and then save data in their own way.

A small tower in the status bar shows that this is on. Click it to change it.

With **Auto**, the usual choice, Windows decides: turn on **Metered connection** for your network in its settings. Code GPUI can't ask macOS and Linux, so **Auto** means off there. The setting is `network.meteredConnection` in your user settings.

### Extensions that update themselves

No extension updates itself until you say so. Right-click an installed extension, or use the gear in its row, and choose **Auto Update**. Its page has a box for that. **Auto Update All (From Publisher)** does the same for all extensions of a publisher, also for those that you install later. To have it for all enabled extensions, run **Extensions: Enable Auto Update for Extensions**. You can then turn it off for single ones.

These updates follow a check: the one you start, or the one of `extensions.autoCheckUpdates`. Code GPUI downloads them, and a message tells you when they are ready. Nothing changes until you click **Restart Extensions**, because that closes terminals and panels of extensions. If you don't, the packages are deleted when you quit. Search for `@restartRequired` to see what waits.

Some updates still need your click on **Update**, and Output says why:

- The new version has code and the installed one has none.
- It needs another extension that isn't installed.
- Open VSX has no signature for it.
- It is a deprecated extension.
- Your list of [allowed extensions](#allow-only-some-extensions) doesn't have the new version, or `extensions.verifySignature` is off.

A new version has to be on Open VSX for 12 hours first. The card under the pointer says how long it still takes.

| Setting | What it does |
| --- | --- |
| `extensions.autoUpdate` | `on` lets all enabled extensions update themselves. It is `off` at first |
| `extensions.autoUpdateDelay` | How many hours a version has to be on Open VSX. The default is 12 |
| `extensions.autoRestart` | Turn on to restart the extensions for updates that are ready, a second after you go to another window |

Only your user settings count for the first two.

With `extensions.autoRestart`, no message asks you to restart. The restart waits for another time while a notebook or an unsaved custom editor is open, while an extension has a terminal, and while a task, a test or the debugger runs. Panels of extensions close without a question, so leave it off if you work with those.

## Choose a version

- **Switch to Pre-Release Version** in the menu of an extension and on its page installs the newest pre-release, and later updates include them. The entry is there when a check has found a pre-release. **Switch to Release Version** goes back to the newest release, even if it is older.
- **Install Specific Version…** lists the versions that fit this editor. An extension stays on the version that you chose here, on a restored one or on a VSIX file: it doesn't update itself until you update it or turn on **Auto Update** again.
- **Download VSIX**, **Download Pre-Release VSIX** and **Download Specific Version VSIX…** save the package into a folder that you choose. It is checked like an installation, and an existing file stays as it is. You get the package for your platform.

The Command Palette has the same commands for the extension whose page is open.

## Trust in publishers

The question before an installation starts with **Trust and install** if you install something of a publisher for the first time, and it names the publisher. Once you agree, the next extension of the same publisher only asks **Install**. It still names every package and installs nothing before you answer.

This only works for packages that Open VSX signed. For others, and for VSIX files, nothing confirms who made them, so the question always says so. If Open VSX says that an extension has no signature, **Install** in its menu asks **Are you sure you want to install?** before the download. A package with a wrong signature is not installed.

Run **Extensions: Manage Trusted Extension Publishers** to stop trusting one. Its installed extensions stay.

With `"extensions.verifySignature": false` in your user settings, nobody looks at signatures. The checksum of a download still has to be right, and it comes from Open VSX like the package itself. The question before each installation then treats every package as one without a signature. Leave this on unless a signature keeps you from a package that you trust.

## Allow only some extensions

`extensions.allowed` in your user settings says which extensions can be installed and run. Without it you can install all of them. As soon as there is a list, everything that isn't in it is off.

```json
"extensions.allowed": {
  "publisher": true,
  "publisher.other": false,
  "another": "stable",
  "third.tool": ["1.2.3", "2.0.0@win32-x64"]
}
```

| Entry | Allows |
| --- | --- |
| `"publisher": true` | All extensions of this publisher |
| `"publisher.name": true` or `false` | This extension, or not. It counts more than its publisher |
| `"stable"` | All versions except pre-releases, of an extension or a publisher |
| A list of versions | Only these versions of one extension. With `@win32-x64` or another platform, a package that is only for other platforms doesn't count |
| `"*": true` | Everything that has no entry of its own |

Capital letters make no difference. An entry that Code GPUI can't read allows nothing.

- An extension that you have and that isn't allowed stops, and the Extensions view calls it **Not Allowed**. Its page says why. It stays on your computer, so it runs again once the list allows it.
- When you install or update an extension, you get the newest version that is allowed. Members of a pack that aren't allowed are left out. If an extension needs one that isn't allowed, it can't be installed.
- The list also counts for VSIX files, for extensions that others ask for and for [the command line](command-line.md#extensions).
- It doesn't count for the extensions of Code GPUI itself, nor for those that you load from a folder for this session or with `--extension`.

A folder can't change the list, and neither can a profile: only the user settings of the default profile count. If that file has a mistake, the list from before the mistake stays. The list helps you to keep order. It doesn't stop an extension that runs already from changing your settings.

An administrator can [fix the list for everybody](policies.md) on a computer. Your own list then does nothing.

VS Code also knows names of publishers that stand for several, such as `microsoft`. Here each entry means exactly the publisher or the ID that it names.

## When Open VSX is slow

`extensions.requestTimeout` in your user settings says how many milliseconds Open VSX may take to answer. The default is 60000, one minute, and `0` waits for as long as it takes. For large downloads the time counts from one part to the next. The whole download has three minutes, or three times this setting if that is more.

## Extensions that need each other

- If an extension can't start because it needs one that isn't installed, a message names both. **Install and Reload** looks that one up on Open VSX and asks before it installs anything. Then the window loads again.
- **Extensions: Install Missing Dependencies** finds what your installed extensions need and don't have. You confirm before their IDs go to Open VSX, and again before anything is installed.
- If you uninstall an extension that others need, the question names all of them. **Uninstall All** removes them together.
- If you uninstall a pack, choose **Uninstall All** to remove its extensions too, or **Uninstall Only the Pack** to keep them.

## Extensions that ask for others

An extension can ask to install, enable or uninstall another one. Code GPUI always shows you a question, with the reason that the extension gives. If you agree to look for it, its ID goes to Open VSX. You then confirm once more before anything is installed. An extension can also open the page of another one.

For authors: `workbench.extensions.installExtension` takes an ID, an ID with a version such as `publisher.name@1.2.3`, or the URI of a VSIX file, and the options of VS Code. `workbench.extensions.uninstallExtension` and `extension.open` take an ID. All extensions restart after an installation or removal, so the call that asked for it never returns. It fails with "Canceled" if the user says no.

These commands also take an ID. They return before the user has answered:

| Command | What it does |
| --- | --- |
| `workbench.extensions.action.showRecommendedExtension` | Searches for the extension and opens its page |
| `workbench.extensions.action.installRecommendedExtension` | The same, and asks whether to install it |
| `workbench.extensions.action.installUnsigned` | Asks whether to look for the extension and install it, also if it has no signature |
| `workbench.extensions.action.toggleIgnoreExtension` | Adds an installed extension to `settingsSync.ignoredExtensions` or removes it. Only VS Code uses this setting |
| `workbench.extensions.action.toggleApplyToAllProfiles` | Asks whether to give an installed extension to [all profiles](profiles.md#one-extension-for-all-profiles), or ends that |

| Setting | What it does |
| --- | --- |
| `extensions.supportNodeGlobalNavigator` | Turn on if an extension needs the global `navigator` of Node.js. It is hidden at first, as in VS Code. Restart the extensions afterwards |
| `extensions.experimental.deferredStartupFinishedActivation` | Turn on to start extensions that wait for the end of the startup in small groups |

## Extensions that run apart from the others

Most extensions share one process, the extension host. Extensions that are made for browsers only have another one. If one of them is busy or crashes, the others go on.

You can move an extension out too, for example one that slows down the others. Give it a number in `extensions.experimental.affinity`. Extensions with the same number share a process, and extensions that need each other always stay together:

```json
"extensions.experimental.affinity": { "publisher.name": 1 }
```

**Developer: Show Running Extensions** names the host beside each extension that runs apart. If such a host ends by itself, a message says so and lists its extensions. **Restart Extension Host** in it starts all extensions again.

| Setting | What it does |
| --- | --- |
| `extensions.webWorker` | `auto` starts the process for browser extensions when you have one, `true` starts it always. With `false` these extensions don't run |
| `extensions.experimental.affinity` | Which extensions get another process, by number. There can be up to 16 |
| `remote.extensionKind` | Whether an extension runs on your computer (`ui`) or where the folder is (`workspace`), for [folders of other computers](remote.md#extensions-on-the-other-computer) |

Restart the extensions after a change. **Start Profile** and **Debug Extension Host** only see the usual process. Extensions that connect to other computers always stay there.

## Extensions that need more than any folder

### Extensions in Restricted Mode

In Restricted Mode you look at files that you don't trust. An extension says in its manifest whether it can work there. Only those that say so run, with all of their work or with a part. The others stay off until you trust the folder. So do extensions that need one of those, and extensions that come with the folder itself.

The Extensions view shows how many are off. Point at an extension or open its page to see why it is off, or what it can't do. **Extensions: Show Extensions Unsupported By Workspace** lists your extensions in these views:

- **Workspace Unsupported** has all that do less in this window. You see it in Restricted Mode and in virtual folders.
- **Disabled in Restricted Mode** has those that need a trusted workspace, and those that need such an extension.
- **Limited in Restricted Mode** has those that can do a part of their work without.

Add `:untrusted` or `:untrustedPartial` to `@workspaceUnsupported` to see only one of them.

Extensions that run in Restricted Mode can show views and pages, help with languages and change files. The settings and snippets of the folder don't count for them. They can't run tasks or tests, start debugging, open terminals, notebooks or browser tabs, or forward ports. Installing and updating extensions waits for trust, too. You can still turn one off or uninstall it.

When you trust the folder, the extensions start again and all of them run. If something keeps them from it, such as an unsaved custom editor, a message says so. Then run **Restart Extension Host** afterwards.

Do you know better than the manifest? Say so in your user settings. `supported` can be `true`, `false` or `"limited"`. With a `version` it only counts for that one. The settings of a folder can't change this.

```json
"extensions.supportUntrustedWorkspaces": {
  "publisher.name": { "supported": true, "version": "1.2.3" }
}
```

Restart the extensions after a change. Extensions are programs with the rights of your account, so Restricted Mode doesn't lock them in. It relies on what they say about themselves.

### Extensions that need files on a disk

Some extensions also need files on a disk. They are off in a window that has only [virtual folders](virtual-folders.md), whose files are somewhere else. `@workspaceUnsupported:virtual` lists them, and `:virtualPartial` the ones that can do a part there. If you know better than the manifest, say so in `extensions.supportVirtualWorkspaces`, for example `{ "publisher.name": true }`, and restart the extensions.

## The number of your installation

Some extensions tell installations apart, for example to count them or to test something with a part of their users. In VS Code they get a number that belongs to the computer. Code GPUI makes up a random one that says nothing about your computer or about you, and only when an extension asks for it (`env.machineId`). It sends the number nowhere, but the extension can.

The number is in the file `machine-id` in the data folder, so all windows and profiles have the same one. To get a new number, delete the file and restart Code GPUI.

Extensions also hear that telemetry is off (`env.isTelemetryEnabled`), a number for each window that changes every time (`env.sessionId`), and whether the data folder is less than a day old (`env.isNewAppInstall`).

## Links that extensions open

A link such as `code-gpui://publisher.name/path` goes to the extension that it names, for example at the end of a sign-in. Code GPUI shows the link and asks first. The extension does not start or see the link before you choose **Open**. With **Open and Don't Ask Again**, it opens all later links to it. **Extensions: Manage Authorized Extension URIs…** takes that back.

This works for links in files, in pages and empty views of extensions, and for links that extensions open. Links in hovers only lead to websites, files and commands, as in VS Code.

An extension gets its own links with `env.asExternalUri`. They carry the number of the window, so the answer of a web page comes back to the window that asked. If the extension of a link is not installed, a message offers to show it.

## Links to files

`code-gpui://file/C:/work/app.js:12:5` opens a file on a line, and `code-gpui://file/home/me/work` opens a folder. Percent signs stand for special characters, such as `%20` for a space. Add `?windowId=_blank` for a window of its own.

`code-gpui://vscode-remote/ssh-remote+box/home/me/work` opens a [folder of another computer](remote.md). The first part is how its extension calls the computer. A line at the end makes it a link to a file, such as `/home/me/app.js:12`.

Extensions make links to files with `env.asExternalUri`. These look like `code-gpui:workspace?file:///C:/work/app.js` and do the same.

Any web page can have such a link, so Code GPUI shows the path and asks before it looks at the file. The link goes to the window that has the folder of the file, or to the one that you used last.

`code-gpui://settings/editor.fontSize` shows a setting, and `code-gpui:extension/publisher.name` the page of an extension. They change nothing, so there is no question.

The setup program for Windows and the app for macOS tell the system about these links, so that a browser can open them. On Linux, [a script](../scripts/README.md#linux) does. Other programs hand over a link with `code-gpui --open-url -- LINK`.

Extensions can also open links of other programs, such as one that joins a meeting, a file, or a page of the system settings. Links to web pages ask you first, unless you trust the site.

| Setting | What it does |
| --- | --- |
| `extensions.confirmedUriHandlerExtensionIds` | IDs of extensions that open their links without a question. Only your user settings count |
| `security.promptForLocalFileProtocolHandling` | Asks before a link opens a file or folder. **Yes, and Don't Ask Again** turns it off. Only your user settings count |
| `security.promptForRemoteFileProtocolHandling` | The same for files and folders of other computers |

## What pages of extensions can use

Pages of extensions can't use the camera or the microphone, as in VS Code. On Windows they get no location and no devices either, but they can read the clipboard and show notifications without a question. [Browser tabs](browser.md) have rules of their own.

## Close pages with the view

Turn on `extensions.closeExtensionDetailsOnViewChange` to close the pages of extensions when you go from the Extensions view to another view in the side bar. Other editors stay open.
