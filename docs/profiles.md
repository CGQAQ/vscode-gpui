# Profiles

A profile is a named set of settings, keyboard shortcuts, snippets, tasks and extensions, for example one for each kind of work. You start with the profile **Default**. Every window uses one profile, and its extensions read the settings of that profile.

## Create a profile

Run **Profiles: New Profile...**, or choose **Preferences → Profiles** in the **File** menu (the app menu on macOS) and click **New Profile**. Type a name and choose an icon if you like. **Copy from** fills the new profile with what another one has. Then choose for each of them where it comes from:

| Choice | What the profile gets |
| --- | --- |
| Default | It shares them with the Default profile, also when they change later |
| None | It starts without any, and gets its own |
| Copy of the source | It starts with a copy, and keeps its own |

Click **Create**. The window keeps its profile until you check **Use this profile for the current window**.

## Extensions of a profile

Default has extensions for each folder: what you install stays with the folder that is open. A profile with its own extensions takes them along to every folder. What you install, update, disable or remove in one of its windows counts for all folders that use the profile. The heading of the Extensions view names it.

- A new profile has no extensions if you choose **None**.
- With **Default** it has those of the folder, like Default itself.
- A copy starts with the packages that the source has. A copy of Default starts with those of the folder that is open. Extensions that are off stay off.

A temporary profile, and one that `--profile` creates, start without extensions.

If two windows use the profile and you change its extensions in one of them, the other one shows a message. Click **Restart Extensions** there to use the change.

Extensions still run only in folders that you trust.

### One extension for all profiles

Choose **Apply Extension to all Profiles** in the menu of an installed extension. After you agree, every profile and every folder has it in the same version, together with the extensions that it needs and those of its pack. Updates count for all of them. Each profile can still turn it off for itself. The page of a profile marks these extensions with **All Profiles**.

A window that is already open shows a message when such an extension arrives or changes. Others get it when you open them.

