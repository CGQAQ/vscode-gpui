# Compare two texts

A comparison shows an original text and a modified one. It opens when you click a change in Source Control, compare a file with its saved version, choose **Compare Selected** in Explorer, or open an entry of the timeline.

Shortcuts are for Windows unless noted. On macOS use **⌘** for **Ctrl** and **⌥** for **Alt**. The settings are also in Settings and can differ for each language of the modified file.

## Choose one or two columns

A comparison has two columns when its editor is wider than 900 pixels. In narrower ones, removed lines are above the added ones. The **…** button in the header has a menu to choose **Inline**, **Side by Side** or **Automatic**. **Compare: Toggle Inline View** switches between them.

| Setting | Default | What it does |
| --- | --- | --- |
| `diffEditor.renderSideBySide` | `true` | Shows two columns |
| `diffEditor.useInlineViewWhenSpaceIsLimited` | `true` | Shows one column in narrow editors |
| `diffEditor.renderSideBySideInlineBreakpoint` | `900` | The width in pixels up to which an editor is narrow |
| `diffEditor.wordWrap` | `inherit` | Wraps long lines like other editors, always (`on`) or never (`off`) |
| `diffEditor.renderIndicators` | `true` | Shows `+` and `−` beside changed lines |
| `diffEditor.hideOriginalLineNumbers` | `null` | With `true`, one column has only the line numbers of the modified text |

## Move through the changes

Press **Alt+F5** and **Shift+Alt+F5**, or use the arrows in the header. **F7** and **Shift+F7** do the same.

A click chooses the side that commands work with. Its name in the header stands out. **Diff Editor: Switch Side** goes to the other one, and **Open Active Diff Side** (Ctrl+K Shift+O) opens its file. When both sides are files, **Compare: Swap Left and Right Editor Side** exchanges them.

## Compare texts without files

**File: Compare New Untitled Text Files** opens two empty documents and their comparison beside them. Paste or type a text into each one. The comparison follows a moment later.

For documents that are open already, use their menus under **Open Editors** in Explorer. Choose **Select for Compare** in the first one, then **Compare with Selected** in the other. One of them can be a file.

## Leave out what does not matter

Spaces and tabs at the start and end of lines do not count as a change. Click **Show Leading/Trailing Whitespace Differences** in the header, or set `diffEditor.ignoreTrimWhitespace` to `false`, to see them. If only such changes exist, the comparison says so and has a link that shows them.

Click **Toggle Collapse Unchanged Regions** to hide lines that are far from a change. A bar shows how many lines are missing. Its buttons show all of them, or more at one end. A double-click on the bar shows all, too. Then a button beside the first line hides them again. **Diff Editor: Show All Unchanged Regions** and **Diff Editor: Collapse All Unchanged Regions** do this for the whole comparison.

| Setting | Default | What it does |
| --- | --- | --- |
| `diffEditor.hideUnchangedRegions.enabled` | `false` | Hides unchanged lines |
| `diffEditor.hideUnchangedRegions.contextLineCount` | `3` | Lines that stay before and after a change |
| `diffEditor.hideUnchangedRegions.minimumLineCount` | `3` | Hides no fewer lines than this |
| `diffEditor.hideUnchangedRegions.revealLineCount` | `20` | Lines that one click shows |

## Take a change back

When the modified side is a file on your computer, each change has a button that puts the original lines back. In two columns it is an arrow between them. **Diff Editor: Revert** does the same for the current change.

The file becomes an edited document in a tab. Nothing is saved, and Undo in that tab brings the change back. If the file changed since you opened the comparison, the button only refreshes the comparison.

Set `diffEditor.renderGutterMenu` to `false` to have the button only in two columns, and `diffEditor.renderMarginRevertIcon` to `false` as well to have none.

## Choose how changes are found

| Setting | Default | What it does |
| --- | --- | --- |
| `diffEditor.diffAlgorithm` | `advanced` | `advanced` marks whole words and keeps related lines together. `legacy` looks for the fewest changed lines. |
| `diffEditor.maxComputationTime` | `5000` | Milliseconds until the comparison gives up and shows a rougher result. `0` has no limit. |
| `diffEditor.maxFileSize` | `50` | Megabytes. Larger files count as one change. `0` has no limit. |
| `diffEditor.experimental.showMoves` | `false` | In two columns, says where moved code came from and where it went. Click the label to go there. |
| `diffEditor.experimental.showEmptyDecorations` | `true` | Marks the place where the other side has more characters |

## Limits

- You cannot type in a comparison. Open the file or the untitled document to edit it.
- Comparisons do not have code lenses or syntax colors.
- Each side can have up to 16 MB and 100,000 lines, whatever `diffEditor.maxFileSize` says.
- Git can stage single hunks and lines only while the file is saved.
- The [merge editor](merging.md) and comparisons inside other views do not use these settings.
