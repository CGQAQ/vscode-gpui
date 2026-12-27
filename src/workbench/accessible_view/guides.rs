//! What the help says about each part of the window. A name in braces is a
//! command and becomes its key.
use super::Topic;

const EDITOR: &str = "\
# The text editor

The cursor is in the text of a file.

- All commands, with their keys: {workbench.action.showCommands}
- Open a file by its name: {workbench.action.quickOpen}
- Settings for accessibility: {workbench.action.openAccessibilitySettings}
- Sounds and what they mean: {signals.sounds.help}

## Read

- What is known about the word at the cursor: {editor.action.showHover}
- The same as a text that you can read line by line: {editor.action.accessibleView}
- Where the cursor is, with its line and column: {editor.action.announceCursorPosition}
- Parameters of the function that you call: {editor.action.triggerParameterHints}
- Next problem in this file: {editor.action.marker.next}
- Next problem in all files: {editor.action.marker.nextInFiles}
- Fixes for the problem at the cursor: {editor.action.quickFix}

## Move

- Go to a symbol of the file: {workbench.action.gotoSymbol}
- Go to a line: {workbench.action.gotoLine}
- Go to the definition: {editor.action.revealDefinition}
- All places that use a symbol: {editor.action.goToReferences}
- Back to where you were: {workbench.action.navigateBack}
- Fold the lines at the cursor: {editor.fold}
- Unfold them: {editor.unfold}
- Next changed line of a file in Git: {editor.action.dirtydiff.next}

## Write

- Suggestions: {editor.action.triggerSuggest}
- Rename a symbol: {editor.action.rename}
- Tab writes a tab. To move the keyboard on with it instead: {editor.action.toggleTabFocusMode}

## Other parts of the window

- Next part: {workbench.action.focusNextPart}
- Side bar: {workbench.action.focusSideBar}
- Panel: {workbench.action.focusPanel}
- Terminal: {workbench.action.terminal.toggleTerminal}
- Problems: {workbench.action.problems.focus}";

const DIFF: &str = "\
# The comparison

This editor compares two texts. The original is on the left side, and the changed text is on the right side. With one column, removed lines are above the added ones.

- Next change: {workbench.action.compareEditor.nextChange}
- Previous change: {workbench.action.compareEditor.previousChange}
- Read the changes line by line in the Accessible Diff Viewer, also the next one: {editor.action.accessibleDiffViewer.next}
- Read the previous one there: {editor.action.accessibleDiffViewer.prev}
- Read the change as a text, with a minus before removed lines and a plus before added ones: {editor.action.accessibleView}
- Go to the other side: {workbench.action.compareEditor.focusOtherSide}
- One column or two: {toggle.diff.renderSideBySide}
- Hide lines without a change: {diffEditor.toggleCollapseUnchangedRegions}
- Take the change back: {diffEditor.revert}

Going to a change plays a sound for added, removed or changed lines, if you want that: {signals.sounds.help}";

const MERGE: &str = "\
# The merge editor

This editor combines two versions of a file. The current and the incoming version are at the top, and the result is below them.

- Next conflict that is still open: {merge.goToNextUnhandledConflict}
- Previous conflict that is still open: {merge.goToPreviousUnhandledConflict}
- Take the version from the left for this conflict: {merge.toggleActiveConflictInput1}
- Take the version from the right for this conflict: {merge.toggleActiveConflictInput2}
- Go to the other version: {mergeEditor.toggleBetweenInputs}
- Finish the merge: {mergeEditor.acceptMerge}";

const REPL: &str = "\
# The REPL

The box at the bottom takes code. The cells above it are what ran, each with its output.

## In the box

- Run the code: {repl.execute} in a REPL, {interactive.execute} in an interactive window
- Read the output of the last cell: {editor.action.accessibleView}
- The cells above: {interactive.history.focus}

## In the cells above

- Next and previous cell: down and up arrow
- Read the output of the cell: {editor.action.accessibleView}
- The code of the cell, which can't be changed: {notebook.cell.edit}
- Back to the list: {notebook.cell.quitEdit}
- Delete the cell: {notebook.cell.delete}

## From anywhere

- The box of the REPL that ran last: {repl.input.focus}
- The last cell of it: {repl.focusLastItemExecuted}
- The variables of the notebook in front: {notebook.openVariablesView}

## Settings

- `accessibility.replEditor.readLastExecutionOutput`: hear the output when code has run
- `accessibility.replEditor.autoFocusReplExecution`: where the keyboard goes when code runs";

const NOTEBOOK: &str = "\
# The notebook

A notebook is a list of cells with code or with text. The keyboard is either in the list or in the text of one cell.

