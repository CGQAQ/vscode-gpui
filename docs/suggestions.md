# Suggestions

Shortcuts are for Windows unless noted. On macOS use **⌘** for **Ctrl**, except together with Space. The settings below are also in Settings and can differ for each language.

Suggestions come from language extensions, snippets and the words of open files. In a [new file](line-display.md#new-files), choose a language first. A list opens while you type a word or after a character such as `.`, and it gets shorter as you type on. Press **Ctrl+Space** to open it yourself.

You can leave letters out. `cnl` finds `console`, for example.

## Choose a suggestion

| Key | Action |
| --- | --- |
| ↓ and ↑ | Select the next or previous one |
| Page Down and Page Up | Move by a page |
| Tab or Enter | Insert it |
| Shift+Tab or Shift+Enter | Insert it and replace the rest of the word, or keep the rest if replacing is your usual choice |
| Ctrl+Space | Show or hide details |
| Ctrl+Alt+Space | Move the keys to the details, and back |
| Ctrl+/ | Explain why a suggestion is where it is |
| Escape | Close the list |

Some characters insert the selected suggestion too, such as `(` after a function. The extension chooses them. Turn this off with `editor.acceptSuggestionOnCommitCharacter`.

If Enter should always start a new line, set `editor.acceptSuggestionOnEnter` to `off`. With `smart`, Enter only inserts a suggestion that changes your text.

A suggestion can add an import elsewhere in the file. **Ctrl+Z** takes back both.

## Read the details

The panel next to the list shows the type and the documentation of the selected suggestion. It stays open for the next lists until you close it. You can scroll it, select text in it and copy that with **Ctrl+C**.

Drag an edge of the list or the panel to change its size. The size of the list is kept for all windows. Double-click an edge to reset it, or run **Reset Suggest Widget Size**.

## Complete with Tab

Set `editor.tabCompletion` to `on` to insert the best suggestion with **Tab**, without any list. Press **Tab** again for the next one and **Shift+Tab** for the one before.

With `onlySnippets`, Tab expands the name of a snippet in front of the cursor.

## See suggestions as grey text

Set `editor.quickSuggestions` to `inline` to see only the best suggestion, as grey text at the cursor. **Tab** inserts it and **Ctrl+→** its next word. **Alt+]** and **Alt+[** go through the others.

With `editor.suggest.preview`, the list stays and the selected suggestion is also shown this way.

While the list is open, an extension can go on after the selected suggestion, and you see both as grey text. **Tab** inserts the suggestion from the list. What comes after it stays grey, and the next **Tab** inserts that too.

Grey text needs one cursor at the end of a line that does not wrap. It continues what you typed, so it does not appear if other letters have to change.

## Accept changes elsewhere

An extension can also suggest a change in another place of the file, for example the other uses of a name that you just changed. The old text gets a color, and the new text is in the line, below it or beside it. A sign at the left edge tells where the change is, also when that is outside of the screen. Then a box near the cursor shows the changed line and the function or class around it.

**Tab** goes to the change, and **Tab** again accepts it. If you are already there, one **Tab** is enough. After you accept one, the next one comes by itself. **Esc** rejects it. You can also click the sign, the box or the new text.

The change can also be in another file. Then the box has the name of that file. **Tab** opens it, and the next **Tab** accepts the change there.

If the extension allows it, **Shift+Tab** renames the symbol everywhere instead.

| Setting | Default | Effect |
| --- | --- | --- |
| `editor.inlineSuggest.edits.showCollapsed` | `false` | Shows only the sign until you go to the change. **Toggle Inline Suggestions Show Collapsed** changes this too |
| `editor.inlineSuggest.edits.renderSideBySide` | `auto` | Shows several new lines beside the old ones if there is room. With `never` they are always below |
| `editor.inlineSuggest.edits.showLongDistanceHint` | `true` | Shows a change outside of the screen or in another file in a box near the cursor. Without it there is only the sign |
| `editor.inlineSuggest.edits.longDistanceHintContextLineCount` | `0` | How many lines above and below the change that box has, up to 10 |
| `editor.inlineSuggest.edits.allowCodeShifting` | `always` | Moves lines and letters to make room. `horizontal` moves only letters, and with `never` the new text lies over the lines below |
| `editor.inlineSuggest.triggerCommandOnProviderChange` | `false` | Asks only for such changes, not for text at the cursor, when an extension says it has something new |

## Take a break from inline suggestions

Extensions can also show grey text, for example with code from an AI. Run **Snooze Inline Suggestions** to stop this for a while, and choose a time or type one in minutes. **Trigger Inline Suggestion** still works in that time. **Cancel Snooze Inline Suggestions** ends the break early, and closing the window does too.

| Setting | Default | Effect |
| --- | --- | --- |
| `editor.inlineSuggest.enabled` | `true` | Shows this text while you type |
| `editor.inlineSuggest.minShowDelay` | `0` | Waits this many milliseconds after a key, up to 10,000. After 750 the list of suggestions comes instead, unless `editor.quickSuggestions` is off |
| `editor.inlineSuggest.experimental.showOnSuggestConflict` | `never` | Keeps this text while the list of suggestions is open: `always`, or `whenSuggestListIsIncomplete` if the list can still get more. Tab then accepts from the list, and Ctrl+Right (⌘→ on macOS) the next word of the text |
| `editor.inlineSuggest.suppressInSnippetMode` | `true` | Shows none while you fill in the fields of a snippet |
| `editor.inlineSuggest.experimental.suppressInlineSuggestions` | | Ids of extensions that show none, with commas between them |
| `editor.inlineSuggest.syntaxHighlightingEnabled` | `true` | Shows suggested text in the colors of its language |
| `editor.inlineSuggest.fontFamily` | `default` | Font of this text. `default` means that of the editor |
| `editor.inlineSuggest.showToolbar` | `onHover` | Shows the buttons under the mouse, `always` or `never`. **Toggle Always Show Inline Suggestion Toolbar** changes this too |

## Settings

Choose when suggestions come:

| Setting | Effect |
| --- | --- |
| `editor.quickSuggestions` | Show them while you type: `on`, `inline`, `off`, or `offWhenInlineCompletions` if an extension shows grey text. One value for everything, or one each for `other`, `comments` and `strings`. Comments and strings start as `off` |
| `editor.quickSuggestionsDelay` | Wait this many milliseconds after a key |
| `editor.suggestOnTriggerCharacters` | Set to `false` to show none after a dot |
| `editor.wordBasedSuggestions` | Take words from the `currentDocument`, from `matchingDocuments` in the same language, from `allDocuments`, or `off` |
| `editor.inlineSuggest.suppressSuggestions` | Keep the list closed while an extension shows grey text |
| `editor.suggest.snippetsPreventQuickSuggestions` | Keep the list closed while you fill in a snippet |
| `editor.suggest.reopenOnDelete` | Open the list again when you delete the text that closed it |

Choose what is in the list and in which order:

| Setting | Effect |
| --- | --- |
| `editor.suggestSelection` | Select the best one first, or the one you used last with `recentlyUsed` or `recentlyUsedByPrefix` |
| `editor.suggest.shareSuggestSelections` | Remember those for all windows |
| `editor.suggest.selectionMode` | Select nothing in a list that opened by itself: `never`, `whenTriggerCharacter` or `whenQuickSuggestion` |
| `editor.snippetSuggestions` | Put snippets at the `top` or `bottom`, or leave them out with `none` |
| `editor.suggest.localityBonus` | Prefer words close to the cursor |
| `editor.suggest.filterGraceful`, `editor.suggest.matchOnWordStartOnly` | Accept small typos, and start a match only at the start of a word |
| `editor.suggest.showWords`, `editor.suggest.showKeywords` and others | Set to `false` to leave out one kind. `editor.suggest.showDeprecated` leaves out what should not be used any more |
| `editor.suggest.filteredTypes` | An older way to leave out kinds, such as `{ "keyword": false }`. It counts for the kinds whose own setting you haven't changed |

Choose how the list looks:

| Setting | Effect |
| --- | --- |
| `editor.suggestFontSize`, `editor.suggestLineHeight` | Size of its text and rows. With zero they are those of the editor |
| `editor.suggest.showStatusBar` | Show a bar with keys below the list |
| `editor.suggest.showInlineDetails` | Set to `false` to keep types out of the list |
| `editor.suggest.fitWidthToDetails` | Make the list as wide as its texts need |
| `editor.suggest.showIcons` | Set to `false` to hide the icons |

`editor.suggest.insertMode` decides whether Tab keeps the rest of the word, `insert`, or takes it away, `replace`.

## Use other keys

Search for `suggest` in Keyboard Shortcuts to give these keys to other commands. In a `when` clause, `suggestWidgetVisible` is true while a list is open. `suggestWidgetHasFocusedSuggestion`, `suggestWidgetDetailsVisible`, `hasOtherSuggestions` and `hasSnippetCompletions` work too.
