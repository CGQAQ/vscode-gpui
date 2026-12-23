# Several repositories

A window with several folders can hold several repositories. Source Control lists them above the changes. Click one to see its changes, or move with the arrow keys and press Enter. Each one keeps its own commit message.

Folders that are not in Git are left out. An extension can add repositories of its own.

## The active repository

Source Control and the status bar show the repository of the file in the editor. Open a file of another repository, and it takes over. A click in the list shows another one until you go to another file. A repository of an extension stays until you choose another one.

To keep one repository, give `scm.setActiveProvider` a shortcut in `keybindings.json` and choose the repository from its list. A pin marks it. Choose **Auto** in the same list to follow the editor again.

```json
[{ "key": "ctrl+alt+r", "command": "scm.setActiveProvider" }]
```

## Order and size

Open the **…** menu above the list and choose **View & Sort**, then **Repositories**, to sort by discovery time, name or path. Discovery time is the order of the folders in the workspace. The window remembers your choice.

Right-click a repository to open a terminal in its folder.

| Setting | Default | What it does |
| --- | --- | --- |
| `scm.repositories.sortOrder` | `discovery time` | Order until you choose one in the menu: `discovery time`, `name` or `path` |
| `scm.repositories.visible` | `10` | Rows before the list scrolls. `0` shows all of them. |
| `scm.alwaysShowRepositories` | `false` | Shows the list even if there is only one repository |
| `scm.providerCountBadge` | `hidden` | Shows the number of changes beside each repository: `auto` if there are any, `visible` always |
| `terminal.sourceControlRepositoriesKind` | `integrated` | Which terminal the menu of a repository offers: `integrated`, `external` or `both` |

Changes in other repositories than the one you see are counted every 20 seconds while Source Control is open.
