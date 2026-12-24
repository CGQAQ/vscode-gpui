# Brackets

Each pair of brackets has the color of its depth, so both ends are easy to find. A bracket without a partner is red. Brackets in strings and comments are left out.

Put the cursor next to a bracket to mark it and its partner. Inside a pair, the brackets around the cursor are marked. A pair next to the cursor also shows in the scrollbar.

## Connect a pair with a line

Set `editor.guides.bracketPairs` to `true` to draw a line from the row of each opening bracket to its closing bracket. Choose `active` to see only the pair around the cursor.

The line of that pair is stronger and continues to both brackets. To see this for every pair, set `editor.guides.bracketPairsHorizontal` to `true`.

A bracket line replaces an indentation guide in the same place.

## Close a bracket once

When you type an opening bracket, the closing one is added after [every cursor](line-commands.md#indentation-and-brackets). This does not happen if a later closing bracket has no partner yet. Typing `(` in front of a single `)` gives `()`, not `())`. Set `editor.autoClosingBrackets` to `always` to add one every time.

## Settings

Find these in Settings, or set them for a single language in settings.json.

| Setting | Default | What it does |
| --- | --- | --- |
| `editor.bracketPairColorization.enabled` | `true` | Colors brackets |
| `editor.bracketPairColorization.independentColorPoolPerBracketType` | `false` | Counts the depth of `()`, `[]` and `{}` separately |
| `editor.matchBrackets` | `always` | `near` marks only a pair next to the cursor, `never` marks none |
| `editor.guides.bracketPairs` | `false` | Draws lines for all pairs, or for the `active` one |
| `editor.guides.bracketPairsHorizontal` | `active` | Continues lines to the brackets |
| `editor.guides.highlightActiveBracketPair` | `true` | Makes the line around the cursor stronger |
| `editor.guides.highlightActiveIndentation` | `true` | `always` also highlights it next to bracket lines |
| `editor.language.brackets` | from the language | Pairs of brackets |
| `editor.language.colorizedBracketPairs` | from the language | Pairs that have a color |

For example, color only round and square brackets in Rust files:

```json
"[rust]": {
  "editor.language.colorizedBracketPairs": [["(", ")"], ["[", "]"]]
}
```

## Colors

Change these in `workbench.colorCustomizations`:

| Color | Used for |
| --- | --- |
| `editorBracketHighlight.foreground1` to `foreground6` | Brackets by depth. The colors repeat after the last one. |
| `editorBracketHighlight.unexpectedBracket.foreground` | A bracket without a partner |
| `editorBracketMatch.background`, `.border` and `.foreground` | The pair at the cursor |
| `editorBracketPairGuide.background1` to `background6` | Lines by depth. Without one, the line has the bracket's color. |
| `editorBracketPairGuide.activeBackground1` to `activeBackground6` | The line of the pair around the cursor |
| `editorOverviewRuler.bracketMatchForeground` | The mark in the scrollbar |

## Limits

- Files over 5 MB have no bracket colors. The same is true if a file takes longer than 1.5 seconds to read.
- In a language that only an extension's grammar describes, strings and comments are recognized by their usual quotes and marks.
- In a comparison, only a modified side that you can edit has bracket colors.
