# Test results and coverage

Shortcuts are for Windows unless noted. On macOS use **⌘** for **Ctrl**. **Ctrl+; A** means: press **Ctrl+;**, let go, then press **A**.

Tests come from extensions. Open Testing with the flask in the Activity Bar.

## Run tests

| Key | Action |
| --- | --- |
| Ctrl+; A | Run all tests |
| Ctrl+; Ctrl+A | Debug all tests |
| Ctrl+; Ctrl+Shift+A | Run all tests with coverage |
| Ctrl+; C | Run the test at the cursor |
| Ctrl+; Ctrl+C | Debug the test at the cursor |
| Ctrl+; Ctrl+Shift+C | Run the test at the cursor with coverage |
| Ctrl+; F | Run the tests of the open file |
| Ctrl+; Ctrl+F | Debug the tests of the open file |
| Ctrl+; Ctrl+Shift+F | Run the tests of the open file with coverage |
| Ctrl+; L | Rerun the last run |
| Ctrl+; Ctrl+L | Debug the last run |
| Ctrl+; E | Rerun the tests that failed |
| Ctrl+; Ctrl+E | Debug the tests that failed |
| Ctrl+; Ctrl+Shift+L | Rerun the last run with coverage |
| Ctrl+; Ctrl+X | Cancel the run |

The test at the cursor is the smallest one around it. Without one, it is the next test above.

In Explorer, right-click a file or a folder and select **Run Tests**, **Debug Tests** or **Run Tests with Coverage**. For a folder, this runs the tests of all files in it.

If one extension has tests, its tests are at the top of the tree. With several, each extension has a row of its own. A test that ran shows how long it took, and a group shows the time of its tests together.

Click a test in the tree, or go to it with the arrow keys:

| Key | Action |
| --- | --- |
| Enter | Run the test, or all tests of the group |
| Space | Show the test in its file, or the message of a failed test. On a group, open or close it |
| Alt+Enter | Go to the test in its file |
| → and ← | Open and close a group |
| Menu key or Shift+F10 | Open the menu of the test |
| A letter | Start a new filter with it |

The menu, also with a right click, can run and debug a test, run it with coverage or another profile, turn continuous runs on or off, hide it, and go to its source.

The selected row and the one under the mouse have buttons for the most important of these. You can run one test while others are still running. If tests of several extensions are open, the row of an extension has **Refresh Tests**, which looks only for its tests.

The buttons above the tests run, debug or cover all tests that you see, so a filter also limits what they run. **Refresh Tests** looks for tests again, and the same button stops the search.

Files with changes are saved before tests run. Turn off `testing.saveBeforeTest` to prevent this.

### Choose a profile

An extension can have several profiles, for example for two versions of a runtime. **Test: Select Default Profile** chooses which of them run, debug or measure coverage. Mark one or more with Space and press Enter. The workspace remembers this. **Test: Configure Test Profiles** opens the settings of the extension for them.

### Run tests again and again

**Start Continuous Run** runs tests whenever something changes, if the extension can do that. Use the button with the round arrow on a group or a test for only this part, and hold Shift to choose a profile. **Stop Continuous Run** ends it. Cancel stops only the run that is going on.

### Look at earlier runs

**Test: Show Run History** has the last 32 runs until you close the window. **Rerun These Tests** runs the same tests with the same profiles. **Back to Live Results** leaves the history.

## Sort, list and hide tests

The menu **…** at the top of Testing has these choices. They are kept with the project.

| Choice | Effect |
| --- | --- |
| Sort by Location | Tests are in the order of their file. This is the default |
| Sort by Status | Tests that failed come first |
| Sort by Duration | Slow tests come first |
| View as List | Show tests without their groups. The names of the groups are beside each test |
| View as Tree | Show tests in their groups |
| Collapse All Tests | Close all groups |

**Hide Test** in the menu of a test removes it from the view. **Run All Tests** leaves it out too, as long as you don't run it by itself. The button next to the filter has **Show Hidden Tests**, which shows them with a crossed eye, and **Unhide All Tests**.

## The number at the icon