## In the list

- Next and previous cell: down and up arrow
- Edit the cell: {notebook.cell.edit}
- Read the output of the cell: {editor.action.accessibleView}
- New cell with code below: {notebook.cell.insertCodeCellBelow}
- New cell with text below: {notebook.cell.insertMarkdownCellBelow}
- Delete the cell: {notebook.cell.delete}
- First cell: {notebook.focusTop}
- Last cell: {notebook.focusBottom}

## In the text of a cell

- Back to the list: {notebook.cell.quitEdit}
- Text of the next cell: {notebook.focusNextEditor}
- Text of the previous cell: {notebook.focusPreviousEditor}

## Run

- Run the cell and stay: {notebook.cell.execute}
- Run the cell and go to the next one: {notebook.cell.executeAndSelectBelow}
- Run all cells: {notebook.execute}
- Choose what runs the cells: {notebook.selectKernel}";

const TERMINAL: &str = "\
# The terminal

What you type goes to a shell.

- Read the output line by line: {editor.action.accessibleView}
- The commands that you ran, with their results: {workbench.action.terminal.runRecentCommand}
- Folders where you were: {workbench.action.terminal.goToRecentDirectory}
- Find in the output: {workbench.action.terminal.focusFind}
- Copy the output of the last command: {workbench.action.terminal.copyLastCommandOutput}
- Tab goes to the shell. To move the keyboard on with it instead: {editor.action.toggleTabFocusMode}

## Several terminals

- New terminal: {workbench.action.terminal.new}
- Next terminal: {workbench.action.terminal.focusNext}
- Previous terminal: {workbench.action.terminal.focusPrevious}
- Another terminal beside this one: {workbench.action.terminal.split}
- Next terminal of the same group: {workbench.action.terminal.focusNextPane}
- Close the terminal: {workbench.action.terminal.kill}
- Back to the editor: {workbench.action.focusActiveEditorGroup}

A shell with shell integration tells which commands failed. There can be a sound for that: {signals.sounds.help}

Set terminal.integrated.accessibleViewFocusOnCommandExecution to go to the output each time a command runs. Set terminal.integrated.accessibleViewPreserveCursorPosition to come back to the line where you were.";

const CONSOLE: &str = "\
# The debug console

Type an expression and press Enter to see its value in the program that is stopped.

- Read the output line by line: {editor.action.accessibleView}
- Earlier expressions: up and down arrow
- Remove all output: {workbench.debug.panel.action.clearReplAction}
- Next console, if several programs run: {workbench.action.debug.nextConsole}
- Go to the values of variables: {workbench.debug.action.focusVariablesView}
- Go to the call stack: {workbench.debug.action.focusCallStackView}";

const DEBUG: &str = "\
# Run and debug

- Start, or go on after a stop: {debug.start}
- Start without debugging: {workbench.action.debug.run}
- Stop: {workbench.action.debug.stop}
- Pause: {workbench.action.debug.pause}
- Next line: {workbench.action.debug.stepOver}
- Into a function: {workbench.action.debug.stepInto}
- Out of a function: {workbench.action.debug.stepOut}
- Breakpoint on the line of the cursor: {editor.debug.action.toggleBreakpoint}

## Parts of this view

- Variables: {workbench.debug.action.focusVariablesView}
- Watch: {workbench.debug.action.focusWatchView}
- Call stack: {workbench.debug.action.focusCallStackView}
- Breakpoints: {workbench.debug.action.focusBreakpointsView}
- Debug console: {workbench.debug.action.focusRepl}

Left and right arrow close and open a row that has others below it.";

const COMMENTS: &str = "\
# Comments

A comment belongs to a line of a file. Several comments on one line are a conversation.

- Read the conversation comment by comment: {editor.action.accessibleView}
- Send what you wrote: {key:cmd-enter}
- Close the conversation: {key:escape}
- Next conversation: {editor.action.nextCommentThreadAction}
- Previous conversation: {editor.action.previousCommentThreadAction}
- Add a comment to the line of the cursor: {workbench.action.addComment}
- Go to the comment on the line of the cursor: {workbench.action.focusCommentOnCurrentLine}
- All comments: {workbench.panel.comments}";

const CHANGES: &str = "\
# Source control

This view lists the files that have changed since the last commit.

- Commit what is staged, from the message field: {scm.acceptInput}
- Go to the next message field: {workbench.scm.action.focusNextInput}
- Go to the next group of files: {workbench.scm.action.focusNextResourceGroup}
- Go to the previous group of files: {workbench.scm.action.focusPreviousResourceGroup}
- Open the changes of the file in the editor: {git.open}
- Stage the file: {git.stage}
- Take the file off the stage: {git.unstage}

