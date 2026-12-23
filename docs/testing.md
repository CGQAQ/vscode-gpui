# Test results

Shortcuts are for Windows unless noted. On macOS use **⌘** for **Ctrl**. **Ctrl+; A** means: press **Ctrl+;**, let go, then press **A**.

Tests come from extensions. Open Testing with the flask in the Activity Bar. The [README](../README.md#run-tests) explains profiles, continuous runs and coverage.

## Run tests

| Key | Action |
| --- | --- |
| Ctrl+; A | Run all tests |
| Ctrl+; Ctrl+A | Debug all tests |
| Ctrl+; Ctrl+Shift+A | Run all tests with coverage |
| Ctrl+; L | Rerun the last run |
| Ctrl+; Ctrl+L | Debug the last run |
| Ctrl+; E | Rerun the tests that failed |
| Ctrl+; Ctrl+E | Debug the tests that failed |
| Ctrl+; Ctrl+X | Cancel the run |

## Read the results

A run opens **Test Results** in the panel. One side shows the output with its colours. The other side lists the tests, and those that failed come first.

Select a test to see its message or, if it has none, its output. A test with several messages has a row for each. If a test expected another value, you see both values compared.

Below a message is its call stack, with the code around each place. Click a line to open the file there. Click the name of a place to hide its code. The buttons above the message run or debug the test again.

Use the arrow keys, **Home**, **End** and **Enter** in the list. The buttons of a row are also in its context menu. Earlier runs are at the end of the list, up to 32 of them. They are gone when you close the window.

Drag the line between the two sides to move it. **Test: Toggle Tree Position** puts the list on the other side. **Test: Open in Editor** opens the message or the output in a tab. **Test: Clear All Results** removes everything.

## See a message in the code

Click a failed test in Testing, or press **Ctrl+; Ctrl+M** for the message closest to the cursor. It opens below its line.

| Key | Action |
| --- | --- |
| Alt+F8 | Go to the next message of the run |
| Shift+Alt+F8 | Go to the previous one |
| Alt+H | Show or hide the list of results |
| Escape | Close it |

**Test: Collapse Stack Frames** hides the code of the call stack. The message closes by itself when its test runs again.

## Filter tests

Type in the field above the tests, or run **Test: Filter Tests**. The rules are:

| Text | Tests that are shown |
| --- | --- |
| `sum` | Those with this text in their name or in the name of their group |
| `sum, parse` | Those with one of the texts |
| `!slow` | Those without this text |
| `@failed` | Those that failed |
| `@executed` | Those that ran |
| `@doc` | Those of the active file |
| `@openedFiles` | Those of all open files |
| `@controller:tag` | Those with a tag of an extension. `!@controller:tag` hides them |

The button next to the field adds and removes the words with `@`. It also has **Fuzzy Match**, which finds `parse number` when you type `pnum`.

While the filter has text, **Run All Tests** and its relatives run only the tests that it finds. A group that is closed stays closed, so open it to see its tests. The filter is kept with the window.

## Settings

| Setting | Effect |
| --- | --- |
| `testing.automaticallyOpenTestResults` | Open Test Results on `openOnTestStart`, which is the default, or on `openOnTestFailure`. `openExplorerOnTestStart` opens Testing instead, and `neverOpen` opens nothing |
| `testing.automaticallyOpenPeekView` | Show a message in the code as soon as a test fails: `failureInVisibleDocument` only in files you see, `failureAnywhere` in any file. The default is `never` |
| `testing.automaticallyOpenPeekViewDuringAutoRun` | Do this during a continuous run too |
| `testing.resultsView.layout` | Put the list on the right with `treeRight` or on the left with `treeLeft` |

## Limits

Each task of a run keeps the last megabyte of its output. The panel shows its last 3,000 lines. A message with more than 400 lines is cut, and a link opens all of it. A message in the code does not move when you add lines above it.