The Testing icon in the Activity Bar shows how many tests of the last run failed. While tests run, it has a circle instead, and an eye during a continuous run in which none failed. Set `testing.countBadge` to count the tests that passed or were skipped, or to `off`.

## Tests beside the line numbers

A file with tests has a button beside the line of each test. It shows how the test ended last: passed, failed, skipped, waiting or running. A test that has not run yet has a triangle, and a paler button means that the result is out of date. A line with several tests has one button for all of them.

Click the button to run the test. Hold **Alt** and click to debug it. Right-click it to run it with coverage, choose another profile, see its error or find it in Testing. For a line with several tests, the menu can run all of them, and it has a menu for each one.

The buttons move with their lines while you type. They share their space with breakpoints: if a line has both, the button of the test goes to the left of it. To set a breakpoint on a line with a test, press **F9** or use the menu of the right click. Comparisons have the buttons too, beside the numbers of the changed file.

Move the mouse over the start of a test to read its state and to open its last message.

## From code to its tests and back

Some extensions know which tests belong to a piece of code. Right-click the code and choose **Go to Related Test** or **Peek Related Test**. In a file with tests, **Go to Related Code** and **Peek Related Code** lead back. The commands are also in the Command Palette.

If a name has several tests, all of them show [below the line](definitions.md). `editor.gotoLocation.multipleTests` can change that: `goto` opens the first one, and `gotoAndPeek` does both.

**Ctrl+; C** runs these tests from the code too, so you need not leave it.

The entries are only there with an extension that uses the proposed API `testRelatedCode`.

## Read the results

A run opens **Test Results** in the panel. One side shows the output with its colours. The other side lists the tests, and those that failed come first.

Select a test to see its message or, if it has none, its output. A test with several messages has a row for each. If a test expected another value, you see both values compared.

Below a message is its call stack, with the code around each place. Click a line to open the file there. Click the name of a place to hide its code. The buttons above the message run or debug the test again.

Use the arrow keys, **Home**, **End** and **Enter** in the list. The buttons of a row are also in its context menu. Earlier runs are at the end of the list, up to 32 of them.

Results are kept with the project. When you open it again, each test shows how it ended last. The icons are paler, because the code can be different by now. The runs are still in the list, but without their messages and output.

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

## Messages behind the lines

After a run, the line that failed has a red box at its end with the reason, such as `5 != 4`. Click it to open the whole message below the line. What a test writes for a line is there in grey, up to 128 characters. Rest the mouse on it to read all of it, or click it to open the output of its test.

Press **Ctrl+; Ctrl+I**, or run **Test: Toggle Inline Test Output**, to hide the output or to show it again. The boxes with errors stay.

All of this moves with its lines while you type. If you change such a line, or something in its test, the messages of that test go away until it runs again. If a test has only an error and no output, the error stays when you change what is below it.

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

The buttons above the tests run only those that the filter finds. **Test: Run All Tests** and its relatives run the others too. A group that is closed stays closed, so open it to see its tests. The filter is kept with the window.

## See what the tests ran

Run tests with coverage to open **Test Coverage** below the tests. It lists the folders and files of the report. Each row shows how much of the code ran, in percent, and a bar each for statements, functions and branches. Rest the mouse on a row to read the numbers.