In the message field, the up arrow in the first line shows older messages.";

const FILES: &str = "\
# Changed files

This list has the files whose changes are in the editor.

- Go through the files: up arrow and down arrow
- Close or open a folder in the tree: left arrow and right arrow
- Go to the changes of the file: {key:enter}
- Show the changes and stay in the list: {key:space}
- Hide the list: {multiDiffEditor.toggleFileList}
- Come back to it from the changes: {multiDiffEditor.focusFileList}

The arrow beside Toggle Files, above the changes, opens a menu. There you choose a list or a tree of folders, at the left or at the right.";

const SEARCH: &str = "\
# Search

Type a text and press Enter to find it in all files.

- Next field: {search.focus.nextInputBox}
- Previous field: {search.focus.previousInputBox}
- Go to the results: {search.action.focusSearchList}
- Open the next result: {search.action.focusNextSearchResult}
- Open the previous result: {search.action.focusPreviousSearchResult}
- Match upper and lower case: {toggleSearchCaseSensitive}
- Match whole words: {toggleSearchWholeWord}
- Regular expression: {toggleSearchRegex}
- Files to search and to leave out: {workbench.action.search.toggleQueryDetails}
- Results as a text in an editor: {search.action.openInEditor}
- Remove all results: {search.action.clearSearchResults}";

const FIND: &str = "\
# Find in the file

Type a text to find it. The cursor of the editor goes to the match.

- Next match: {editor.action.nextMatchFindAction}
- Previous match: {editor.action.previousMatchFindAction}
- Match upper and lower case: {toggleFindCaseSensitive}
- Match whole words: {toggleFindWholeWord}
- Regular expression: {toggleFindRegex}
- Only in the selected lines: {toggleFindInSelection}
- Replace this match: {editor.action.replaceOne}
- Replace all matches: {editor.action.replaceAll}
- Select all matches: {editor.action.selectAllMatches}
- Back to the text: {closeFindWidget}";

const TERMINAL_FIND: &str = "\
# Find in the terminal

Type a text to find it in the output, also in lines that have moved out of sight. The search begins with the newest line and goes up.

- The match above: {key:enter}
- The match below: {key:shift-enter}
- Match upper and lower case: {workbench.action.terminal.toggleFindCaseSensitive}
- Match whole words: {workbench.action.terminal.toggleFindWholeWord}
- Regular expression: {workbench.action.terminal.toggleFindRegex}
- Back to the terminal: {workbench.action.terminal.hideFind}

The keyboard stays in the field, and the terminal scrolls to the match. A screen reader says which match it is and how many there are.";

const PAGE_FIND: &str = "\
# Find in the page

Type a text to find it in the page of this editor.

- Next match: {key:enter}
- Previous match: {key:shift-enter}
- Back to the page: {key:escape}

The keyboard stays in the field, and the page scrolls to the match.";

const PROBLEM_FILTER: &str = "\
# The filter of Problems

This field doesn't go from match to match. The list below it only shows the problems that fit, and it changes while you type. A screen reader says how many are left.

- Go to the list: {problems.action.focusProblemsFromFilter}
- Earlier filters: up and down arrow. Below the newest one, the down arrow goes to the list
- Remove the text: {problems.action.clearFilterText}
- Show everything again, also what the buttons hide: {problems.action.clearFilters}

## What you can type