`code-gpui --install-extension` installs an extension for all profiles too. See [Extensions on the command line](command-line.md#extensions).

Choose the same entry again to end this. The extension stays in the profile or folder of this window, and wherever you had installed it before. It leaves all others. **Uninstall (All Profiles)** also removes it from this window's profile or folder.

Named [extension profiles](install-extensions.md#share-an-extension-profile) don't take part, because you approve each of their packages.

### Export and import

A profile file can name the extensions of a profile. See [Take a profile to another computer](#take-a-profile-to-another-computer).

## Use a profile

| Command | What it does |
| --- | --- |
| Profiles: Switch Profile... | Give this window another profile |
| Profiles: New Window with Profile... | Open an empty window with a profile |
| Profiles: New Window with Temporary Profile | Open one with a new profile that is deleted along with its last window |
| Profiles: Save Current Profile As... | Start a new profile as a copy of this one |
| Preferences: Open Profiles (UI) | See and change all profiles |
| Profiles: Delete Profile... | Check the profiles to delete in a list |
| Developer: Reset Workspace Profiles Associations | Forget which folder has which profile |
| Developer: Cleanup Profiles | Delete files that are left from profiles that no longer exist |

A switch starts the extensions of the window again. The icon of the profile replaces the gear at the bottom of the activity bar. A profile without an icon adds its first two letters to the gear. With several profiles, the menu of the gear lists them, and a click on one switches to it.

A folder keeps the profile that it was last open with, and gets it back when you open it again. A new window without a folder has the profile of the window you used last. To use the same one each time, check **Use this profile as the default for new windows**, or set `window.newWindowProfile` to its name.

At the start, `code-gpui --profile Work .` opens the current folder with the profile `Work`, and creates it if there is none. `code-gpui --profile-temp` uses a temporary one.

## Change a profile

Choose a profile in the list of the **Profiles** page. A new name is saved while you type. Under **Contents** you decide what it shares with Default. A file that it no longer uses stays and is there again when you change back. **Open JSON** shows the file, and **Choose File** lists the snippet files. **Extensions** lists what the profile has installed. Click a name to open the page of the extension.

A profile from before it could have its own snippets, tasks or extensions shares them with Default until you change that here.

**Folders & Workspaces** lists the folders that use the profile. Add folders here, open one in a new window, move it to another profile or remove it.

**Delete** asks first. It deletes the settings, shortcuts, snippets, tasks and extensions of the profile. Its windows and folders go back to the profile for new windows, which is usually Default.

## Take a profile to another computer

A `.code-profile` file holds a whole profile, in the format of VS Code.

**Export…** on the page of a profile lists what the file can have: settings, keyboard shortcuts, snippets, tasks, the UI state and extensions. Uncheck what you want to leave out, click **Export…** and choose a file. What the profile shares with Default is unchecked at first. The Default profile needs a name for the file. **Profiles: Export Profile...** does the same for the profile of the window.

- Settings go into the file with their comments, but without those that only make sense on one computer, such as `git.path`. Read the rest before you give the file to someone. Settings and tasks can have names, addresses or passwords in them.
- The UI state says where the views are and which ones are hidden.
- The file has the names of the extensions, not the extensions themselves.

**Import Profile…** below **New Profile**, or **Profiles: Import Profile...**, reads such a file. A new profile starts with its name, its icon and all of its parts. For each part you can still choose **Default** or **None**. Then click **Create**. If a profile has the same name already, the button is called **Replace**, and it asks first.

- All profiles share one UI state here. It stays as it is unless you choose the one of the file, and then all windows change.
- The page of the new profile lists the extensions that are missing. Use the profile for the current window and click **Install…** to look them up and check them before anything is installed. **Forget** drops the list. Extensions that are off in the file are left out.
- MCP servers in the file are left out.

To move only some settings, shortcuts or extensions, click **Single Preferences…** or run **Profiles: Export Single Preferences...** and **Profiles: Import Single Preferences...**. They can also use a place that an extension offers. See [Move single settings](#move-single-settings).

### Move single settings

**Profiles: Export Single Preferences...** and **Profiles: Import Single Preferences...** work in a trusted folder. Choose **Local File**, or an extension that keeps profiles somewhere else. A question tells what the extension gets.

Mark entries with Space and press Enter to check them. Nothing is marked at first. An import adds the marked values and leaves everything else as it is.

- **Settings** and small values of extensions that are made for this. Texts that could hold anything, snippets and tasks are left out. A file can have up to 2 MiB.
- **Shortcuts** show their keys, command and condition, and which other commands have the same keys. They go to the end of `keybindings.json`, where they win. The list leaves out shortcuts with arguments other than those of `cursorMove`, and counts them. Shortcuts don't move between macOS and other systems.
- **Extensions** only go along as names. An import lists those that you don't have, asks before it looks them up on Open VSX, and again before it installs them, up to 12 at a time. It removes nothing.

## Share one setting between profiles

A window with settings of its own shows **Apply Setting to all Profiles** beside each setting in **Settings**. Click it and every profile takes this setting from Default. The names are in `workbench.settings.applyToAllProfiles`. Click it again to let each profile decide for itself.

Some settings always count for all profiles, such as proxies, updates and workspace trust. They are in the `settings.json` of Default. Open it with **Preferences: Open Application Settings (JSON)**.

## What profiles share

Each profile has its own memory for extensions, which is what they store with `globalState`. A new profile starts without it, and a profile from an earlier version starts with a copy of the one of Default. Files of extensions, passwords and other secrets, what extensions store for a folder, and the list of recent folders are the same in every profile. [Extension profiles](install-extensions.md#share-an-extension-profile) are another way to use packages in several folders. They only work in Default, and in profiles that share its extensions.

The windows of one app share their colors. When profiles have different color themes, all windows show the theme of the one that you switched to last.