Open a file with its arrow to see its functions. The ones that never ran are faint. Click a file or a function to go to it. The arrow keys, **Home**, **End** and **Enter** work here too, and **F3** [finds a name](lists.md#find-a-name-in-a-tree).

The buttons above the list show the files of one test, sort by location, by coverage or by name, and close all rows. The order is kept with the window. To close the coverage, use the last button, or **Close Test Coverage** in Test Results. **View Test Coverage** at the same place brings it back until you run tests again.

The line numbers of a covered file are green for code that ran and red for code that didn't. Lines with both have stripes. The minimap shows this too, and the line above the text says how often the current line ran.

Every editor that shows the file has these colors, and so does a comparison with the file in it, also in a list of changes.

| Key | Action |
| --- | --- |
| Ctrl+; Ctrl+Shift+I | Color the code itself too, or stop that |
| Alt+F9 | Go to the next line that didn't run |
| Shift+Alt+F9 | Go to the previous one |

While coverage is open, Explorer shows the percentage of files and folders. **Test: Toggle Coverage in Explorer** hides it. **Test: Toggle Test Coverage Toolbar** adds a bar with all of these actions above covered files.

### See what one test ran

**Test: Filter Coverage by Test** shows only the files that one test ran. **Test: Filter Coverage by Test in Active Editor** lists the tests that ran the open file. Choose **All Tests** to see everything again. The extension has to tell which test ran what.

## Tests in extensions

Other extensions can work with the tests, for example to offer a button that runs one. A test has an ID, for example `["node", "math", "adds"]`: the controller, the groups and the test. Join the parts with the character `\u0000`.

| Command | Effect |
| --- | --- |
| `vscode.runTestsById` | Run tests. The first argument is what to do: 2 runs, 4 debugs and 8 runs with coverage. The IDs follow |
| `vscode.revealTest` | Show a test in its file. `{ "openToSide": true }` opens the file beside the active one, and `{ "preserveFocus": true }` leaves the keyboard where it is |
| `vscode.revealTestInExplorer` | Select a test in Testing |
| `vscode.peekTestError` | Show the last message of a test in the code. For a group, it is the one of the first test that failed. The answer is `false` if there is none |
| `vscode.testing.getTestsInFile` | The IDs of the tests in a file, each as a list of its parts |
| `vscode.testing.getControllersWithTests` | The controllers that have tests |
| `vscode.pickTestProfile` | Let the user choose a profile |
| `vscode.pickMultipleTestProfiles` | Let the user choose several profiles |

## Settings

| Setting | Effect |
| --- | --- |
| `testing.automaticallyOpenTestResults` | Open Test Results on `openOnTestStart`, which is the default, or on `openOnTestFailure`. `openExplorerOnTestStart` opens Testing instead, and `neverOpen` opens nothing |
| `testing.automaticallyOpenPeekView` | Show a message in the code as soon as a test fails: `failureInVisibleDocument` only in files you see, `failureAnywhere` in any file. The default is `never` |
| `testing.automaticallyOpenPeekViewDuringAutoRun` | Do this during a continuous run too |
| `testing.resultsView.layout` | Put the list on the right with `treeRight` or on the left with `treeLeft` |
| `testing.gutterEnabled` | Show tests beside the line numbers. On by default |
| `testing.defaultGutterClickAction` | What a click on such a test does: `run`, which is the default, `debug`, `runWithCoverage` or `contextMenu`. With **Alt**, a click debugs the test, or runs it if the setting is `debug` |
| `testing.showAllMessages` | Show the messages of all runs behind their lines, not only those of the last run. Off by default |
| `testing.countBadge` | Which tests the number at the Testing icon counts: `failed`, which is the default, `passed` or `skipped`. `off` shows none |
| `testing.followRunningTest` | Select the test that runs in Testing. If its group is closed, the group is selected. Off by default |
| `testing.alwaysRevealTestOnStateChange` | Open the groups around it too. Off by default |
| `testing.saveBeforeTest` | Save all files with changes before tests run. On by default |
| `testing.showCoverageInExplorer` | Show coverage in Explorer. On by default |
| `testing.displayedCoveragePercent` | What the percentage counts: `totalCoverage` for statements, functions and branches together, `statement` for statements only, or `minimum` for the lowest of the three |
| `testing.coverageBarThresholds` | From how many percent on a bar is `red`, `yellow` or `green`. The defaults are 0, 60 and 90 |
| `testing.coverageToolbarEnabled` | Show the toolbar above covered files. Off by default |
| `testing.coverageMinimapEnabled` | Show coverage in the minimap. On by default |

## Limits

Each task of a run keeps the last megabyte of its output. The panel shows its last 3,000 lines. A message with more than 400 lines is cut, and a link opens all of it. In comparisons and lists of files with changes, messages are behind the lines of the modified text. A click on an error in a list opens the file with the message.

Coverage goes away for a file that you change, so run the tests again after saving. A file that several tasks report has a row for each of them, and the totals of folders and of Explorer count all of them.