- A part of a message, or letters of a file name, a source or a code
- An exclamation mark and a text, to hide what the text finds
- Names of files with wildcards and commas between them, for example *.ts, !**/generated/**
- @source: and the name of a tool, to see only its problems

## What else the list can hide

- Errors: {workbench.actions.workbench.panel.markers.view.toggleErrors}
- Warnings: {workbench.actions.workbench.panel.markers.view.toggleWarnings}
- Infos: {workbench.actions.workbench.panel.markers.view.toggleInfos}
- Problems of other files than the active one: {workbench.actions.workbench.panel.markers.view.toggleActiveFile}

## Without the list

- Next problem in all files: {editor.action.marker.nextInFiles}
- Previous problem in all files: {editor.action.marker.prevInFiles}

Set problems.autoReveal to false if the list should not follow the file that you edit.";

const OUTPUT_FILTER: &str = "\
# The filter of Output

This field doesn't go from match to match. The text below it only has the lines that fit, and it changes while you type. New output is filtered as well. A screen reader says how many lines are left.

- Go to the text: down arrow
- Remove what you typed: {workbench.actions.workbench.panel.output.clearFilterText}

## What you can type

- A text, to see the lines that have it in upper or lower case
- Several texts with commas between them, to see the lines that have one of them
- An exclamation mark and a text, to hide the lines that have it
- A text in quotes, if it has a comma

## In a log

- Trace: {workbench.actions.workbench.panel.output.toggle.trace}
- Debug: {workbench.actions.workbench.panel.output.toggle.debug}
- Info: {workbench.actions.workbench.panel.output.toggle.info}
- Warnings: {workbench.actions.workbench.panel.output.toggle.warning}
- Errors: {workbench.actions.workbench.panel.output.toggle.error}

A message with several lines stays or goes as a whole.

Set output.smartScroll.enabled to false if new output should not scroll into view by itself.";

const SHORTCUTS: &str = "\
# Keyboard shortcuts

This page lists all commands and their keys. Type a word in the field at the top to find a command.

- To the search field: {keybindings.editor.searchKeybindings}
- From the field to the list: {keybindings.editor.focusKeybindings}
- Search for keys that you press: {keybindings.editor.recordSearchKeys}
- Earlier searches: up arrow in the field
- Change the key of the command: {keybindings.editor.defineKeybinding}
- Give the command another key: {keybindings.editor.addKeybinding}
- Change when the key works: {keybindings.editor.defineWhenExpression}
- Take the key away: {keybindings.editor.removeKeybinding}
- Copy the command with its key: {keybindings.editor.copyKeybindingEntry}
- All of this as a menu: Shift+F10
- Leave without a change: Escape";

const WALKTHROUGH: &str = "\
# The walkthrough

A walkthrough has a few steps. Each has a text, and most have a button that shows what the step is about.

- Next or previous step: Down or Up
- Check a step off, or take the check mark away: Space
- Go to the links and buttons of the step: Tab
- Read all steps as texts: {editor.action.accessibleView}
- Back to the start page: Escape
- Another walkthrough: {workbench.action.openWalkthrough}";

const NOTES: &str = "\
# The release notes

This page has the changes of a version, and of the ones before it.

- Read them line by line as a text: {editor.action.accessibleView}
- Go to the check box and the links of the page: Tab
- Change the check box, or follow a link: Enter or Space
- Show the notes of this version again, whenever you like: {update.showCurrentReleaseNotes}";

const VIEW: &str = "\
# The accessible view

This is a text of what had the keyboard before. You can read it with the arrow keys, select and copy it, but not change it.

- Next text: {editor.action.accessibleViewNext}
- Previous text: {editor.action.accessibleViewPrevious}
- Go to a heading, a paragraph or a command: {editor.action.accessibleViewGoToSymbol}
- Next piece of code: {editor.action.accessibleViewNextCodeBlock}
- Previous piece of code: {editor.action.accessibleViewPreviousCodeBlock}
- Next command in a terminal: {workbench.action.terminal.accessibleBufferGoToNextCommand}
- Previous command in a terminal: {workbench.action.terminal.accessibleBufferGoToPreviousCommand}
- First line: {workbench.action.terminal.scrollToTopAccessibleView}
- Last line: {workbench.action.terminal.scrollToBottomAccessibleView}
- Take the inline suggestion that you read: {editor.action.accessibleViewAcceptInlineCompletion}
- More detail in a hover: {editor.action.increaseHoverVerbosityLevelFromAccessibleView}
- Less detail in a hover: {editor.action.decreaseHoverVerbosityLevelFromAccessibleView}
- Open the link at the cursor: Enter

A letter or a digit closes the view as well. Set accessibility.accessibleView.closeOnKeyPress to false to change that.";

pub(super) fn guide(topic: Topic) -> &'static str {
    match topic {
        Topic::Diff => DIFF,
        Topic::Merge => MERGE,
        Topic::Notebook => NOTEBOOK,
        Topic::Repl => REPL,
        Topic::Terminal => TERMINAL,
        Topic::Console => CONSOLE,
        Topic::Debug => DEBUG,
        Topic::Comments => COMMENTS,
        Topic::Changes => CHANGES,
        Topic::Files => FILES,
        Topic::Search => SEARCH,
        Topic::Find => FIND,
        Topic::TerminalFind => TERMINAL_FIND,
        Topic::PageFind => PAGE_FIND,
        Topic::ProblemFilter => PROBLEM_FILTER,
        Topic::OutputFilter => OUTPUT_FILTER,
        Topic::Shortcuts => SHORTCUTS,
        Topic::Walkthrough => WALKTHROUGH,
        Topic::Notes => NOTES,
        Topic::View => VIEW,
        Topic::Editor | Topic::Hover | Topic::Suggestion | Topic::Notification | Topic::Own => {
            EDITOR
        }
    }
}
