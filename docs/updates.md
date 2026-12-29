# New versions of Code GPUI

Code GPUI looks for a new version of itself only when you ask it to. Its versions are the [releases on GitHub](https://github.com/CGQAQ/vscode-gpui/releases). If there is no public one, the check says **No release found** and offers to open that page. While the project is private, only people who are signed in on GitHub and may read it see its releases there, and the app itself finds none. A check that starts by itself says nothing then.

## Get a new version

1. Run **Code GPUI: Check for Updates…**, or choose **Check for Updates…** in the menu of the gear or in **Help**. On macOS it is in the **Code GPUI** menu.
2. If there is a newer version, the title bar shows **Update**. Rest the mouse on it to see both versions, how far the download is, and a button for the release notes.
3. What comes next depends on your copy of the app:

| Copy | What happens |
| --- | --- |
| Installed with the setup program on Windows | The new version downloads by itself. **Restart to Update** closes all windows, asks about unsaved text as **Exit** does, installs the version and opens your windows again. |
| The app from the disk image on macOS | **Download Update** fetches the disk image and **Install Update…** opens it. Quit Code GPUI, drag the new app to the Applications folder and start it. |
| A build of your own | **Download Update** opens the page of the release in your browser. |

Older versions, drafts and pre-releases are never offered. Nothing is installed without your click. If an extension runs the command that installs a version or restarts the app, Code GPUI asks you first.

The app compares each download with the checksum of the release before it uses it, and again just before the installation. This finds files that arrived damaged or that changed on your computer. It does not protect you against somebody who can change the release itself, because the checksum comes from the same place. The releases have no signature that the app could check.

If something goes wrong, the card below the button gives the reason, for example a broken connection or a full disk. A failed download is deleted, and you can check again.

Close other copies of Code GPUI before you restart to update. A `code-gpui` command in a terminal starts a copy of its own.

## Let the app look by itself

Set `update.mode` in your user settings:

| Value | When Code GPUI asks GitHub |
| --- | --- |
| `manual` | When you ask it to. This is the default. |
| `start` | Half a minute after each start |
| `default` | Half a minute after the start, then every hour |
| `none` | Never. The commands are gone, and a download that is under way stops. |

A check that starts by itself only shows the button and a number on the gear if there is a new version. It sends nothing about you or your files.

Start the app with `--disable-updates` to turn updates off only until you close it.

An administrator can [fix this setting for everybody](policies.md). The card then says so if updates are off.

On a [metered connection](extensions.md#save-data-on-a-metered-connection) these checks wait. **Check for Updates…** still works, but the download that follows needs another click.

| Setting | What it does |
| --- | --- |
| `update.enableWindowsBackgroundUpdates` | Set to `false` to start each download yourself on Windows |
| `update.titleBar` | Set to `false` to hide the button. The gear still shows a new version, and errors come as messages. |
| `update.showReleaseNotes` | Set to `false` to start without release notes after an update |
| `update.showPostInstallInfo` | Set to `true` to see a small card with the news after an update instead of the release notes |
| `update.showOutdatedBuildReminder` | An installed version that is more than two months old says so, at most once a month and without going online. Set to `false` to turn this off. |

## Keep your files elsewhere

An update replaces the folder in which Code GPUI is installed, with everything in it. Don't keep projects of your own there. A message warns you if you open such a folder.

## Read what has changed

**Code GPUI: Show Release Notes** opens the changes of your version and of the ones before it. **Show earlier versions** adds more. The page works offline. It opens by itself after an update that changes one of the first two numbers of the version, and then starts with everything that is new since your last one.

**Download Code GPUI** opens the page of the newest release in your browser.

**Developer: Show Update Info** shows a card with a text of your own, in Markdown or as JSON with a title, features and buttons. Leave the text empty to see what is new in your version.
