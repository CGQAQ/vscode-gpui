# Editors of a branch

Turn on `scm.workingSets.enabled` to let each branch remember its editors. When you switch to another branch, the window keeps what is open for the old one and opens what you had on the new one, in the same groups. This works however you switch. After a switch in a terminal it takes a few seconds.

A branch that you visit for the first time starts with the editors that are open. Set `scm.workingSets.default` to `empty` to start it without any.

Editors with unsaved changes stay open on every branch. So do settings, comparisons, terminals and other pages that are more than a text file.

The window remembers the editors of every branch for its folder. Turning the setting off forgets them.

| Setting | Default | What it does |
| --- | --- | --- |
| `scm.workingSets.enabled` | `false` | Remembers the open editors of each branch |
| `scm.workingSets.default` | `current` | What a new branch starts with: the `current` editors, or `empty` for none |
