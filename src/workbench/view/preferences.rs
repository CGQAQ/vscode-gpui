use super::*;
use gpui_kit::component::input::Textarea;
mod components;
mod contents;
mod list_drag;
mod notes;

struct Setting {
    key: &'static str,
    title: &'static str,
    help: &'static str,
    values: &'static [&'static str],
}

/// Whether the Outline view shows one kind of symbol.
macro_rules! outline_kind {
    ($key:literal, $kind:literal) => {
        Setting {
            key: $key,
            title: concat!("Outline · Show ", $kind),
            help: "Show symbols of this kind in the Outline view. Hiding a kind also hides what is in it.",
            values: &["true", "false"],
        }
    };
}

/// Whether breadcrumbs show one kind of symbol.
macro_rules! crumb_kind {
    ($key:literal, $kind:literal) => {
        Setting {
            key: $key,
            title: concat!("Breadcrumbs · Show ", $kind),
            help: "Show symbols of this kind in breadcrumbs. Hiding a kind also hides what is in it.",
            values: &["true", "false"],
        }
    };
}

/// Whether suggestions of one kind are in the list.
macro_rules! suggest_kind {
    ($key:literal, $kind:literal) => {
        Setting {
            key: $key,
            title: concat!("Editor · Suggest: Show ", $kind),
            help: "Show suggestions of this kind.",
            values: &["true", "false"],
        }
    };
}

/// What a command does with several places.
macro_rules! several_places {
    ($key:literal, $title:literal, $command:literal) => {
        Setting {
            key: $key,
            title: concat!("Editor · Go to Location: ", $title),
            help: concat!(
                "What ",
                $command,
                " does with several places. It can show them below the line, go to the first one, or do both. After going, F12 leads to the next one."
            ),
            values: &["peek", "gotoAndPeek", "goto"],
        }
    };
}

/// What a command does when it leads to where the cursor is.
macro_rules! other_command {
    ($key:literal, $title:literal, $command:literal, $values:ident) => {
        Setting {
            key: $key,
            title: concat!("Editor · Go to Location: ", $title),
            help: concat!(
                "The command that runs instead when the cursor is already where ",
                $command,
                " leads."
            ),
            values: $values,
        }
    };
}

const REFERENCES_FIRST: &[&str] = &[
    "editor.action.goToReferences",
    "\"\"",
    "editor.action.referenceSearch.trigger",
    "editor.action.peekImplementation",
    "editor.action.goToImplementation",
    "editor.action.peekTypeDefinition",
    "editor.action.goToTypeDefinition",
    "editor.action.peekDeclaration",
    "editor.action.revealDeclaration",
    "editor.action.peekDefinition",
    "editor.action.revealDefinitionAside",
    "editor.action.revealDefinition",
];
const NOTHING_FIRST: &[&str] = &[
    "\"\"",
    "editor.action.referenceSearch.trigger",
    "editor.action.goToReferences",
    "editor.action.peekImplementation",
    "editor.action.goToImplementation",
    "editor.action.peekTypeDefinition",
    "editor.action.goToTypeDefinition",
    "editor.action.peekDeclaration",
    "editor.action.revealDeclaration",
    "editor.action.peekDefinition",
    "editor.action.revealDefinitionAside",
    "editor.action.revealDefinition",
];

// The first entry is the built-in default.
const CURSORS: &[&str] = &[
    "line",
    "line-thin",
    "block",
    "block-outline",
    "underline",
    "underline-thin",
];

/// The first one is the default.
const MENU_STYLES: &[&str] = if cfg!(target_os = "macos") {
    &["native", "custom", "inherit"]
} else {
    &["inherit", "custom", "native"]
};

const SETTINGS: &[Setting] = &[
    Setting {
        key: "files.autoSave",
        title: "Files · Auto Save",
        help: "Save existing text files on a timer or when focus changes.",
        values: &["off", "afterDelay", "onFocusChange", "onWindowChange"],
    },
    Setting {
        key: "files.autoSaveDelay",
        title: "Files · Auto Save Delay",
        help: "Milliseconds of inactivity before a delayed save.",
        values: &["1000", "500", "2000", "5000"],
    },
    Setting {
        key: "files.autoSaveWorkspaceFilesOnly",
        title: "Files · Auto Save Workspace Files Only",
        help: "Auto Save leaves files outside the open folders alone.",
        values: &["false", "true"],
    },
    Setting {
        key: "files.autoSaveWhenNoErrors",
        title: "Files · Auto Save When No Errors",
        help: "Auto Save waits until a file has no reported errors.",
        values: &["false", "true"],
    },
    Setting {
        key: "files.hotExit",
        title: "Files · Hot Exit",
        help: "Keep unsaved text when the last window closes, whenever a window with a folder closes, or never. User settings only.",
        values: &["onExit", "onExitAndWindowClose", "off"],
    },
    Setting {
        key: "files.trimTrailingWhitespace",
        title: "Files · Trim Trailing Whitespace",
        help: "Remove whitespace at the ends of lines when you save.",
        values: &["false", "true"],
    },
    Setting {
        key: "files.trimTrailingWhitespaceInRegexAndStrings",
        title: "Files · Trim Trailing Whitespace In Regex And Strings",
        help: "Also trim lines that end inside a multi-line string or regular expression.",
        values: &["true", "false"],
    },
    Setting {
        key: "files.insertFinalNewline",
        title: "Files · Insert Final Newline",
        help: "End a file with a line break when you save it.",
        values: &["false", "true"],
    },
    Setting {
        key: "files.trimFinalNewlines",
        title: "Files · Trim Final Newlines",
        help: "Remove extra empty lines at the end of a file when you save it.",
        values: &["false", "true"],
    },
    Setting {
        key: "files.saveConflictResolution",
        title: "Files · Save Conflict Resolution",
        help: "Choose what happens when another program changed the file that you save.",
        values: &["askUser", "overwriteFileOnDisk"],
    },
    Setting {
        key: "files.restoreUndoStack",
        title: "Files · Restore Undo Stack",
        help: "Keep the undo steps of a file for when you open it again.",
        values: &["true", "false"],
    },
    Setting {
        key: "workbench.editorLargeFileConfirmation",
        title: "Workbench · Editor Large File Confirmation",
        help: "Ask before opening files larger than this many MB. The editor itself opens files up to 50 MB.",
        values: &["1024", "1", "4", "8"],
    },
    Setting {
        key: "files.simpleDialog.enable",
        title: "Files · Simple Dialog: Enable",
        help: "Choose files and folders in a list inside the window instead of the dialog of the system.",
        values: &["false", "true"],
    },
    Setting {
        key: "files.simpleDialog.selectInitialPath",
        title: "Files · Simple Dialog: Select Initial Path",
        help: "Select the path that the simple dialog starts with, so that typing replaces it. With auto this depends on editor.accessibilitySupport.",
        values: &["auto", "on", "off"],
    },
    Setting {
        key: "multiDiffEditor.experimental.variant",
        title: "Multi Diff Editor · Experimental: Variant",
        help: "How the files look in a tab with the changes of several files: as cards with space around them, or as one list from edge to edge.",
        values: &["cards", "noCards"],
    },
    Setting {
        key: "multiDiffEditor.syncSplitView",
        title: "Multi Diff Editor · Sync Split View",
        help: "Move the line between the two sides in all files of a tab together. If off, each file has its own.",
        values: &["true", "false"],
    },
    Setting {
        key: "imageCarousel.explorerContextMenu.enabled",
        title: "Images Preview · Explorer Context Menu",
        help: "Show “Open in Images Preview” in the menus of images and folders in Explorer.",
        values: &["true", "false"],
    },
    Setting {
        key: "mediaPreview.video.autoPlay",
        title: "Media Preview · Video: Auto Play",
        help: "Start videos without sound as soon as they are opened.",
        values: &["false", "true"],
    },
    Setting {
        key: "mediaPreview.video.loop",
        title: "Media Preview · Video: Loop",
        help: "Start videos again when they end.",
        values: &["false", "true"],
    },
    Setting {
        key: "files.readonlyInclude",
        title: "Files · Readonly Include",
        help: "Open matching files as read-only. Patterns are relative to the workspace folder unless they are absolute.",
        values: &[],
    },
    Setting {
        key: "files.readonlyExclude",
        title: "Files · Readonly Exclude",
        help: "Keep matching files writeable even when Readonly Include covers them.",
        values: &[],
    },
    Setting {
        key: "files.readonlyFromPermissions",
        title: "Files · Readonly From Permissions",
        help: "Open files as read-only when their permissions do not allow writing.",
        values: &["false", "true"],
    },
    Setting {
        key: "files.participants.timeout",
        title: "Files · Participants Timeout",
        help: "Milliseconds that extensions get to react before a file is created, renamed or deleted. Use 0 to skip them.",
        values: &["60000", "0", "5000", "15000"],
    },
    Setting {
        key: "files.refactoring.autoSave",
        title: "Files · Refactoring Auto Save",
        help: "Save the files that a rename or another refactoring changed, when there is more than one.",
        values: &["true", "false"],
    },
    Setting {
        key: "editor.rename.enablePreview",
        title: "Editor · Rename · Enable Preview",
        help: "Look at the changes of a rename with Shift+Enter before they are made.",
        values: &["true", "false"],
    },
    Setting {
        key: "files.exclude",
        title: "Files · Exclude",
        help: "Hide paths in Explorer and search. Use workspace-relative glob patterns and prefix exceptions with !.",
        values: &[],
    },
    Setting {
        key: "search.exclude",
        title: "Search · Exclude",
        help: "Add search-only exclusions or set an inherited pattern to false to include it.",
        values: &[],
    },
    Setting {
        key: "explorer.excludeGitIgnore",
        title: "Explorer · Exclude Git Ignore",
        help: "Hide files and folders matching .gitignore rules in Explorer.",
        values: &["false", "true"],
    },
    Setting {
        key: "files.enableTrash",
        title: "Files · Enable Trash",
        help: "Move deleted files and folders to the system Trash or Recycle Bin. Without this, Delete is permanent.",
        values: &["true", "false"],
    },
    Setting {
        key: "explorer.autoReveal",
        title: "Explorer · Auto Reveal",
        help: "Select the file of the active editor in Explorer. With focusNoScroll the list does not scroll to it.",
        values: &["true", "false", "focusNoScroll"],
    },
    Setting {
        key: "explorer.autoRevealExclude",
        title: "Explorer · Auto Reveal Exclude",
        help: "Files that match these patterns are not selected when you open them.",
        values: &[],
    },
    Setting {
        key: "explorer.decorations.colors",
        title: "Explorer · Decorations: Colors",
        help: "Color the names of changed files, and of those that extensions mark.",
        values: &["true", "false"],
    },
    Setting {
        key: "explorer.decorations.badges",
        title: "Explorer · Decorations: Badges",
        help: "Show the letters of changed files, and the badges of extensions, beside file names.",
        values: &["true", "false"],
    },
    Setting {
        key: "explorer.compactFolders",
        title: "Explorer · Compact Folders",
        help: "Show folders that contain only one other folder together in one row.",
        values: &["true", "false"],
    },
    Setting {
        key: "explorer.sortOrder",
        title: "Explorer · Sort Order",
        help: "Order files and folders by name, type or time of the last change, and choose which come first.",
        values: &[
            "default",
            "mixed",
            "filesFirst",
            "type",
            "modified",
            "foldersNestsFiles",
        ],
    },
    Setting {
        key: "explorer.sortOrderLexicographicOptions",
        title: "Explorer · Sort Order Lexicographic Options",
        help: "Mix upper and lower case names, put one of them first, or use the Unicode order.",
        values: &["default", "upper", "lower", "unicode"],
    },
    Setting {
        key: "explorer.sortOrderReverse",
        title: "Explorer · Sort Order Reverse",
        help: "Reverse the order of files and folders.",
        values: &["false", "true"],
    },
    Setting {
        key: "explorer.fileNesting.enabled",
        title: "Explorer · File Nesting: Enabled",
        help: "Show related files under one file, such as a lock file under its package.json.",
        values: &["false", "true"],
    },
    Setting {
        key: "explorer.fileNesting.expand",
        title: "Explorer · File Nesting: Expand",
        help: "Open nested files from the start.",
        values: &["true", "false"],
    },
    Setting {
        key: "explorer.fileNesting.patterns",
        title: "Explorer · File Nesting: Patterns",
        help: "For each file pattern, the files to show under it, separated by commas. Use \"${capture}\" for the text that * matches.",
        values: &[],
    },
    Setting {
        key: "explorer.expandSingleFolderWorkspaces",
        title: "Explorer · Expand Single Folder Workspaces",
        help: "Open the folder of a workspace file that has only one folder.",
        values: &["true", "false"],
    },
    Setting {
        key: "explorer.enableDragAndDrop",
        title: "Explorer · Enable Drag and Drop",
        help: "Move files and folders in Explorer by dragging them.",
        values: &["true", "false"],
    },
    Setting {
        key: "explorer.confirmDragAndDrop",
        title: "Explorer · Confirm Drag and Drop",
        help: "Ask before files and folders are moved by dragging.",
        values: &["true", "false"],
    },
    Setting {
        key: "explorer.confirmDelete",
        title: "Explorer · Confirm Delete",
        help: "Ask before files and folders are moved to the Trash or Recycle Bin.",
        values: &["true", "false"],
    },
    Setting {
        key: "explorer.enableUndo",
        title: "Explorer · Enable Undo",
        help: "Undo and redo changes to files and folders while Explorer has the keyboard.",
        values: &["true", "false"],
    },
    Setting {
        key: "explorer.confirmUndo",
        title: "Explorer · Confirm Undo",
        help: "Ask before an undo that deletes files, before every undo, or only before a new file goes.",
        values: &["default", "verbose", "light"],
    },
    Setting {
        key: "explorer.confirmPasteNative",
        title: "Explorer · Confirm Paste Native",
        help: "Ask before files that were copied in another program are pasted.",
        values: &["true", "false"],
    },
    Setting {
        key: "explorer.incrementalNaming",
        title: "Explorer · Incremental Naming",
        help: "Name a pasted copy with the word “copy” or with a number, or ask to replace the existing file.",
        values: &["simple", "smart", "disabled"],
    },
    Setting {
        key: "explorer.autoOpenDroppedFile",
        title: "Explorer · Auto Open Dropped File",
        help: "Open a file that you drop into Explorer from another program.",
        values: &["true", "false"],
    },
    Setting {
        key: "explorer.copyPathSeparator",
        title: "Explorer · Copy Path Separator",
        help: "The separator in paths that Copy Path puts on the clipboard.",
        values: &["auto", "/", "\\"],
    },
    Setting {
        key: "explorer.copyRelativePathSeparator",
        title: "Explorer · Copy Relative Path Separator",
        help: "The separator in paths that Copy Relative Path puts on the clipboard.",
        values: &["auto", "/", "\\"],
    },
    Setting {
        key: "explorer.openEditors.visible",
        title: "Explorer · Open Editors: Visible",
        help: "How many rows Open Editors shows before it scrolls.",
        values: &["9", "5", "15", "30"],
    },
    Setting {
        key: "explorer.openEditors.minVisible",
        title: "Explorer · Open Editors: Min Visible",
        help: "How many rows Open Editors keeps even with fewer editors.",
        values: &["0", "3", "5", "9"],
    },
    Setting {
        key: "explorer.openEditors.sortOrder",
        title: "Explorer · Open Editors: Sort Order",
        help: "List editors as their tabs, by name or by path.",
        values: &["editorOrder", "alphabetical", "fullPath"],
    },
    Setting {
        key: "outline.icons",
        title: "Outline · Icons",
        help: "Show the kind of each symbol as an icon.",
        values: &["true", "false"],
    },
    Setting {
        key: "outline.collapseItems",
        title: "Outline · Collapse Items",
        help: "Start with every symbol open or closed.",
        values: &["alwaysExpand", "alwaysCollapse"],
    },
    Setting {
        key: "outline.problems.enabled",
        title: "Outline · Problems: Enabled",
        help: "Mark symbols with errors and warnings.",
        values: &["true", "false"],
    },
    Setting {
        key: "outline.problems.colors",
        title: "Outline · Problems: Colors",
        help: "Color the names of symbols with errors and warnings.",
        values: &["true", "false"],
    },
    Setting {
        key: "outline.problems.badges",
        title: "Outline · Problems: Badges",
        help: "Count the errors and warnings of each symbol.",
        values: &["true", "false"],
    },
    Setting {
        key: "problems.visibility",
        title: "Problems · Visibility",
        help: "Underline problems in editors and mark their symbols in the Outline view.",
        values: &["true", "false"],
    },
    Setting {
        key: "problems.defaultViewMode",
        title: "Problems · Default View Mode",
        help: "How the Problems view looks until you choose something else in it.",
        values: &["tree", "table"],
    },
    Setting {
        key: "problems.autoReveal",
        title: "Problems · Auto Reveal",
        help: "Scroll the Problems view to the file that you open.",
        values: &["true", "false"],
    },
    Setting {
        key: "problems.decorations.enabled",
        title: "Problems · Decorations: Enabled",
        help: "Show errors and warnings on files and folders. Nothing is shown while Problems: Visibility is off.",
        values: &["true", "false"],
    },
    Setting {
        key: "problems.sortOrder",
        title: "Problems · Sort Order",
        help: "Where F8 goes first in a file: to the worst problems or from top to bottom.",
        values: &["severity", "position"],
    },
    Setting {
        key: "problems.showCurrentInStatus",
        title: "Problems · Show Current In Status",
        help: "Show the problem at the cursor in the status bar.",
        values: &["false", "true"],
    },
    Setting {
        key: "output.smartScroll.enabled",
        title: "Output · Smart Scroll: Enabled",
        help: "Stop scrolling when you click a line above the last one, and go on when you click the last one.",
        values: &["true", "false"],
    },
    outline_kind!("outline.showFiles", "Files"),
    outline_kind!("outline.showModules", "Modules"),
    outline_kind!("outline.showNamespaces", "Namespaces"),
    outline_kind!("outline.showPackages", "Packages"),
    outline_kind!("outline.showClasses", "Classes"),
    outline_kind!("outline.showMethods", "Methods"),
    outline_kind!("outline.showProperties", "Properties"),
    outline_kind!("outline.showFields", "Fields"),
    outline_kind!("outline.showConstructors", "Constructors"),
    outline_kind!("outline.showEnums", "Enums"),
    outline_kind!("outline.showInterfaces", "Interfaces"),
    outline_kind!("outline.showFunctions", "Functions"),
    outline_kind!("outline.showVariables", "Variables"),
    outline_kind!("outline.showConstants", "Constants"),
    outline_kind!("outline.showStrings", "Strings"),
    outline_kind!("outline.showNumbers", "Numbers"),
    outline_kind!("outline.showBooleans", "Booleans"),
    outline_kind!("outline.showArrays", "Arrays"),
    outline_kind!("outline.showObjects", "Objects"),
    outline_kind!("outline.showKeys", "Keys"),
    outline_kind!("outline.showNull", "Null"),
    outline_kind!("outline.showEnumMembers", "Enum Members"),
    outline_kind!("outline.showStructs", "Structs"),
    outline_kind!("outline.showEvents", "Events"),
    outline_kind!("outline.showOperators", "Operators"),
    outline_kind!("outline.showTypeParameters", "Type Parameters"),
    Setting {
        key: "breadcrumbs.enabled",
        title: "Breadcrumbs · Enabled",
        help: "Show the folders of a file and the symbols around the cursor above the editor.",
        values: &["true", "false"],
    },
    Setting {
        key: "breadcrumbs.filePath",
        title: "Breadcrumbs · File Path",
        help: "Show the folders and the file, only the file, or neither.",
        values: &["on", "last", "off"],
    },
    Setting {
        key: "breadcrumbs.symbolPath",
        title: "Breadcrumbs · Symbol Path",
        help: "Show all symbols around the cursor, only the innermost one, or none.",
        values: &["on", "last", "off"],
    },
    Setting {
        key: "breadcrumbs.symbolSortOrder",
        title: "Breadcrumbs · Symbol Sort Order",
        help: "Sort the list of symbols by their place in the file, by name or by kind.",
        values: &["position", "name", "type"],
    },
    Setting {
        key: "breadcrumbs.icons",
        title: "Breadcrumbs · Icons",
        help: "Show icons in front of files and symbols.",
        values: &["true", "false"],
    },
    Setting {
        key: "breadcrumbs.showInUntitledFiles",
        title: "Breadcrumbs · Show In Untitled Files",
        help: "Show the symbols around the cursor in new files that you have not saved too.",
        values: &["false", "true"],
    },
    Setting {
        key: "breadcrumbs.showEditorType",
        title: "Breadcrumbs · Show Editor Type",
        help: "Show the name of the editor beside the breadcrumbs if a file has several. Click it to use another one.",
        values: &["true", "false"],
    },
    crumb_kind!("breadcrumbs.showFiles", "Files"),
    crumb_kind!("breadcrumbs.showModules", "Modules"),
    crumb_kind!("breadcrumbs.showNamespaces", "Namespaces"),
    crumb_kind!("breadcrumbs.showPackages", "Packages"),
    crumb_kind!("breadcrumbs.showClasses", "Classes"),
    crumb_kind!("breadcrumbs.showMethods", "Methods"),
    crumb_kind!("breadcrumbs.showProperties", "Properties"),
    crumb_kind!("breadcrumbs.showFields", "Fields"),
    crumb_kind!("breadcrumbs.showConstructors", "Constructors"),
    crumb_kind!("breadcrumbs.showEnums", "Enums"),
    crumb_kind!("breadcrumbs.showInterfaces", "Interfaces"),
    crumb_kind!("breadcrumbs.showFunctions", "Functions"),
    crumb_kind!("breadcrumbs.showVariables", "Variables"),
    crumb_kind!("breadcrumbs.showConstants", "Constants"),
    crumb_kind!("breadcrumbs.showStrings", "Strings"),
    crumb_kind!("breadcrumbs.showNumbers", "Numbers"),
    crumb_kind!("breadcrumbs.showBooleans", "Booleans"),
    crumb_kind!("breadcrumbs.showArrays", "Arrays"),
    crumb_kind!("breadcrumbs.showObjects", "Objects"),
    crumb_kind!("breadcrumbs.showKeys", "Keys"),
    crumb_kind!("breadcrumbs.showNull", "Null"),
    crumb_kind!("breadcrumbs.showEnumMembers", "Enum Members"),
    crumb_kind!("breadcrumbs.showStructs", "Structs"),
    crumb_kind!("breadcrumbs.showEvents", "Events"),
    crumb_kind!("breadcrumbs.showOperators", "Operators"),
    crumb_kind!("breadcrumbs.showTypeParameters", "Type Parameters"),
    Setting {
        key: "terminal.explorerKind",
        title: "Terminal · Explorer Kind",
        help: "Offer the integrated terminal, an external one or both in the Explorer menu.",
        values: &["integrated", "external", "both"],
    },
    Setting {
        key: "search.mode",
        title: "Search · Mode",
        help: "Where Find in Files and Find in Folder open: the Search view, the last Search Editor or a new one.",
        values: &["view", "reuseEditor", "newEditor"],
    },
    Setting {
        key: "search.searchOnType",
        title: "Search · Search on Type",
        help: "Search while you type. Otherwise a search starts with Enter.",
        values: &["true", "false"],
    },
    Setting {
        key: "search.searchOnTypeDebouncePeriod",
        title: "Search · Search on Type Delay",
        help: "Milliseconds between the last typed character and the search.",
        values: &["300", "0", "100", "1000"],
    },
    Setting {
        key: "search.smartCase",
        title: "Search · Smart Case",
        help: "Match the case when the search text has a capital letter.",
        values: &["false", "true"],
    },
    Setting {
        key: "search.maxResults",
        title: "Search · Maximum Results",
        help: "How many matches a search shows. Null in the settings file removes the limit.",
        values: &["20000", "1000", "5000", "100000"],
    },
    Setting {
        key: "search.sortOrder",
        title: "Search · Sort Order",
        help: "Sort files by folder and name, name only, type, time of the last change or number of matches.",
        values: &[
            "default",
            "fileNames",
            "type",
            "modified",
            "countDescending",
            "countAscending",
        ],
    },
    Setting {
        key: "search.defaultViewMode",
        title: "Search · Default View Mode",
        help: "Show results as a list of files or as a tree of folders.",
        values: &["list", "tree"],
    },
    Setting {
        key: "search.collapseResults",
        title: "Search · Collapse Results",
        help: "Which files start closed. Auto closes files with more than ten matches.",
        values: &["alwaysExpand", "auto", "alwaysCollapse"],
    },
    Setting {
        key: "search.showLineNumbers",
        title: "Search · Show Line Numbers",
        help: "Show the line of each match.",
        values: &["false", "true"],
    },
    Setting {
        key: "search.useReplacePreview",
        title: "Search · Use Replace Preview",
        help: "Compare a file with its replaced text when you open or replace a match.",
        values: &["true", "false"],
    },
    Setting {
        key: "search.actionsPosition",
        title: "Search · Actions Position",
        help: "Keep the buttons of a result on the right, or put them behind its text in a wide view.",
        values: &["right", "auto"],
    },
    Setting {
        key: "search.decorations.colors",
        title: "Search · Decorations: Colors",
        help: "Color files in the results by their status.",
        values: &["true", "false"],
    },
    Setting {
        key: "search.decorations.badges",
        title: "Search · Decorations: Badges",
        help: "Show status letters next to files in the results.",
        values: &["true", "false"],
    },
    Setting {
        key: "search.seedWithNearestWord",
        title: "Search · Seed with Nearest Word",
        help: "Search for the word at the cursor when nothing is selected.",
        values: &["false", "true"],
    },
    Setting {
        key: "search.seedOnFocus",
        title: "Search · Seed on Focus",
        help: "Search for the selected text whenever the Search view opens.",
        values: &["false", "true"],
    },
    Setting {
        key: "search.searchEditor.singleClickBehaviour",
        title: "Search · Search Editor: Single Click Behaviour",
        help: "A click on a result or a file name puts the cursor there. It can also show the file below the line.",
        values: &["default", "peekDefinition"],
    },
    Setting {
        key: "search.searchEditor.doubleClickBehaviour",
        title: "Search · Search Editor: Double Click Behaviour",
        help: "A double-click on a result opens it, opens it to the side or only selects it.",
        values: &["goToLocation", "openLocationToSide", "selectWord"],
    },
    Setting {
        key: "search.searchEditor.focusResultsOnSearch",
        title: "Search · Search Editor: Focus Results on Search",
        help: "Go to the first result when a search in a Search Editor ends.",
        values: &["false", "true"],
    },
    Setting {
        key: "search.searchEditor.reusePriorSearchConfiguration",
        title: "Search · Search Editor: Reuse Prior Search Configuration",
        help: "Start a new Search Editor with the files, options and flags of the last search in one.",
        values: &["false", "true"],
    },
    Setting {
        key: "search.searchEditor.defaultNumberOfContextLines",
        title: "Search · Search Editor: Default Number of Context Lines",
        help: "Lines around each result in a new Search Editor. Null in the settings file repeats the last number together with the setting above.",
        values: &["1", "0", "2", "5"],
    },
    Setting {
        key: "search.ripgrep.maxThreads",
        title: "Search · Maximum Threads",
        help: "How many threads search files. Zero chooses a number for this computer.",
        values: &["0", "1", "2", "4", "8"],
    },
    #[cfg(not(windows))]
    Setting {
        key: "application.shellEnvironmentResolutionTimeout",
        title: "Application · Shell Environment Resolution Timeout",
        help: "How many seconds extensions wait for the variables of your shell, if you did not start Code GPUI from a terminal. From 1 to 120.",
        values: &["10", "1", "30", "60", "120"],
    },
    #[cfg(target_os = "macos")]
    Setting {
        key: "search.globalFindClipboard",
        title: "Search · Global Find Clipboard",
        help: "Share the search text with other apps through the find clipboard.",
        values: &["false", "true"],
    },
    Setting {
        key: "search.useIgnoreFiles",
        title: "Search · Use Ignore Files",
        help: "Apply .gitignore, .ignore and .rgignore rules in search and Quick Open.",
        values: &["true", "false"],
    },
    Setting {
        key: "search.experimental.useIgnoreFilesInFindFiles",
        title: "Search · Experimental · Use Ignore Files in Find Files",
        help: "Leave out files that your ignore files name when an extension looks for files by their name. Without this, extensions find them too.",
        values: &["false", "true"],
    },
    Setting {
        key: "search.experimental.closedNotebookRichContentResults",
        title: "Search · Experimental · Closed Notebook Rich Content Results",
        help: "Show the cells of notebooks that are not open, instead of the lines of their files. A search then takes longer.",
        values: &["false", "true"],
    },
    Setting {
        key: "search.useParentIgnoreFiles",
        title: "Search · Use Parent Ignore Files",
        help: "Use ignore files in parent directories when Use Ignore Files is enabled.",
        values: &["false", "true"],
    },
    Setting {
        key: "search.useGlobalIgnoreFiles",
        title: "Search · Use Global Ignore Files",
        help: "Apply global Git ignore rules when Use Ignore Files is enabled.",
        values: &["false", "true"],
    },
    Setting {
        key: "files.encoding",
        title: "Files · Encoding",
        help: "Default encoding for new local text files and files without a Unicode byte order mark.",
        values: document::TextEncoding::IDS,
    },
    Setting {
        key: "files.eol",
        title: "Files · End of Line",
        help: "Default line ending for new files and files without a line break.",
        values: &["auto", "\n", "\r\n"],
    },
    Setting {
        key: "workbench.editor.focusRecentEditorAfterClose",
        title: "Workbench · Focus Recent Editor After Close",
        help: "Return to the most recently used editor in the group. Turn off to select the adjacent tab.",
        values: &["true", "false"],
    },
    Setting {
        key: "workbench.editor.closeEmptyGroups",
        title: "Workbench · Close Empty Groups",
        help: "Close an editor group when its last editor is closed or moved.",
        values: &["true", "false"],
    },
    Setting {
        key: "workbench.editor.openSideBySideDirection",
        title: "Workbench · Open Side By Side Direction",
        help: "Choose where to open editors beside the active group.",
        values: &["right", "down"],
    },
    Setting {
        key: panel_position::SETTING,
        title: "Workbench · Panel Default Location",
        help: "Dock the panel here until you move it. Reset Panel Position and Size restores this location.",
        values: &["bottom", "left", "right", "top"],
    },
    Setting {
        key: "workbench.editor.openPositioning",
        title: "Workbench · Open Positioning",
        help: "Open new tabs beside the active editor or at either end of the group.",
        values: &["right", "left", "first", "last"],
    },
    Setting {
        key: "workbench.editor.enablePreview",
        title: "Workbench · Enable Preview",
        help: "Reuse a preview tab when you single-click a file in Explorer or Search.",
        values: &["true", "false"],
    },
    Setting {
        key: "workbench.editor.enablePreviewFromQuickOpen",
        title: "Workbench · Preview From Quick Open",
        help: "Open Quick Open results in a preview tab when previews are enabled.",
        values: &["false", "true"],
    },
    Setting {
        key: "search.quickOpen.includeHistory",
        title: "Search · Quick Open Include History",
        help: "Put files that you opened recently above the other files that Quick Open finds.",
        values: &["true", "false"],
    },
    Setting {
        key: "search.quickOpen.includeSymbols",
        title: "Search · Quick Open Include Symbols",
        help: "Also find symbols of the workspace while you look for a file.",
        values: &["false", "true"],
    },
    Setting {
        key: "search.quickOpen.history.filterSortOrder",
        title: "Search · Quick Open History Sort Order",
        help: "Sort recent files by how well they match or by when you used them.",
        values: &["default", "recency"],
    },
    Setting {
        key: "search.quickAccess.preserveInput",
        title: "Search · Quick Search Preserve Input",
        help: "Start Quick Search with the text that you used last.",
        values: &["false", "true"],
    },
    Setting {
        key: "workbench.quickOpen.closeOnFocusLost",
        title: "Workbench · Quick Open Close On Focus Lost",
        help: "Close Quick Open when you click somewhere else.",
        values: &["true", "false"],
    },
    Setting {
        key: "workbench.quickOpen.preserveInput",
        title: "Workbench · Quick Open Preserve Input",
        help: "Start Quick Open with the text that you used last.",
        values: &["false", "true"],
    },
    Setting {
        key: "extensions.ignoreRecommendations",
        title: "Extensions · Ignore Recommendations",
        help: "Do not ask about the extensions that a workspace recommends.",
        values: &["false", "true"],
    },
    Setting {
        key: "extensions.supportNodeGlobalNavigator",
        title: "Extensions · Support Node Global Navigator",
        help: "Let extensions see the global navigator object of Node.js. Some take it for the sign of a browser. This applies after the extension host restarts.",
        values: &["false", "true"],
    },
    Setting {
        key: "extensions.webWorker",
        title: "Extensions · Web Worker",
        help: "Run extensions for the web apart from the others: when there is one (auto), always (true) or not at all (false). This applies after the extension host restarts.",
        values: &["auto", "true", "false"],
    },
    Setting {
        key: "extensions.supportVirtualWorkspaces",
        title: "Extensions · Support Virtual Workspaces",
        help: "Say yourself whether an extension works without files on a disk, for example { \"publisher.name\": false }. The search @workspaceUnsupported:virtual lists those that don't.",
        values: &[],
    },
    Setting {
        key: "extensions.experimental.deferredStartupFinishedActivation",
        title: "Extensions · Deferred Startup Finished Activation",
        help: "Start extensions that wait for the end of the startup one after another, with pauses, instead of all at once.",
        values: &["false", "true"],
    },
    Setting {
        key: "extensions.autoCheckUpdates",
        title: "Extensions · Auto Check Updates",
        help: "Send the IDs of installed extensions to Open VSX when a window opens and every 12 hours, and mark those that have an update. Nothing is downloaded, unless you also turn on Auto Update.",
        values: &["false", "true"],
    },
    Setting {
        key: "extensions.autoUpdate",
        title: "Extensions · Auto Update",
        help: "After a check for updates, download the signed updates of enabled extensions from Open VSX. They run after you restart the extensions. While this is off, only the extensions that you choose update themselves.",
        values: &["off", "on"],
    },
    Setting {
        key: "extensions.autoUpdateDelay",
        title: "Extensions · Auto Update Delay",
        help: "Hours that a new version has to be on Open VSX before an extension updates itself.",
        values: &["12", "0", "24", "72", "168"],
    },
    Setting {
        key: "extensions.closeExtensionDetailsOnViewChange",
        title: "Extensions · Close Extension Details On View Change",
        help: "Close the pages of extensions when you go from the Extensions view to another view.",
        values: &["false", "true"],
    },
    Setting {
        key: "extensions.showRecommendationsOnlyOnDemand",
        title: "Extensions · Show Recommendations Only On Demand",
        help: "List recommended extensions only when you search for @recommended, and do not ask about them.",
        values: &["false", "true"],
    },
    Setting {
        key: modal::EXTENSIONS,
        title: "Extensions · Allow Open In Modal Editor",
        help: "Show the page of an extension above the editors.",
        values: &["false", "true"],
    },
    Setting {
        key: modal::SETTING,
        title: "Workbench · Use Modal",
        help: "Open settings, keyboard shortcuts and similar pages above the other editors, or all editors. Off opens them only beside the others.",
        values: &["some", "off", "all"],
    },
    Setting {
        key: settings::toc::BEHAVIOR,
        title: "Settings · Table of Contents While Searching",
        help: "Filter keeps the categories that have matching settings, and one of them can limit the results. Hide leaves only the list.",
        values: &["filter", "hide"],
    },
    Setting {
        key: "workbench.commandPalette.history",
        title: "Workbench · Command Palette History",
        help: "How many commands the palette remembers. 0 turns the history off.",
        values: &["50", "0", "10", "100", "500"],
    },
    Setting {
        key: "workbench.commandPalette.preserveInput",
        title: "Workbench · Command Palette Preserve Input",
        help: "Start the Command Palette with the text that you used last.",
        values: &["false", "true"],
    },
    Setting {
        key: "workbench.commandPalette.experimental.suggestCommands",
        title: "Workbench · Command Palette · Experimental · Suggest Commands",
        help: "List commands that many people need after the ones that you ran last.",
        values: &["false", "true"],
    },
    Setting {
        key: "workbench.editor.enablePreviewFromCodeNavigation",
        title: "Workbench · Preview From Code Navigation",
        help: "Go to Definition replaces a preview tab. Turn off to keep the tab you come from.",
        values: &["false", "true"],
    },
    Setting {
        key: "workbench.editor.revealIfOpen",
        title: "Workbench · Reveal If Open",
        help: "Show a file in the group that already has it. Turn off to open it in the active group as well.",
        values: &["false", "true"],
    },
    Setting {
        key: "workbench.editor.closeOnFileDelete",
        title: "Workbench · Close On File Delete",
        help: "Close a tab without unsaved changes when its file is deleted or moved by another program.",
        values: &["false", "true"],
    },
    Setting {
        key: "workbench.editor.showTabs",
        title: "Workbench · Show Tabs",
        help: "Show all tabs, only the active one, or no tab bar.",
        values: &["multiple", "single", "none"],
    },
    Setting {
        key: "workbench.editor.editorActionsLocation",
        title: "Workbench · Editor Actions Location",
        help: "Show the buttons for the active editor in the tab bar or in the title bar, or hide them.",
        values: &["default", "titleBar", "hidden"],
    },
    Setting {
        key: "workbench.editor.tabSizing",
        title: "Workbench · Tab Sizing",
        help: "Show whole names, let tabs shrink before the bar scrolls, or give tabs equal widths.",
        values: &["fit", "shrink", "fixed"],
    },
    Setting {
        key: "workbench.editor.tabSizingFixedMinWidth",
        title: "Workbench · Fixed Tab Minimum Width",
        help: "The smallest width of a tab when Tab Sizing is fixed.",
        values: &["50", "38", "80", "120"],
    },
    Setting {
        key: "workbench.editor.tabSizingFixedMaxWidth",
        title: "Workbench · Fixed Tab Maximum Width",
        help: "The largest width of a tab when Tab Sizing is fixed.",
        values: &["160", "120", "200", "240"],
    },
    Setting {
        key: "window.density.editorTabHeight",
        title: "Workbench · Tab Height",
        help: "Use standard or lower tabs.",
        values: &["default", "compact"],
    },
    Setting {
        key: "workbench.editor.pinnedTabSizing",
        title: "Workbench · Pinned Tab Sizing",
        help: "Show pinned tabs like others, as icons, or at one short width.",
        values: &["normal", "compact", "shrink"],
    },
    Setting {
        key: "workbench.editor.pinnedTabsOnSeparateRow",
        title: "Workbench · Pinned Tabs On Separate Row",
        help: "Show pinned tabs in a row above the others.",
        values: &["false", "true"],
    },
    Setting {
        key: "workbench.editor.preventPinnedEditorClose",
        title: "Workbench · Prevent Pinned Editor Close",
        help: "Keep pinned tabs open when you use the close shortcut or the middle mouse button.",
        values: &["keyboardAndMouse", "keyboard", "mouse", "never"],
    },
    Setting {
        key: "workbench.editor.wrapTabs",
        title: "Workbench · Wrap Tabs",
        help: "Continue tabs on another row instead of scrolling.",
        values: &["false", "true"],
    },
    Setting {
        key: "workbench.editor.newTabButton",
        title: "Workbench · New Tab Button",
        help: "Show a button after the last tab for a new file, a Markdown document or a page of the browser.",
        values: &["false", "true"],
    },
    Setting {
        key: "workbench.editor.scrollToSwitchTabs",
        title: "Workbench · Scroll To Switch Tabs",
        help: "Open tabs with the mouse wheel over the tab bar. Shift does the opposite of this setting.",
        values: &["false", "true"],
    },
    Setting {
        key: "workbench.editor.highlightModifiedTabs",
        title: "Workbench · Highlight Modified Tabs",
        help: "Draw a line above tabs with unsaved changes.",
        values: &["false", "true"],
    },
    Setting {
        key: "workbench.editor.labelFormat",
        title: "Workbench · Label Format",
        help: "Show the folder of same-named files only, or always the folder name, the relative or the full path.",
        values: &["default", "short", "medium", "long"],
    },
    Setting {
        key: "workbench.editor.untitled.labelFormat",
        title: "Workbench · Untitled Label Format",
        help: "Name untitled files after their first line, or number them.",
        values: &["content", "name"],
    },
    Setting {
        key: "workbench.editor.customLabels.enabled",
        title: "Workbench · Custom Labels",
        help: "Use the tab names from workbench.editor.customLabels.patterns in settings.json.",
        values: &["true", "false"],
    },
    Setting {
        key: "workbench.editor.showIcons",
        title: "Workbench · Show Icons",
        help: "Show file icons in tabs.",
        values: &["true", "false"],
    },
    Setting {
        key: "workbench.editor.showTabIndex",
        title: "Workbench · Show Tab Index",
        help: "Number the tabs of each group.",
        values: &["false", "true"],
    },
    Setting {
        key: "workbench.editor.tabActionLocation",
        title: "Workbench · Tab Action Location",
        help: "Put the close and unpin buttons on the right or left of tabs.",
        values: &["right", "left"],
    },
    Setting {
        key: "workbench.editor.tabActionCloseVisibility",
        title: "Workbench · Tab Close Button",
        help: "Show the close button. Without it, close a tab with the middle mouse button or the keyboard.",
        values: &["true", "false"],
    },
    Setting {
        key: "workbench.editor.tabActionUnpinVisibility",
        title: "Workbench · Tab Unpin Button",
        help: "Show the unpin button on pinned tabs.",
        values: &["true", "false"],
    },
    Setting {
        key: "workbench.editor.tabActionReserveSpace",
        title: "Workbench · Reserve Space For Tab Buttons",
        help: "Leave room for the close button in every tab. Turn off to make the other tabs narrower. The button then covers the end of the name while the pointer is on the tab.",
        values: &["true", "false"],
    },
    Setting {
        key: "workbench.editor.titleScrollbarSizing",
        title: "Workbench · Title Scrollbar Sizing",
        help: "How high the scroll bars of tabs and breadcrumbs are.",
        values: &["default", "large"],
    },
    Setting {
        key: "workbench.editor.titleScrollbarVisibility",
        title: "Workbench · Title Scrollbar Visibility",
        help: "Show the scroll bars of tabs and breadcrumbs while the pointer is there, always when something is hidden, or never.",
        values: &["auto", "visible", "hidden"],
    },
    Setting {
        key: "workbench.editor.decorations.badges",
        title: "Workbench · Decoration Badges In Tabs",
        help: "Show letters and numbers for changes and problems in tabs.",
        values: &["true", "false"],
    },
    Setting {
        key: "workbench.editor.decorations.colors",
        title: "Workbench · Decoration Colors In Tabs",
        help: "Color the names of tabs with changes and problems.",
        values: &["true", "false"],
    },
    Setting {
        key: "workbench.editor.alwaysShowEditorActions",
        title: "Workbench · Always Show Editor Actions",
        help: "Show the buttons beside the tabs also in groups without the keyboard.",
        values: &["false", "true"],
    },
    Setting {
        key: "workbench.editor.doubleClickTabToToggleEditorGroupSizes",
        title: "Workbench · Double Click Tab",
        help: "Double-click a tab to enlarge its group, to maximize it, or neither.",
        values: &["expand", "maximize", "off"],
    },
    Setting {
        key: "workbench.editor.splitOnDragAndDrop",
        title: "Workbench · Split On Drag And Drop",
        help: "Split a group when a tab or file is dropped near its edge. Hold Alt, or Shift on macOS, for the opposite.",
        values: &["true", "false"],
    },
    Setting {
        key: "workbench.editor.dragToOpenWindow",
        title: "Workbench · Drag To Open Window",
        help: "Drop a tab outside the window to open its file in a window there. Hold Alt, or Option on macOS, for the opposite.",
        values: &["true", "false"],
    },
    Setting {
        key: "workbench.editor.splitSizing",
        title: "Workbench · Split Sizing",
        help: "When a group is split or closed, auto keeps equal groups equal and otherwise divides only the space of one. Distribute always makes all equal, and split never does.",
        values: &["auto", "distribute", "split"],
    },
    Setting {
        key: "workbench.editor.restoreViewState",
        title: "Workbench · Restore View State",
        help: "Open a file again where it was scrolled to when its tab closed, with the same selection and folds. Each group remembers its own place.",
        values: &["true", "false"],
    },
    Setting {
        key: "workbench.editor.sharedViewState",
        title: "Workbench · Shared View State",
        help: "Open a file where another group left it, if this group hasn't shown it yet.",
        values: &["false", "true"],
    },
    Setting {
        key: "workbench.editor.restoreEditors",
        title: "Workbench · Restore Editors",
        help: "Open the editors of the last session at the start. Turn off to bring back only those with unsaved changes.",
        values: &["true", "false"],
    },
    Setting {
        key: halves::DIRECTION,
        title: "Workbench · Split In Group Layout",
        help: "Put the halves of an editor that is split in its group beside each other, or one above the other.",
        values: &["horizontal", "vertical"],
    },
    Setting {
        key: "workbench.editor.navigationScope",
        title: "Workbench · Navigation Scope",
        help: "Go Back and Go Forward cover every editor, the active group or only the active editor.",
        values: &["default", "editorGroup", "editor"],
    },
    Setting {
        key: "workbench.editor.mouseBackForwardToNavigate",
        title: "Workbench · Mouse Back And Forward",
        help: "Go back and forward with the side buttons of the mouse.",
        values: &["true", "false"],
    },
    Setting {
        key: "workbench.editor.swipeToNavigate",
        title: "Workbench · Swipe To Navigate",
        help: "On macOS, go to the editor before with a swipe to the left and back with one to the right, with three fingers. Otherwise a swipe goes back and forward between places, like the side buttons of a mouse. In the settings of the trackpad, pages must change with a swipe of two or three fingers.",
        values: &["false", "true"],
    },
    Setting {
        key: "window.restoreWindows",
        title: "Window · Restore Windows",
        help: "Open these windows again at the next start: all of them, only those with a folder, only the last one, or none. Preserve does so even when the start names a file or folder. User settings only.",
        values: &["all", "folders", "one", "none", "preserve"],
    },
    #[cfg(target_os = "macos")]
    Setting {
        key: "window.nativeTabs",
        title: "Window · Native Tabs",
        help: "Let windows be tabs of one window, with the title bar of macOS. This counts from the next start.",
        values: &["false", "true"],
    },
    #[cfg(target_os = "macos")]
    Setting {
        key: "window.nativeFullScreen",
        title: "Window · Native Full Screen",
        help: "Give a window in full screen a space of its own. Turn this off to fill the screen in the space where the window is.",
        values: &["true", "false"],
    },
    #[cfg(target_os = "macos")]
    Setting {
        key: "window.clickThroughInactive",
        title: "Window · Click Through Inactive",
        help: "Let a click in a window behind others also press what is under the pointer. Turn this off to only bring the window to the front.",
        values: &["true", "false"],
    },
    Setting {
        key: "window.restoreFullscreen",
        title: "Window · Restore Full Screen",
        help: "Return a window to full screen if it was closed that way. User settings only.",
        values: &["false", "true"],
    },
    Setting {
        key: "window.newWindowDimensions",
        title: "Window · New Window Size",
        help: "Open a new window in the center, with the size of the last one, a little beside it, or filling the screen. User settings only.",
        values: &["default", "inherit", "offset", "maximized", "fullscreen"],
    },
    Setting {
        key: "window.openFoldersInNewWindow",
        title: "Window · Open Folders In New Window",
        help: "Open a folder you pick in this window, or always in a new one. User settings only.",
        values: &["default", "on", "off"],
    },
    Setting {
        key: "window.openFilesInNewWindow",
        title: "Window · Open Files In New Window",
        help: "Open files from dialogs and the command line in a new window. Off uses a window that is open: the one whose folder has the file, or the last one. By default, files from the command line get a new window. On macOS that is so for files from Finder and the Dock instead. User settings only.",
        values: &["off", "default", "on"],
    },
    Setting {
        key: "window.confirmBeforeClose",
        title: "Window · Confirm Before Close",
        help: "Ask before a window closes: always, only after a shortcut, or never. User settings only.",
        values: &["never", "keyboardOnly", "always"],
    },
    Setting {
        key: "window.closeWhenEmpty",
        title: "Window · Close When Empty",
        help: "Closing the last editor also closes a window without a folder. User settings only.",
        values: &["false", "true"],
    },
    Setting {
        key: "window.confirmSaveUntitledWorkspace",
        title: "Window · Confirm Save Untitled Workspace",
        help: "Ask whether to save a group of folders as a workspace file before its window shows something else or closes. Otherwise the group is forgotten.",
        values: &["true", "false"],
    },
    Setting {
        key: "window.openWithoutArgumentsInNewWindow",
        title: "Window · Open Without Arguments In New Window",
        help: "Starting the app again without a file or folder opens another empty window. With off, the window you used last comes to the front. User settings only.",
        values: if cfg!(target_os = "macos") {
            &["off", "on"]
        } else {
            &["on", "off"]
        },
    },
    Setting {
        key: "window.doubleClickIconToClose",
        title: "Window · Double Click Icon To Close",
        help: "Two clicks on the icon in the title bar close the window. You can no longer drag the window by its icon. User settings only. Not on macOS.",
        values: &["false", "true"],
    },
    Setting {
        key: crate::workbench::app_links::SETTING,
        title: "Security · Prompt For Local File Protocol Handling",
        help: "Ask before a link of a browser or another program, such as `code-gpui://file/…`, opens a file, a folder or a workspace. User settings only.",
        values: &["true", "false"],
    },
    Setting {
        key: crate::workbench::app_links::THERE,
        title: "Security · Prompt For Remote File Protocol Handling",
        help: "Ask before a link of a browser or another program, such as `code-gpui://vscode-remote/…`, opens a file or a folder of another computer. User settings only.",
        values: &["true", "false"],
    },
    Setting {
        key: "security.workspace.trust.emptyWindow",
        title: "Workspace Trust · Windows Without A Folder",
        help: "Trust windows without a folder, so extensions and tasks can run there. User settings only.",
        values: &["true", "false"],
    },
    Setting {
        key: metered::SETTING,
        title: "Network · Metered Connection",
        help: "Whether the connection costs by volume: as the system says, always or never. While it does, Code GPUI and its extensions don't look for updates or load them by themselves, and Git doesn't fetch by itself. Only Windows can tell, so `auto` means never on macOS and Linux. User settings only.",
        values: &["auto", "on", "off"],
    },
    Setting {
        key: crate::workbench::parts::banner::SETTING,
        title: "Workspace Trust · Banner",
        help: "Show a bar below the title of a window in Restricted Mode until you close it, again whenever the folder opens, or never. User settings only.",
        values: &["untilDismissed", "always", "never"],
    },
    Setting {
        key: "security.workspace.trust.startupPrompt",
        title: "Workspace Trust · Startup Prompt",
        help: "Ask whether you trust a folder until you have answered once, whenever a folder in Restricted Mode opens, or never. User settings only.",
        values: &["once", "always", "never"],
    },
    Setting {
        key: "window.menuBarVisibility",
        title: "Window · Menu Bar",
        help: "Show the menu bar outside full screen, always, only after Alt, never, or as a button in the activity bar. macOS keeps it at the top of the screen.",
        values: &["classic", "visible", "toggle", "hidden", "compact"],
    },
    Setting {
        key: "window.enableMenuBarMnemonics",
        title: "Window · Menu Letters",
        help: "Open a menu with Alt and its first letter.",
        values: &["true", "false"],
    },
    Setting {
        key: "window.customMenuBarAltFocus",
        title: "Window · Alt Selects The Menu Bar",
        help: "Select the menu bar by pressing Alt alone.",
        values: &["true", "false"],
    },
    Setting {
        key: "terminal.integrated.allowMnemonics",
        title: "Terminal · Menu Letters",
        help: "Open menus with Alt and a letter while a terminal has the focus.",
        values: &["false", "true"],
    },
    Setting {
        key: "window.zoomPerWindow",
        title: "Window · Zoom Per Window",
        help: "Zoom In and Zoom Out change one window. Turn this off to change every window.",
        values: &["true", "false"],
    },
    Setting {
        key: "window.commandCenter",
        title: "Window · Command Center",
        help: "Show the command box in the title bar. The window title takes its place.",
        values: &["true", "false"],
    },
    Setting {
        key: "workbench.list.defaultFindMode",
        title: "Workbench · List: Default Find Mode",
        help: "Mark matches between the other files of Explorer, or show nothing else.",
        values: &["highlight", "filter"],
    },
    Setting {
        key: "workbench.list.defaultFindMatchType",
        title: "Workbench · List: Default Find Match Type",
        help: "Let the letters of a search be spread out over a name, or keep them together.",
        values: &["fuzzy", "contiguous"],
    },
    Setting {
        key: "workbench.list.typeNavigationMode",
        title: "Workbench · List: Type Navigation Mode",
        help: "Go to a row by typing its name, always or only after the command List: Trigger Type Navigation.",
        values: &["automatic", "trigger"],
    },
    Setting {
        key: "workbench.list.openMode",
        title: "Workbench · List: Open Mode",
        help: "Open the row that you click in a list, or wait for a double click. Source Control always opens it.",
        values: &["singleClick", "doubleClick"],
    },
    Setting {
        key: "workbench.list.multiSelectModifier",
        title: "Workbench · List: Multi Select Modifier",
        help: "The key that adds a row to the selection when you click it: Ctrl, which is Cmd on macOS, or Alt. The other one opens a file to the side.",
        values: &["ctrlCmd", "alt"],
    },
    Setting {
        key: "workbench.tree.expandMode",
        title: "Workbench · Tree: Expand Mode",
        help: "Open a folder with a click on its name, or with a double click. The arrow in front of the name always needs one click.",
        values: &["singleClick", "doubleClick"],
    },
    Setting {
        key: "workbench.tree.enableStickyScroll",
        title: "Workbench · Tree: Enable Sticky Scroll",
        help: "Keep the folders around the first visible row at the top of a tree.",
        values: &["true", "false"],
    },
    Setting {
        key: "workbench.tree.stickyScrollMaxItemCount",
        title: "Workbench · Tree: Sticky Scroll Max Item Count",
        help: "The most rows that stay at the top of a tree. They never cover more than 40 % of it. Use settings.json for other values.",
        values: &["7", "1", "2", "3", "4", "5", "10"],
    },
    Setting {
        key: "workbench.list.horizontalScrolling",
        title: "Workbench · List: Horizontal Scrolling",
        help: "Scroll to the side in lists with long rows. Large lists get slower with it.",
        values: &["false", "true"],
    },
    Setting {
        key: "workbench.list.scrollByPage",
        title: "Workbench · List: Scroll By Page",
        help: "Let a click in the scroll bar of a list go one page on, and not to the place of the click.",
        values: &["false", "true"],
    },
    Setting {
        key: "workbench.view.alwaysShowHeaderActions",
        title: "Workbench · View: Always Show Header Actions",
        help: "Show the buttons of a view even while it is not in use.",
        values: &["false", "true"],
    },
    Setting {
        key: "workbench.view.showQuietly",
        title: "Workbench · View: Show Quietly",
        help: "When an extension shows a hidden view, put a button in the status bar instead. This works for Output: {\"workbench.panel.output\": true}.",
        values: &[],
    },
    Setting {
        key: "workbench.navigationControl.enabled",
        title: "Workbench · Navigation Buttons",
        help: "Show Go Back and Go Forward in the title bar.",
        values: &["true", "false"],
    },
    Setting {
        key: "workbench.layoutControl.enabled",
        title: "Workbench · Layout Buttons",
        help: "Show the layout buttons in the title bar.",
        values: &["true", "false"],
    },
    Setting {
        key: "workbench.layoutControl.type",
        title: "Workbench · Layout Buttons: Type",
        help: "Have a button for each part of the window and one for Customize Layout, only the first ones, or one button with a menu.",
        values: &["both", "toggles", "menu"],
    },
    Setting {
        key: "workbench.sideBar.location",
        title: "Workbench · Side Bar: Location",
        help: "The edge of the window that the primary side bar and the activity bar are at. The secondary side bar is at the other one.",
        values: &["left", "right"],
    },
    Setting {
        key: "workbench.statusBar.visible",
        title: "Workbench · Status Bar: Visible",
        help: "Show the status bar at the bottom of the window.",
        values: &["true", "false"],
    },
    Setting {
        key: "workbench.activityBar.location",
        title: "Workbench · Activity Bar: Location",
        help: "Show the icons of the views beside the side bar, at the top or at the bottom of both side bars, or not at all.",
        values: &["default", "top", "bottom", "hidden"],
    },
    Setting {
        key: "workbench.activityBar.compact",
        title: "Workbench · Activity Bar: Compact",
        help: "Use small icons and a narrow activity bar beside the side bar.",
        values: &["false", "true"],
    },
    Setting {
        key: "workbench.activityBar.autoHide",
        title: "Workbench · Activity Bar: Auto Hide",
        help: "Hide the icons in a side bar with a single view. In the secondary side bar this also goes for the names of the views.",
        values: &["false", "true"],
    },
    Setting {
        key: "workbench.activityBar.iconClickBehavior",
        title: "Workbench · Activity Bar: Icon Click Behavior",
        help: "What a click on the icon of the view that is shown does: close the side bar, or go to the view.",
        values: &["toggle", "focus"],
    },
    Setting {
        key: "workbench.panel.opensMaximized",
        title: "Workbench · Panel: Opens Maximized",
        help: "Open the panel as it was before you closed it, always over the room of the editors, or never.",
        values: &["preserve", "always", "never"],
    },
    Setting {
        key: "workbench.panel.showLabels",
        title: "Workbench · Panel: Show Labels",
        help: "Show the names of the views in the header of the panel. Turn this off to see icons.",
        values: &["true", "false"],
    },
    Setting {
        key: "workbench.secondarySideBar.showLabels",
        title: "Workbench · Secondary Side Bar: Show Labels",
        help: "Show the names of the views at the top of the secondary side bar. Turn this off to see icons. With the activity bar at the top or at the bottom, there are always icons.",
        values: &["true", "false"],
    },
    Setting {
        key: "workbench.namedLayouts.enabled",
        title: "Workbench · Named Layouts: Enabled",
        help: "Save the layout of a window under a name, and switch between such layouts. A layout has the side bars, the panel, the editor groups and which views are hidden. It keeps the changes that you make while it is active.",
        values: &["false", "true"],
    },
    Setting {
        key: "workbench.secondarySideBar.defaultVisibility",
        title: "Workbench · Secondary Side Bar: Default Visibility",
        help: "Whether the secondary side bar is open in windows that you use for the first time, if an extension has a view for it. The bar can also take the room of the editors.",
        values: &[
            "visibleInWorkspace",
            "visible",
            "maximizedInWorkspace",
            "maximized",
            "hidden",
        ],
    },
    Setting {
        key: "workbench.secondarySideBar.forceMaximized",
        title: "Workbench · Secondary Side Bar: Force Maximized",
        help: "Give the secondary side bar the room of the editors when a window starts and when no editor is open.",
        values: &["false", "true"],
    },
    Setting {
        key: "workbench.notifications.position",
        title: "Workbench · Notifications: Position",
        help: "The corner of the window that messages appear in.",
        values: &["bottom-right", "bottom-left", "top-right"],
    },
    Setting {
        key: "workbench.notifications.showInTitleBar",
        title: "Workbench · Notifications: Show in Title Bar",
        help: "Show the bell in the title bar while messages appear at the top right.",
        values: &["true", "false"],
    },
    Setting {
        key: "workbench.startupEditor",
        title: "Workbench · Startup Editor",
        help: "What a new window shows if no editor comes back: the start page, the README of the folder, a new file or the start page in a window without a folder, a terminal, or nothing.",
        values: &[
            "welcomePage",
            "readme",
            "newUntitledFile",
            "welcomePageInEmptyWorkbench",
            "terminal",
            "none",
        ],
    },
    Setting {
        key: "workbench.welcomePage.walkthroughs.openOnInstall",
        title: "Workbench · Welcome Page: Open Walkthroughs on Install",
        help: "Open the walkthrough of an extension after you install it.",
        values: &["true", "false"],
    },
    Setting {
        key: "workbench.tips.enabled",
        title: "Workbench · Tips",
        help: "Show some keyboard shortcuts while no editor is open.",
        values: &["true", "false"],
    },
    Setting {
        key: "workbench.browser.openLocalhostLinks",
        title: "Workbench · Browser: Open Localhost Links",
        help: "Open links to a server on this computer in a tab of the editor instead of your browser.",
        values: &["false", "true"],
    },
    Setting {
        key: "workbench.browser.showInTitleBar",
        title: "Workbench · Browser: Show In Title Bar",
        help: "Show the button for browser tabs in the title bar always, never, or while a browser tab is open.",
        values: &["whenOpen", "true", "false"],
    },
    Setting {
        key: "workbench.browser.searchEngine",
        title: "Workbench · Browser: Search Engine",
        help: "The search engine that the address bar of a browser tab offers for the text you type. With none it only opens addresses.",
        values: &["bing", "google", "yahoo", "duckduckgo", "none"],
    },
    Setting {
        key: "workbench.browser.maxHistoryEntries",
        title: "Workbench · Browser: Max History Entries",
        help: "How many visited pages browser tabs remember on this computer, up to 10,000. With 0 they remember none.",
        values: &["200", "0", "1000", "10000"],
    },
    Setting {
        key: "workbench.browser.newTabPlacement",
        title: "Workbench · Browser: New Tab Placement",
        help: "Open new browser tabs in the active editor group, in a group to the side, or in a window of their own. The group or window is locked, so other editors open elsewhere.",
        values: &["activeGroup", "sideGroup", "window"],
    },
    Setting {
        key: "workbench.browser.pageZoom",
        title: "Workbench · Browser: Page Zoom",
        help: "The size of pages in browser tabs: the zoom of the window, or a percentage. Sites that you zoomed keep their own size.",
        values: &[
            "Match Window",
            "25%",
            "33%",
            "50%",
            "67%",
            "75%",
            "80%",
            "90%",
            "100%",
            "110%",
            "125%",
            "150%",
            "175%",
            "200%",
            "250%",
            "300%",
            "400%",
            "500%",
        ],
    },
    Setting {
        key: "workbench.browser.dataStorage",
        title: "Workbench · Browser: Data Storage",
        help: "Where new browser tabs keep cookies and what else sites store: in one place for all folders, in one for each folder, or only until the tab closes. In a folder that you do not trust it is always the last.",
        values: &["default", "global", "workspace", "ephemeral"],
    },
    Setting {
        key: "workbench.browser.autoReloadOnFileChange",
        title: "Workbench · Browser: Auto Reload On File Change",
        help: "Load the page of a file again when the file changes.",
        values: &["true", "false"],
    },
    Setting {
        key: "workbench.reduceMotion",
        title: "Workbench · Reduce Motion",
        help: "Turn off smooth scrolling and the gliding cursor, and tell the pages of extensions to use fewer animations. With auto, the system decides.",
        values: &["auto", "on", "off"],
    },
    Setting {
        key: "window.customTitleBarVisibility",
        title: "Window · Title Bar",
        help: "When the title bar of the app is there: whenever it has something to show, only outside full screen, or never. It needs window.titleBarStyle native to be hidden outside full screen.",
        values: &["auto", "windowed", "never"],
    },
    Setting {
        key: "window.titleBarStyle",
        title: "Window · Title Bar Style",
        help: "Use the title bar of the app, or that of the system. It changes when the app starts the next time. User settings only.",
        values: &["custom", "native"],
    },
    #[cfg(not(target_os = "macos"))]
    Setting {
        key: "window.controlsStyle",
        title: "Window · Controls Style",
        help: "Let the system handle the buttons that minimize, enlarge and close a window, let the app do it, or hide them. User settings only.",
        values: &["native", "custom", "hidden"],
    },
    Setting {
        key: "window.menuStyle",
        title: "Window · Menu Style",
        help: "Who draws the menus of a right click: the system, the app, or the one who draws the title bar. Windows and Linux have native menus only with a native title bar. User settings only.",
        values: MENU_STYLES,
    },
    Setting {
        key: "window.dialogStyle",
        title: "Window · Dialog Style",
        help: "Ask questions in a dialog of the system or in one of the app. Dialogs for files are always those of the system. User settings only.",
        values: &["native", "custom"],
    },
    Setting {
        key: "workbench.editor.limit.enabled",
        title: "Workbench · Limit Editors",
        help: "Close the tabs you used longest ago when too many are open. Pinned and changed files stay.",
        values: &["false", "true"],
    },
    Setting {
        key: "workbench.editor.limit.value",
        title: "Workbench · Editor Limit",
        help: "How many tabs can be open when Limit Editors is on.",
        values: &["10", "5", "20", "50"],
    },
    Setting {
        key: "workbench.editor.limit.excludeDirty",
        title: "Workbench · Limit Excludes Changed Files",
        help: "Do not count files with unsaved changes.",
        values: &["false", "true"],
    },
    Setting {
        key: "workbench.editor.limit.perEditorGroup",
        title: "Workbench · Limit Per Group",
        help: "Count the tabs of each group separately.",
        values: &["false", "true"],
    },
    Setting {
        key: "comments.openPanel",
        title: "Comments · Open Panel",
        help: "The older form of “Open View”, which wins if both are set.",
        values: &[
            "openOnSessionStartWithComments",
            "openOnSessionStart",
            "neverOpen",
        ],
    },
    Setting {
        key: "comments.maxHeight",
        title: "Comments · Max Height",
        help: "Scroll long discussions in the editor. When off, all of their comments are visible.",
        values: &["true", "false"],
    },
    Setting {
        key: "comments.thread.experimental.style",
        title: "Comments · Thread: Style",
        help: "Where discussions are in the editor: between the lines, or floating in windows over the text that you can move and resize.",
        values: &["inline", "floating"],
    },
    Setting {
        key: "comments.thread.confirmOnCollapse",
        title: "Comments · Thread: Confirm On Collapse",
        help: "Ask before collapsing a discussion with text that was not sent.",
        values: &["whenHasUnsubmittedComments", "never"],
    },
    Setting {
        key: "zenMode.fullScreen",
        title: "Zen Mode · Full Screen",
        help: "Enter full screen with Zen Mode and leave it on exit if Zen Mode started it.",
        values: &["true", "false"],
    },
    Setting {
        key: "zenMode.centerLayout",
        title: "Zen Mode · Center Layout",
        help: "Center the editor area in Zen Mode.",
        values: &["true", "false"],
    },
    Setting {
        key: "zenMode.hideActivityBar",
        title: "Zen Mode · Hide Activity Bar",
        help: "Hide the activity bar while in Zen Mode.",
        values: &["true", "false"],
    },
    Setting {
        key: "zenMode.hideStatusBar",
        title: "Zen Mode · Hide Status Bar",
        help: "Hide the status bar while in Zen Mode.",
        values: &["true", "false"],
    },
    Setting {
        key: "zenMode.hideLineNumbers",
        title: "Zen Mode · Hide Line Numbers",
        help: "Hide line numbers without changing the file’s editor options.",
        values: &["true", "false"],
    },
    Setting {
        key: "zenMode.showTabs",
        title: "Zen Mode · Show Tabs",
        help: "Show all tabs, one active tab per group, or no tabs in Zen Mode.",
        values: &["multiple", "single", "none"],
    },
    Setting {
        key: "zenMode.silentNotifications",
        title: "Zen Mode · Silent Notifications",
        help: "Only show errors and prompts while in Zen Mode. Other messages remain in Output.",
        values: &["true", "false"],
    },
    Setting {
        key: "zenMode.restore",
        title: "Zen Mode · Restore",
        help: "Return to Zen Mode when reopening a workspace closed in Zen Mode.",
        values: &["true", "false"],
    },
    Setting {
        key: "workbench.editor.centeredLayoutAutoResize",
        title: "Workbench · Centered Layout Auto Resize",
        help: "Use the full editor area for side-by-side groups and diff editors.",
        values: &["true", "false"],
    },
    Setting {
        key: "workbench.editor.centeredLayoutFixedWidth",
        title: "Workbench · Centered Layout Fixed Width",
        help: "Keep the editor width when resizing the window in Centered Layout.",
        values: &["false", "true"],
    },
    Setting {
        key: "editor.stickyScroll.enabled",
        title: "Editor · Sticky Scroll",
        help: "Keep enclosing source lines visible while scrolling.",
        values: &["true", "false"],
    },
    Setting {
        key: "editor.stickyScroll.maxLineCount",
        title: "Editor · Sticky Scroll · Maximum Lines",
        help: "Limit the number of pinned lines. Use settings.json for any value from 1 to 20.",
        values: &["5", "1", "2", "3", "4", "6", "8", "10", "20"],
    },
    Setting {
        key: "editor.stickyScroll.defaultModel",
        title: "Editor · Sticky Scroll · Source",
        help: "Choose document symbols, folding ranges or indentation for the enclosing lines.",
        values: &["outlineModel", "foldingProviderModel", "indentationModel"],
    },
    Setting {
        key: "editor.stickyScroll.scrollWithEditor",
        title: "Editor · Sticky Scroll · Scroll With Editor",
        help: "Move pinned text with the horizontal scrollbar.",
        values: &["true", "false"],
    },
    Setting {
        key: "editor.autoIndent",
        title: "Editor · Auto Indent",
        help: "Indent as you type and move lines: by the language’s rules, its Enter rules, its brackets, the line above, or not at all.",
        values: &["full", "advanced", "brackets", "keep", "none"],
    },
    Setting {
        key: "editor.autoClosingBrackets",
        title: "Editor · Auto Closing Brackets",
        help: "Add the closing bracket when you type an opening one.",
        values: &["languageDefined", "beforeWhitespace", "always", "never"],
    },
    Setting {
        key: "editor.autoClosingQuotes",
        title: "Editor · Auto Closing Quotes",
        help: "Add the closing quote when you type an opening one.",
        values: &["languageDefined", "beforeWhitespace", "always", "never"],
    },
    Setting {
        key: "editor.autoClosingComments",
        title: "Editor · Auto Closing Comments",
        help: "Add the end of a block comment when you type its start.",
        values: &["languageDefined", "beforeWhitespace", "always", "never"],
    },
    Setting {
        key: "editor.autoClosingOvertype",
        title: "Editor · Auto Closing Overtype",
        help: "Move over a closing bracket or quote when you type it: only one that the editor added, always, or never.",
        values: &["auto", "always", "never"],
    },
    Setting {
        key: "editor.autoClosingDelete",
        title: "Editor · Auto Closing Delete",
        help: "Delete both brackets or quotes when you delete the first one: only if the editor added the second one, always, or never.",
        values: &["auto", "always", "never"],
    },
    Setting {
        key: "editor.autoSurround",
        title: "Editor · Auto Surround",
        help: "Put a typed bracket or quote around the selected text instead of replacing it.",
        values: &["languageDefined", "quotes", "brackets", "never"],
    },
    Setting {
        key: "editor.useTabStops",
        title: "Editor · Use Tab Stops",
        help: "Go to the next tab stop with Tab, Shift+Tab and Backspace in front of a line’s text.",
        values: &["true", "false"],
    },
    Setting {
        key: "editor.stickyTabStops",
        title: "Editor · Sticky Tab Stops",
        help: "Move the cursor through the spaces in front of a line’s text as if they were tabs.",
        values: &["false", "true"],
    },
    Setting {
        key: "editor.tabFocusMode",
        title: "Editor · Tab Focus Mode",
        help: "Move the focus to the next control with Tab instead of indenting text.",
        values: &["false", "true"],
    },
    Setting {
        key: "editor.linkedEditing",
        title: "Editor · Linked Editing",
        help: "Change names that belong together while typing, such as an opening and closing tag.",
        values: &["false", "true"],
    },
    Setting {
        key: "editor.trimAutoWhitespace",
        title: "Editor · Trim Auto Whitespace",
        help: "Remove the indentation the editor added to a line if you type nothing there.",
        values: &["true", "false"],
    },
    Setting {
        key: "editor.trimWhitespaceOnDelete",
        title: "Editor · Trim Whitespace On Delete",
        help: "Remove the next line’s indentation as well when Delete joins it to a line.",
        values: &["false", "true"],
    },
    Setting {
        key: "editor.cursorStyle",
        title: "Editor · Cursor Style",
        help: "The shape of the cursor. An extension can choose another one.",
        values: CURSORS,
    },
    Setting {
        key: "editor.cursorWidth",
        title: "Editor · Cursor Width",
        help: "The width of a line cursor in pixels. 0 is the usual width.",
        values: &["0", "2", "3", "4"],
    },
    Setting {
        key: "editor.cursorBlinking",
        title: "Editor · Cursor Blinking",
        help: "What the cursor does while you don't type. It can blink, fade with smooth or phase, change its size with expand, or stay with solid.",
        values: &["blink", "smooth", "phase", "expand", "solid"],
    },
    Setting {
        key: "editor.overtypeCursorStyle",
        title: "Editor · Overtype Cursor Style",
        help: "The shape of the cursor while new text replaces old text.",
        values: &[
            "block",
            "block-outline",
            "underline",
            "underline-thin",
            "line",
            "line-thin",
        ],
    },
    Setting {
        key: "editor.emptySelectionClipboard",
        title: "Editor · Empty Selection Clipboard",
        help: "Copy and cut the whole line if nothing is selected.",
        values: &["true", "false"],
    },
    #[cfg(any(windows, target_os = "macos"))]
    Setting {
        key: "editor.copyWithSyntaxHighlighting",
        title: "Editor · Copy With Syntax Highlighting",
        help: "Copy the colors too, for programs that can show them, such as a mail or a document. Texts of 65,536 letters or more have none.",
        values: &["true", "false"],
    },
    #[cfg(any(target_os = "linux", target_os = "freebsd"))]
    Setting {
        key: "editor.selectionClipboard",
        title: "Editor · Selection Clipboard",
        help: "Text that you select is ready for the middle mouse button in every program, and that button pastes in an editor.",
        values: &["true", "false"],
    },
    Setting {
        key: "editor.multiCursorPaste",
        title: "Editor · Multi Cursor Paste",
        help: "Whether each cursor gets one line if there are as many lines as cursors, or the full text. Columns stay below each other with spread.",
        values: &["spread", "full"],
    },
    Setting {
        key: "editor.autoIndentOnPaste",
        title: "Editor · Auto Indent on Paste",
        help: "Indent pasted lines like the code around them.",
        values: &["false", "true"],
    },
    Setting {
        key: "editor.autoIndentOnPasteWithinString",
        title: "Editor · Auto Indent on Paste Within String",
        help: "Do the same if the text goes into a string.",
        values: &["true", "false"],
    },
    Setting {
        key: "editor.formatOnPaste",
        title: "Editor · Format on Paste",
        help: "Format pasted text with an extension that can format a part of a file.",
        values: &["false", "true"],
    },
    Setting {
        key: "editor.overtypeOnPaste",
        title: "Editor · Overtype On Paste",
        help: "Replace existing text when you paste in overtype mode.",
        values: &["true", "false"],
    },
    Setting {
        key: "editor.guides.indentation",
        title: "Editor · Guides · Indentation",
        help: "Draw a vertical guide at each indentation level.",
        values: &["true", "false"],
    },
    Setting {
        key: "editor.guides.highlightActiveIndentation",
        title: "Editor · Guides · Highlight Active Indentation",
        help: "Highlight the indentation guide for the block at the cursor. Always does so next to bracket guides, too.",
        values: &["true", "false", "always"],
    },
    Setting {
        key: "editor.matchBrackets",
        title: "Editor · Match Brackets",
        help: "Mark the pair around the cursor, or only a pair that the cursor touches.",
        values: &["always", "near", "never"],
    },
    Setting {
        key: "editor.bracketPairColorization.enabled",
        title: "Editor · Bracket Pair Colorization",
        help: "Give brackets a color for their depth, and red to a bracket without a partner.",
        values: &["true", "false"],
    },
    Setting {
        key: "editor.bracketPairColorization.independentColorPoolPerBracketType",
        title: "Editor · Bracket Pair Colorization · Independent Color Pool Per Bracket Type",
        help: "Count the depth of round, square and curly brackets separately.",
        values: &["false", "true"],
    },
    Setting {
        key: "editor.guides.bracketPairs",
        title: "Editor · Guides · Bracket Pairs",
        help: "Connect both brackets of a pair with a line, or only those of the pair around the cursor.",
        values: &["false", "true", "active"],
    },
    Setting {
        key: "editor.guides.bracketPairsHorizontal",
        title: "Editor · Guides · Bracket Pairs Horizontal",
        help: "Continue these lines from side to side, up to the brackets.",
        values: &["active", "true", "false"],
    },
    Setting {
        key: "editor.guides.highlightActiveBracketPair",
        title: "Editor · Guides · Highlight Active Bracket Pair",
        help: "Draw a stronger line for the pair around the cursor.",
        values: &["true", "false"],
    },
    Setting {
        key: "editor.minimap.enabled",
        title: "Editor · Minimap",
        help: "Show a miniature view of the document next to the editor.",
        values: &["true", "false"],
    },
    Setting {
        key: "editor.minimap.side",
        title: "Editor · Minimap Side",
        help: "Choose which side of the editor contains the minimap.",
        values: &["right", "left"],
    },
    Setting {
        key: "editor.minimap.size",
        title: "Editor · Minimap Size",
        help: "Scroll with the document, shrink long files to fit, or fill the available height.",
        values: &["proportional", "fit", "fill"],
    },
    Setting {
        key: "editor.minimap.showSlider",
        title: "Editor · Minimap Slider",
        help: "Show the draggable viewport when hovering or keep it visible.",
        values: &["mouseover", "always"],
    },
    Setting {
        key: "editor.minimap.renderCharacters",
        title: "Editor · Minimap Characters",
        help: "Draw miniature characters. Turn off to draw solid blocks.",
        values: &["true", "false"],
    },
    Setting {
        key: "editor.minimap.scale",
        title: "Editor · Minimap Scale",
        help: "Set the size of characters in the minimap.",
        values: &["1", "2", "3"],
    },
    Setting {
        key: "editor.minimap.maxColumn",
        title: "Editor · Minimap Max Column",
        help: "Limit the number of columns shown. Narrow panes use fewer columns.",
        values: &["120", "60", "80", "100", "160", "200"],
    },
    Setting {
        key: "editor.minimap.autohide",
        title: "Editor · Minimap Autohide",
        help: "Hide the minimap until the mouse is there, or until the text scrolls. It keeps its room.",
        values: &["none", "mouseover", "scroll"],
    },
    Setting {
        key: "editor.minimap.showRegionSectionHeaders",
        title: "Editor · Minimap Show Region Section Headers",
        help: "Show the names of regions in the minimap.",
        values: &["true", "false"],
    },
    Setting {
        key: "editor.minimap.showMarkSectionHeaders",
        title: "Editor · Minimap Show Mark Section Headers",
        help: "Show comments like MARK: Name in the minimap.",
        values: &["true", "false"],
    },
    Setting {
        key: "editor.minimap.sectionHeaderFontSize",
        title: "Editor · Minimap Section Header Font Size",
        help: "Size of these names in pixels.",
        values: &["9", "7", "8", "10", "11", "12", "14"],
    },
    Setting {
        key: "editor.minimap.sectionHeaderLetterSpacing",
        title: "Editor · Minimap Section Header Letter Spacing",
        help: "Space between the letters of these names in pixels.",
        values: &["1", "0", "0.5", "2", "3"],
    },
    Setting {
        key: "editor.unusualLineTerminators",
        title: "Editor · Unusual Line Terminators",
        help: "What to do with characters that some programs take for the end of a line: ask, remove them, or leave them alone.",
        values: &["prompt", "auto", "off"],
    },
    Setting {
        key: "editor.maxTokenizationLineLength",
        title: "Editor · Max Tokenization Line Length",
        help: "Lines with this many characters or more get no colors from the grammars of extensions. No line with more than 10,000 has colors in any language.",
        values: &["20000", "1000", "2000", "5000"],
    },
    Setting {
        key: "editor.largeFileOptimizations",
        title: "Editor · Large File Optimizations",
        help: "Files with more than 20 million characters or 300,000 lines open without colors, folding, Sticky Scroll, code lenses, marks for the word at the cursor and wrapped lines. This applies when a file is opened.",
        values: &["true", "false"],
    },
    Setting {
        key: "editor.wordWrap",
        title: "Editor · Word Wrap",
        help: "Continue long lines in the next row, at the edge of the editor or at a column. Toggle Word Wrap changes this for one file. Both wordWrapColumn and bounded end at the edge if the editor is narrower.",
        values: &["off", "on", "wordWrapColumn", "bounded"],
    },
    Setting {
        key: "editor.wordWrapColumn",
        title: "Editor · Word Wrap Column",
        help: "The column where long lines wrap if Word Wrap is wordWrapColumn or bounded.",
        values: &["80", "60", "100", "120"],
    },
    Setting {
        key: "editor.wrappingIndent",
        title: "Editor · Wrapping Indent",
        help: "Whether the next rows of a line begin below its first letter or at the left edge. The values indent and deepIndent do the same as same.",
        values: &["same", "none"],
    },
    Setting {
        key: "editor.wordWrapIndicator",
        title: "Editor · Word Wrap Indicator",
        help: "Show an arrow at the end of each row that goes on in the next one.",
        values: &["false", "true"],
    },
    Setting {
        key: "workbench.editor.empty.hint",
        title: "Workbench · Editor · Empty Hint",
        help: "Whether an empty new file says how to choose a language.",
        values: &["text", "hidden"],
    },
    Setting {
        key: "editor.renderWhitespace",
        title: "Editor · Render Whitespace",
        help: "Show spaces as dots and tabs as arrows. Boundary hides single spaces between words.",
        values: &["selection", "none", "boundary", "trailing", "all"],
    },
    Setting {
        key: "editor.renderControlCharacters",
        title: "Editor · Render Control Characters",
        help: "Show a red label for characters that control a device or the direction of text.",
        values: &["true", "false"],
    },
    Setting {
        key: "editor.unicodeHighlight.ambiguousCharacters",
        title: "Editor · Unicode Highlight · Ambiguous Characters",
        help: "Put a box around characters that look like others, unless they are usual in your language.",
        values: &["true", "false"],
    },
    Setting {
        key: "editor.unicodeHighlight.invisibleCharacters",
        title: "Editor · Unicode Highlight · Invisible Characters",
        help: "Put a box around characters that take space or no space at all, and that nobody can see.",
        values: &["true", "false"],
    },
    Setting {
        key: "editor.unicodeHighlight.nonBasicASCII",
        title: "Editor · Unicode Highlight · Non Basic ASCII",
        help: "Put a box around everything that is not between space and ~, always or only in Restricted Mode.",
        values: &["inUntrustedWorkspace", "true", "false"],
    },
    Setting {
        key: "editor.unicodeHighlight.includeComments",
        title: "Editor · Unicode Highlight · Include Comments",
        help: "Also put these boxes in comments, always or only in Restricted Mode.",
        values: &["inUntrustedWorkspace", "true", "false"],
    },
    Setting {
        key: "editor.unicodeHighlight.includeStrings",
        title: "Editor · Unicode Highlight · Include Strings",
        help: "Also put these boxes in strings, always or only in Restricted Mode.",
        values: &["true", "false", "inUntrustedWorkspace"],
    },
    Setting {
        key: "editor.unicodeHighlight.allowedCharacters",
        title: "Editor · Unicode Highlight · Allowed Characters",
        help: "Characters that never have a box.",
        values: &[],
    },
    Setting {
        key: "editor.unicodeHighlight.allowedLocales",
        title: "Editor · Unicode Highlight · Allowed Locales",
        help: "Languages whose letters have no box, such as ru or ja. _os stands for the language of your system.",
        values: &[],
    },
    Setting {
        key: "editor.rulers",
        title: "Editor · Rulers",
        help: "Draw vertical lines at these columns. Use settings.json for custom columns and colors.",
        values: &["[]", "[80]", "[100]", "[120]", "[80,120]"],
    },
    Setting {
        key: "editor.fontSize",
        title: "Editor · Font Size",
        help: "Text size in pixels before applying editor zoom.",
        values: &["13", "12", "14", "16", "18", "20", "24"],
    },
    Setting {
        key: "editor.fontWeight",
        title: "Editor · Font Weight",
        help: "How bold text is, from 100 to 900. The font needs such a style.",
        values: &[
            "normal", "bold", "\"100\"", "\"200\"", "\"300\"", "\"400\"", "\"500\"", "\"600\"",
            "\"700\"", "\"800\"", "\"900\"",
        ],
    },
    Setting {
        key: "editor.fontLigatures",
        title: "Editor · Font Ligatures",
        help: "Join letters such as => into one sign if the font has it. Use settings.json for single font features.",
        values: &["false", "true"],
    },
    Setting {
        key: "editor.fontVariations",
        title: "Editor · Font Variations",
        help: "For a variable font. Use settings.json for a weight such as 'wght' 450.",
        values: &["false", "true"],
    },
    Setting {
        key: "editor.letterSpacing",
        title: "Editor · Letter Spacing",
        help: "Space between the letters of editors, in pixels from -5 to 20. Parts of a pixel work, too. Less than 0 moves them together.",
        values: &["0", "0.5", "1", "2", "-0.5"],
    },
    Setting {
        key: "editor.renderLineHighlight",
        title: "Editor · Render Line Highlight",
        help: "Mark the line of the cursor in the text (line), beside it (gutter), or both (all).",
        values: &["line", "all", "gutter", "none"],
    },
    Setting {
        key: "editor.renderLineHighlightOnlyWhenFocus",
        title: "Editor · Render Line Highlight Only When Focus",
        help: "Mark that line only in the editor you are typing in.",
        values: &["false", "true"],
    },
    Setting {
        key: "editor.renderFinalNewline",
        title: "Editor · Render Final Newline",
        help: "Show, hide or dim the number of an empty last line.",
        values: &["on", "off", "dimmed"],
    },
    Setting {
        key: "editor.glyphMargin",
        title: "Editor · Glyph Margin",
        help: "Keep a column for breakpoints beside the line numbers.",
        values: &["true", "false"],
    },
    Setting {
        key: "editor.showFoldingControls",
        title: "Editor · Show Folding Controls",
        help: "Show the arrows that fold code when the mouse is beside the text, always, or never.",
        values: &["mouseover", "always", "never"],
    },
    Setting {
        key: "editor.foldingHighlight",
        title: "Editor · Folding Highlight",
        help: "Give folded code another background.",
        values: &["true", "false"],
    },
    Setting {
        key: "editor.foldingImportsByDefault",
        title: "Editor · Folding Imports By Default",
        help: "Fold the imports when you open a file. Its language extension must report them.",
        values: &["false", "true"],
    },
    Setting {
        key: "editor.unfoldOnClickAfterEndOfLine",
        title: "Editor · Unfold On Click After End Of Line",
        help: "Unfold code with a click behind the end of its line.",
        values: &["false", "true"],
    },
    Setting {
        key: "editor.cursorSmoothCaretAnimation",
        title: "Editor · Cursor Smooth Caret Animation",
        help: "Glide the cursor to its new place. Choose explicit to leave out typing.",
        values: &["off", "explicit", "on"],
    },
    Setting {
        key: "editor.renderValidationDecorations",
        title: "Editor · Render Validation Decorations",
        help: "Underline problems. Editable leaves out files that you cannot change.",
        values: &["editable", "on", "off"],
    },
    Setting {
        key: "editor.showUnused",
        title: "Editor · Show Unused",
        help: "Fade code that is not used.",
        values: &["true", "false"],
    },
    Setting {
        key: "editor.showDeprecated",
        title: "Editor · Show Deprecated",
        help: "Strike out names that should not be used any more.",
        values: &["true", "false"],
    },
    Setting {
        key: "editor.scrollBeyondLastLine",
        title: "Editor · Scroll Beyond Last Line",
        help: "Let the last line move up to the top of the editor.",
        values: &["true", "false"],
    },
    Setting {
        key: "editor.smoothScrolling",
        title: "Editor · Smooth Scrolling",
        help: "Animate scrolling with the mouse wheel and with commands.",
        values: &["false", "true"],
    },
    Setting {
        key: "editor.inertialScroll",
        title: "Editor · Inertial Scroll",
        help: "Let the text go on for a moment after your fingers leave a trackpad. This helps on Linux. Other systems do it by themselves.",
        values: &["false", "true"],
    },
    Setting {
        key: "editor.scrollPredominantAxis",
        title: "Editor · Scroll Predominant Axis",
        help: "Scroll in one direction only when a trackpad moves in two.",
        values: &["true", "false"],
    },
    Setting {
        key: "editor.cursorSurroundingLinesStyle",
        title: "Editor · Cursor Surrounding Lines Style",
        help: "Choose all to keep the surrounding lines visible after a click, too.",
        values: &["default", "all"],
    },
    Setting {
        key: "editor.scrollbar.vertical",
        title: "Editor · Vertical Scrollbar",
        help: "Show the vertical scroll bar when it is needed, always, or never.",
        values: &["auto", "visible", "hidden"],
    },
    Setting {
        key: "editor.scrollbar.horizontal",
        title: "Editor · Horizontal Scrollbar",
        help: "Show the horizontal scroll bar when it is needed, always, or never.",
        values: &["auto", "visible", "hidden"],
    },
    Setting {
        key: "editor.scrollbar.scrollByPage",
        title: "Editor · Scrollbar Scroll By Page",
        help: "Scroll by a page on a click beside the slider, not to that place.",
        values: &["false", "true"],
    },
    Setting {
        key: "editor.scrollbar.ignoreHorizontalScrollbarInContentHeight",
        title: "Editor · Ignore Horizontal Scrollbar In Content Height",
        help: "Let the horizontal scroll bar cover the last line.",
        values: &["false", "true"],
    },
    Setting {
        key: "editor.overviewRulerBorder",
        title: "Editor · Overview Ruler Border",
        help: "Draw a line around the marks beside the scroll bar.",
        values: &["true", "false"],
    },
    Setting {
        key: "editor.hideCursorInOverviewRuler",
        title: "Editor · Hide Cursor In Overview Ruler",
        help: "Do not mark the cursor beside the scroll bar.",
        values: &["false", "true"],
    },
    Setting {
        key: "workbench.list.smoothScrolling",
        title: "Workbench · List Smooth Scrolling",
        help: "Animate scrolling lists and trees with the mouse wheel.",
        values: &["false", "true"],
    },
    Setting {
        key: "terminal.integrated.smoothScrolling",
        title: "Terminal · Smooth Scrolling",
        help: "Animate scrolling terminals with the mouse wheel.",
        values: &["false", "true"],
    },
    Setting {
        key: "editor.mouseWheelZoom",
        title: "Editor · Mouse Wheel Zoom",
        help: "Change the text size with the mouse wheel while holding Ctrl or Cmd.",
        values: &["false", "true"],
    },
    Setting {
        key: "terminal.integrated.fontWeight",
        title: "Terminal · Font Weight",
        help: "How bold usual text is in terminals, from 100 to 900.",
        values: &[
            "normal", "bold", "\"100\"", "\"200\"", "\"300\"", "\"400\"", "\"500\"", "\"600\"",
            "\"700\"", "\"800\"", "\"900\"",
        ],
    },
    Setting {
        key: "terminal.integrated.fontWeightBold",
        title: "Terminal · Font Weight Bold",
        help: "How bold bold text is in terminals, from 100 to 900.",
        values: &[
            "bold", "normal", "\"100\"", "\"200\"", "\"300\"", "\"400\"", "\"500\"", "\"600\"",
            "\"700\"", "\"800\"", "\"900\"",
        ],
    },
    Setting {
        key: "terminal.integrated.fontLigatures.enabled",
        title: "Terminal · Font Ligatures",
        help: "Join letters into one sign in terminals if the font has it.",
        values: &["false", "true"],
    },
    Setting {
        key: "terminal.integrated.mouseWheelZoom",
        title: "Terminal · Mouse Wheel Zoom",
        help: "Change the text size of terminals with the mouse wheel while holding Ctrl or Cmd.",
        values: &["false", "true"],
    },
    Setting {
        key: "terminal.integrated.letterSpacing",
        title: "Terminal · Letter Spacing",
        help: "Space between the letters of terminals, in whole pixels. Less than 0 moves them together, down to -5.",
        values: &["0", "1", "2", "-1"],
    },
    Setting {
        key: "terminal.integrated.minimumContrastRatio",
        title: "Terminal · Minimum Contrast Ratio",
        help: "Make text in terminals lighter or darker until it is this easy to read. With 1 all colors stay as they are. 7 is more than usual, and 21 is black on white or white on black.",
        values: &["4.5", "1", "7", "21"],
    },
    Setting {
        key: "terminal.integrated.cursorStyle",
        title: "Terminal · Cursor Style",
        help: "Shape of the cursor in the terminal that you type in. Programs can choose another one.",
        values: &["block", "line", "underline"],
    },
    Setting {
        key: "terminal.integrated.cursorStyleInactive",
        title: "Terminal · Cursor Style Inactive",
        help: "Shape of the cursor in a terminal while you type somewhere else.",
        values: &["outline", "block", "line", "underline", "none"],
    },
    Setting {
        key: "terminal.integrated.cursorWidth",
        title: "Terminal · Cursor Width",
        help: "Width of the cursor in pixels if its shape is a line.",
        values: &["1", "2", "3"],
    },
    Setting {
        key: "terminal.integrated.cursorBlinking",
        title: "Terminal · Cursor Blinking",
        help: "Let the cursor of the terminal that you type in blink.",
        values: &["false", "true"],
    },
    Setting {
        key: "terminal.integrated.scrollback",
        title: "Terminal · Scrollback",
        help: "How many lines a terminal keeps above the ones that fit on its screen, from 2 to 100000. More lines need more memory.",
        values: &["1000", "500", "3000", "10000"],
    },
    Setting {
        key: "terminal.integrated.enableVisualBell",
        title: "Terminal · Enable Visual Bell",
        help: "Show a bell beside the name of a terminal when a program rings it.",
        values: &["false", "true"],
    },
    Setting {
        key: "terminal.integrated.bellDuration",
        title: "Terminal · Bell Duration",
        help: "How long that bell stays, in milliseconds.",
        values: &["1000", "500", "3000"],
    },
    Setting {
        key: "terminal.integrated.enableBell",
        title: "Terminal · Enable Bell",
        help: "An old name for the two settings that decide about the bell now: terminal.integrated.enableVisualBell and accessibility.signals.terminalBell. If this is on, a bell can be seen and heard.",
        values: &["false", "true"],
    },
    Setting {
        key: "terminal.integrated.enableNotifications",
        title: "Terminal · Enable Notifications",
        help: "Show messages of programs in terminals (OSC 99) as notifications of the window.",
        values: &["true", "false"],
    },
    Setting {
        key: "terminal.integrated.showLinkHover",
        title: "Terminal · Show Link Hover",
        help: "Show how to open a link when the mouse rests on it in a terminal.",
        values: &["true", "false"],
    },
    Setting {
        key: "terminal.integrated.defaultLocation",
        title: "Terminal · Default Location",
        help: "Open new terminals in the panel, or as editors.",
        values: &["view", "editor"],
    },
    Setting {
        key: "terminal.integrated.splitCwd",
        title: "Terminal · Split Cwd",
        help: "Where a split terminal starts: in the folder where the other one is now, where that one started, or in the workspace folder.",
        values: &["inherited", "initial", "workspaceRoot"],
    },
    Setting {
        key: "terminal.integrated.confirmOnKill",
        title: "Terminal · Confirm On Kill",
        help: "Ask before you close a terminal that runs a program: in an editor, in the panel, or both.",
        values: &["editor", "never", "panel", "always"],
    },
    Setting {
        key: "terminal.integrated.confirmOnExit",
        title: "Terminal · Confirm On Exit",
        help: "Ask before the window closes if it has terminals, or only if one of them runs a program.",
        values: &["never", "always", "hasChildProcesses"],
    },
    Setting {
        key: "terminal.integrated.showExitAlert",
        title: "Terminal · Show Exit Alert",
        help: "Tell when a shell ends with an exit code other than 0.",
        values: &["true", "false"],
    },
    Setting {
        key: "terminal.integrated.hideOnStartup",
        title: "Terminal · Hide On Startup",
        help: "Leave the panel closed when a window opens again and the panel showed terminals: always, or only if no terminals come back.",
        values: &["never", "whenEmpty", "always"],
    },
    Setting {
        key: "terminal.integrated.enablePersistentSessions",
        title: "Terminal · Enable Persistent Sessions",
        help: "Keep the shells of a window running while it reloads, and bring terminals back at the next start.",
        values: &["true", "false"],
    },
    Setting {
        key: "terminal.integrated.persistentSessionReviveProcess",
        title: "Terminal · Persistent Session Revive Process",
        help: "When terminals come back with their text and a new shell: after the app was closed or the window showed another folder, also after only the window was closed, or never.",
        values: &["onExit", "onExitAndWindowClose", "never"],
    },
    Setting {
        key: "terminal.integrated.persistentSessionScrollback",
        title: "Terminal · Persistent Session Scrollback",
        help: "How many lines above the screen are kept for a terminal that comes back.",
        values: &["100", "0", "500", "1000"],
    },
    Setting {
        key: "terminal.integrated.hideOnLastClosed",
        title: "Terminal · Hide On Last Closed",
        help: "Close the panel together with its last terminal.",
        values: &["true", "false"],
    },
    Setting {
        key: "terminal.integrated.tabs.enabled",
        title: "Terminal · Tabs: Enabled",
        help: "Show a list of the terminals beside them. Without it, the header of the panel has a menu with their names.",
        values: &["true", "false"],
    },
    Setting {
        key: "terminal.integrated.tabs.enableAnimation",
        title: "Terminal · Tabs: Enable Animation",
        help: "Let the sign of a task that runs turn in the list of terminals.",
        values: &["true", "false"],
    },
    Setting {
        key: "terminal.integrated.tabs.hideCondition",
        title: "Terminal · Tabs: Hide Condition",
        help: "Hide the list of terminals while there is a single terminal, while all terminals are beside each other, or never.",
        values: &["singleTerminal", "singleGroup", "never"],
    },
    Setting {
        key: "terminal.integrated.tabs.showActiveTerminal",
        title: "Terminal · Tabs: Show Active Terminal",
        help: "When the header of the panel names the active terminal: if there is one group, also if the list shows icons alone, always or never.",
        values: &[
            "singleTerminalOrNarrow",
            "singleTerminal",
            "always",
            "never",
        ],
    },
    Setting {
        key: "terminal.integrated.tabs.showActions",
        title: "Terminal · Tabs: Show Actions",
        help: "When the header of the panel has buttons to split and kill the active terminal.",
        values: &[
            "singleTerminalOrNarrow",
            "singleTerminal",
            "always",
            "never",
        ],
    },
    Setting {
        key: "terminal.integrated.tabs.location",
        title: "Terminal · Tabs: Location",
        help: "The side of the terminals on which their list is.",
        values: &["right", "left"],
    },
    Setting {
        key: "terminal.integrated.tabs.focusMode",
        title: "Terminal · Tabs: Focus Mode",
        help: "Whether a click or a double-click in the list gives the keyboard to a terminal.",
        values: &["doubleClick", "singleClick"],
    },
    Setting {
        key: "terminal.integrated.copyOnSelection",
        title: "Terminal · Copy On Selection",
        help: "Copy text as soon as you select it in a terminal.",
        values: &["false", "true"],
    },
    Setting {
        key: "terminal.integrated.rightClickBehavior",
        title: "Terminal · Right Click Behavior",
        help: "What a right click does in a terminal: open the menu, copy the selection or paste, only paste, select the word and open the menu, or nothing. With Shift it always opens the menu.",
        #[cfg(windows)]
        values: &["copyPaste", "default", "paste", "selectWord", "nothing"],
        #[cfg(target_os = "macos")]
        values: &["selectWord", "default", "copyPaste", "paste", "nothing"],
        #[cfg(not(any(windows, target_os = "macos")))]
        values: &["default", "copyPaste", "paste", "selectWord", "nothing"],
    },
    Setting {
        key: "terminal.integrated.middleClickBehavior",
        title: "Terminal · Middle Click Behavior",
        help: "What the middle mouse button does in a terminal: focus it, or paste. On Linux it pastes the selection anyway.",
        values: &["default", "paste"],
    },
    Setting {
        key: "terminal.integrated.altClickMovesCursor",
        title: "Terminal · Alt Click Moves Cursor",
        help: "Move the cursor of the shell with Alt and a click. This needs editor.multiCursorModifier to be alt.",
        values: &["true", "false"],
    },
    Setting {
        key: "terminal.integrated.enableMultiLinePasteWarning",
        title: "Terminal · Enable Multi Line Paste Warning",
        help: "Ask before several lines are pasted into a terminal. With auto, only if the shell would run them at once.",
        values: &["auto", "always", "never"],
    },
    Setting {
        key: "terminal.integrated.ignoreBracketedPasteMode",
        title: "Terminal · Ignore Bracketed Paste Mode",
        help: "Paste without the marks that tell a shell where pasted text begins and ends.",
        values: &["false", "true"],
    },
    Setting {
        key: "terminal.integrated.sendKeybindingsToShell",
        title: "Terminal · Send Keybindings To Shell",
        help: "Send almost all keys to the shell, also those of commands that skip it.",
        values: &["false", "true"],
    },
    Setting {
        key: "terminal.integrated.allowChords",
        title: "Terminal · Allow Chords",
        help: "Let shortcuts of two keys, such as Ctrl+K Ctrl+S, begin in a terminal. Turn this off to give the shell Ctrl+K.",
        values: &["true", "false"],
    },
    Setting {
        key: "terminal.integrated.shellIntegration.enabled",
        title: "Terminal · Shell Integration: Enabled",
        help: "Load a script into new PowerShell, bash, zsh and fish terminals, so that they tell where prompts and commands are. Suggestions need it.",
        values: &["true", "false"],
    },
    Setting {
        key: "terminal.integrated.stickyScroll.enabled",
        title: "Terminal · Sticky Scroll: Enabled",
        help: "Keep a command at the top of the terminal while you read its output. The shell needs shell integration.",
        values: &["true", "false"],
    },
    Setting {
        key: "terminal.integrated.stickyScroll.maxLineCount",
        title: "Terminal · Sticky Scroll: Max Line Count",
        help: "How many rows of the prompt and the command stay, from 1 to 10. They never use more than 40 percent of the terminal.",
        values: &["5", "1", "3", "10"],
    },
    Setting {
        key: "terminal.integrated.shellIntegration.decorationsEnabled",
        title: "Terminal · Shell Integration: Decorations Enabled",
        help: "Where to show how commands ended: beside the text (gutter) and beside the scroll bar (overviewRuler), at one of them, or never.",
        values: &["both", "gutter", "overviewRuler", "never"],
    },
    Setting {
        key: "terminal.integrated.shellIntegration.showCommandGuide",
        title: "Terminal · Shell Integration: Show Command Guide",
        help: "Show a bar beside the command under the mouse and its output.",
        values: &["true", "false"],
    },
    Setting {
        key: "terminal.integrated.shellIntegration.environmentReporting",
        title: "Terminal · Shell Integration: Environment Reporting",
        help: "Let new shells tell their variables, so that suggestions know them. Prompts can take longer with it.",
        values: &["false", "true"],
    },
    Setting {
        key: "terminal.integrated.shellIntegration.timeout",
        title: "Terminal · Shell Integration: Timeout",
        help: "How many milliseconds a command of the app waits for the first prompt of a new shell, from 500 to 60000. With -1 this depends on whether the shell has shell integration.",
        values: &["-1", "500", "5000", "20000"],
    },
    Setting {
        key: "terminal.integrated.shellIntegration.history",
        title: "Terminal · Shell Integration: History",
        help: "How many commands, and how many folders, of earlier terminals to keep for the lists of recent ones, up to 10000. With 0 the lists have only those of the current terminal and the history of the shell itself.",
        values: &["100", "0", "500", "2000"],
    },
    Setting {
        key: "terminal.integrated.shellIntegration.quickFixEnabled",
        title: "Terminal · Shell Integration: Quick Fix Enabled",
        help: "Show a light bulb after a command that failed or needs another one, for example a wrong name of a Git command.",
        values: &["true", "false"],
    },
    Setting {
        key: "terminal.integrated.resizeDimensionsOverlay.enabled",
        title: "Terminal · Resize Dimensions Overlay: Enabled",
        help: "Show the columns and rows of a terminal while its size changes.",
        values: &["true", "false"],
    },
    Setting {
        key: "terminal.integrated.focusAfterRun",
        title: "Terminal · Focus After Run",
        help: "Go to the terminal, or to its text for screen readers, after a command ran the selected text or the active file in it.",
        values: &["none", "terminal", "accessible-buffer"],
    },
    Setting {
        key: "terminal.integrated.enableFileLinks",
        title: "Terminal · Enable File Links",
        help: "Make paths of files and folders in terminals links. Turn this off if the files are on a slow network drive, because every path is looked up. There are no remote windows here, so notRemote does the same as on.",
        values: &["on", "off", "notRemote"],
    },
    Setting {
        key: "terminal.integrated.environmentChangesRelaunch",
        title: "Terminal · Environment Changes Relaunch",
        help: "Start a shell again when extensions change its environment, if nobody has used it yet. All others get a warning sign.",
        values: &["true", "false"],
    },
    Setting {
        key: "terminal.integrated.detectLocale",
        title: "Terminal · Detect Locale",
        help: "Set the variable LANG to en_US.UTF-8, because terminals only show UTF-8: if it has no such value yet, always, or never.",
        values: &["auto", "off", "on"],
    },
    Setting {
        key: "terminal.integrated.useWslProfiles",
        title: "Terminal · Use WSL Profiles",
        help: "Offer a shell for each Linux system of the Windows Subsystem for Linux.",
        values: &["true", "false"],
    },
    #[cfg(not(windows))]
    Setting {
        key: "terminal.integrated.inheritEnv",
        title: "Terminal · Inherit Env",
        help: "Start shells with the variables that the files of your login shell set. Without it they get what Code GPUI got when it started.",
        values: &["true", "false"],
    },
    Setting {
        key: "terminal.integrated.allowInUntrustedWorkspace",
        title: "Terminal · Allow In Untrusted Workspace",
        help: "Use your own profiles in Restricted Mode too, not just the shell of the system. This has a risk: a shell or its startup files can run something from a folder that you don't trust.",
        values: &["false", "true"],
    },
    Setting {
        key: "terminal.integrated.tabStopWidth",
        title: "Terminal · Tab Stop Width",
        help: "The number of cells from one tab stop to the next. The console of Windows makes blanks of tabs by itself, so there this only changes terminals of extensions.",
        values: &["8", "4", "2"],
    },
    Setting {
        key: "terminal.integrated.localEchoEnabled",
        title: "Terminal · Local Echo Enabled",
        help: "Show what you type at once when a program is slow to print it. With auto only terminals of other computers do this.",
        values: &["off", "auto", "on"],
    },
    Setting {
        key: "terminal.integrated.customGlyphs",
        title: "Terminal · Custom Glyphs",
        help: "Draw lines, blocks, dots of Braille and the arrows of prompts so that they join without gaps, instead of taking them from the font.",
        values: &["true", "false"],
    },
    Setting {
        key: "terminal.integrated.enableImages",
        title: "Terminal · Enable Images",
        help: "Show pictures that programs print, in the forms of Sixel, iTerm and Kitty.",
        values: &["false", "true"],
    },
    Setting {
        key: "terminal.integrated.enableKittyKeyboardProtocol",
        title: "Terminal · Enable Kitty Keyboard Protocol",
        help: "Tell programs that ask for it more about each key, so that Shift+Enter and Enter can do different things.",
        values: &["true", "false"],
    },
    Setting {
        key: "terminal.integrated.enableWin32InputMode",
        title: "Terminal · Enable Win32 Input Mode",
        help: "Tell the console of Windows about every key as it is, so that programs there can use Shift+Enter, Ctrl+Shift with a letter and other keys that are the same without this.",
        values: &["false", "true"],
    },
    Setting {
        key: "terminal.integrated.rescaleOverlappingGlyphs",
        title: "Terminal · Rescale Overlapping Glyphs",
        help: "Make letters smaller that are too wide for their cell, such as Roman numerals of another font. Emoji and icons stay as they are.",
        values: &["true", "false"],
    },
    Setting {
        key: "terminal.integrated.suggest.enabled",
        title: "Terminal · Suggest: Enabled",
        help: "Suggest commands, arguments, files and folders in terminals. The shell needs shell integration.",
        values: &["true", "false"],
    },
    Setting {
        key: "terminal.integrated.suggest.suggestOnTriggerCharacters",
        title: "Terminal · Suggest: Suggest On Trigger Characters",
        help: "Open the suggestions when you type a dash behind a blank, a slash in a folder, or another character that an extension waits for.",
        values: &["false", "true"],
    },
    Setting {
        key: "terminal.integrated.suggest.runOnEnter",
        title: "Terminal · Suggest: Run On Enter",
        help: "When Enter inserts a suggestion and also runs the command: never, if all of it was typed, the same without the end of a file name, or always.",
        values: &["never", "exactMatch", "exactMatchIgnoreExtension", "always"],
    },
    Setting {
        key: "terminal.integrated.suggest.selectionMode",
        title: "Terminal · Suggest: Selection Mode",
        help: "How the first suggestion is selected when the list opens by itself. With partial, only Tab inserts it. With never, press Down first.",
        values: &["partial", "always", "never"],
    },
    Setting {
        key: "terminal.integrated.suggest.showStatusBar",
        title: "Terminal · Suggest: Show Status Bar",
        help: "Show buttons for the settings below the suggestions in terminals.",
        values: &["true", "false"],
    },
    Setting {
        key: "terminal.integrated.suggest.cdPath",
        title: "Terminal · Suggest: Cd Path",
        help: "Also suggest the folders in the variable CDPATH, with whole or with relative paths.",
        values: &["absolute", "relative", "off"],
    },
    Setting {
        key: "terminal.integrated.suggest.inlineSuggestion",
        title: "Terminal · Suggest: Inline Suggestion",
        help: "What to do with the grey text that the shell suggests: keep it at the top of the list, let an exact match come first, or leave it out.",
        values: &["alwaysOnTop", "alwaysOnTopExceptExactMatch", "off"],
    },
    Setting {
        key: "terminal.integrated.suggest.upArrowNavigatesHistory",
        title: "Terminal · Suggest: Up Arrow Navigates History",
        help: "Up closes the suggestions and shows the last command, until you went down in the list. If this is off, Up goes to the last suggestion.",
        values: &["true", "false"],
    },
    Setting {
        key: "terminal.integrated.suggest.insertTrailingSpace",
        title: "Terminal · Suggest: Insert Trailing Space",
        help: "Type a blank after a suggestion and show the next ones. Folders never get one.",
        values: &["false", "true"],
    },
    #[cfg(target_os = "macos")]
    Setting {
        key: "terminal.integrated.macOptionIsMeta",
        title: "Terminal · Mac Option Is Meta",
        help: "Use Option as Alt in terminals. It types other characters otherwise.",
        values: &["false", "true"],
    },
    #[cfg(target_os = "macos")]
    Setting {
        key: "terminal.integrated.macOptionClickForcesSelection",
        title: "Terminal · Mac Option Click Forces Selection",
        help: "Select lines, not a rectangle, while you hold Option.",
        values: &["false", "true"],
    },
    Setting {
        key: "editor.lineHeight",
        title: "Editor · Line Height",
        help: "Use 0 for automatic spacing, a multiplier below 8, or a height in pixels.",
        values: &["0", "1.25", "1.5", "18", "20", "24", "28", "32"],
    },
    Setting {
        key: "editor.lineNumbers",
        title: "Editor · Line Numbers",
        help: "Show absolute numbers, distance from the cursor, every tenth line, or hide the numbers.",
        values: &["on", "relative", "interval", "off"],
    },
    Setting {
        key: "editor.comments.insertSpace",
        title: "Editor · Comments · Insert Space",
        help: "Add a space between the comment marker and the text.",
        values: &["true", "false"],
    },
    Setting {
        key: "editor.comments.ignoreEmptyLines",
        title: "Editor · Comments · Ignore Empty Lines",
        help: "Skip blank lines when adding line comments to a selection.",
        values: &["true", "false"],
    },
    Setting {
        key: "editor.detectIndentation",
        title: "Editor · Detect Indentation",
        help: "Infer tabs or spaces and their width from a file when opening it.",
        values: &["true", "false"],
    },
    Setting {
        key: "editor.tabSize",
        title: "Editor · Tab Size",
        help: "Number of spaces in one indentation level.",
        values: &["4", "2", "8"],
    },
    Setting {
        key: "editor.insertSpaces",
        title: "Editor · Insert Spaces",
        help: "Use spaces for indentation when pressing Tab.",
        values: &["true", "false"],
    },
    Setting {
        key: "editor.formatOnSave",
        title: "Editor · Format On Save",
        help: "Use the language formatter before saving a document.",
        values: &["false", "true"],
    },
    Setting {
        key: "editor.formatOnSaveMode",
        title: "Editor · Format On Save Mode",
        help: "Format the whole file, or only the lines that source control reports as modified.",
        values: &["file", "modifications", "modificationsIfAvailable"],
    },
    Setting {
        key: "editor.codeActions.triggerOnFocusChange",
        title: "Editor · Code Actions On Focus Change",
        help: "With Auto Save after a delay, run the save actions marked always when you leave the editor or window.",
        values: &["false", "true"],
    },
    Setting {
        key: "editor.formatOnType",
        title: "Editor · Format On Type",
        help: "Format when you type a character requested by your formatter.",
        values: &["false", "true"],
    },
    Setting {
        key: "editor.inlineSuggest.enabled",
        title: "Editor · Inline Suggestions",
        help: "Show suggestions from language extensions as you type.",
        values: &["true", "false"],
    },
    Setting {
        key: "editor.inlineSuggest.showToolbar",
        title: "Editor · Inline Suggestion Toolbar",
        help: "Choose when the inline suggestion controls appear.",
        values: &["onHover", "always", "never"],
    },
    Setting {
        key: "editor.inlineSuggest.suppressSuggestions",
        title: "Editor · Inline Suggest: Suppress Suggestions",
        help: "Do not open the suggestion list by itself while an extension shows text at the cursor.",
        values: &["false", "true"],
    },
    Setting {
        key: "editor.inlineSuggest.experimental.showOnSuggestConflict",
        title: "Editor · Inline Suggest · Experimental: Show On Suggest Conflict",
        help: "Whether such text stays while the list of suggestions is open.",
        values: &["never", "always", "whenSuggestListIsIncomplete"],
    },
    Setting {
        key: "editor.inlineSuggest.minShowDelay",
        title: "Editor · Inline Suggest: Min Show Delay",
        help: "Milliseconds after a key press before such text can appear. After 750, the list of suggestions opens instead if it is on.",
        values: &["0", "100", "250", "500"],
    },
    Setting {
        key: "editor.inlineSuggest.suppressInSnippetMode",
        title: "Editor · Inline Suggest: Suppress In Snippet Mode",
        help: "Do not show such text while you fill in the fields of a snippet.",
        values: &["true", "false"],
    },
    Setting {
        key: "editor.inlineSuggest.edits.allowCodeShifting",
        title: "Editor · Inline Suggest · Edits: Allow Code Shifting",
        help: "What moves to make room for a suggested change: lines and letters, only letters, or nothing. Then the change lies over the text.",
        values: &["always", "horizontal", "never"],
    },
    Setting {
        key: "editor.inlineSuggest.edits.renderSideBySide",
        title: "Editor · Inline Suggest · Edits: Render Side By Side",
        help: "Show larger changes beside the old text if there is room, or always below it.",
        values: &["auto", "never"],
    },
    Setting {
        key: "editor.inlineSuggest.edits.showCollapsed",
        title: "Editor · Inline Suggest · Edits: Show Collapsed",
        help: "Only show where a suggested change is, until you jump to it with Tab.",
        values: &["false", "true"],
    },
    Setting {
        key: "editor.inlineSuggest.edits.showLongDistanceHint",
        title: "Editor · Inline Suggest · Edits: Show Long Distance Hint",
        help: "Show a suggested change that is outside of the screen in a box beside the cursor.",
        values: &["true", "false"],
    },
    Setting {
        key: "editor.inlineSuggest.edits.longDistanceHintContextLineCount",
        title: "Editor · Inline Suggest · Edits: Long Distance Hint Context Line Count",
        help: "How many lines above and below the change this box has, from 0 to 10.",
        values: &["0", "1", "3", "5"],
    },
    Setting {
        key: "editor.inlineSuggest.syntaxHighlightingEnabled",
        title: "Editor · Inline Suggest: Syntax Highlighting Enabled",
        help: "Show suggested text in the colors of its language.",
        values: &["true", "false"],
    },
    Setting {
        key: "editor.inlineSuggest.triggerCommandOnProviderChange",
        title: "Editor · Inline Suggest: Trigger Command On Provider Change",
        help: "When an extension has something new, ask only for changes, and not for text at the cursor.",
        values: &["false", "true"],
    },
    Setting {
        key: "editor.dropIntoEditor.enabled",
        title: "Editor · Drop Into Editor",
        help: "Hold Shift to insert a file that you drop on text, instead of opening it.",
        values: &["true", "false"],
    },
    Setting {
        key: "editor.dropIntoEditor.showDropSelector",
        title: "Editor · Drop Into Editor: Show Drop Selector",
        help: "Show a button below what you dropped if there are other ways to insert it.",
        values: &["afterDrop", "never"],
    },
    Setting {
        key: "editor.quickSuggestions",
        title: "Editor · Quick Suggestions",
        help: "Show suggestions while you type in code, comments and strings: in a list, as grey text at the cursor, or not at all.",
        values: &[],
    },
    Setting {
        key: "editor.quickSuggestionsDelay",
        title: "Editor · Quick Suggestions Delay",
        help: "Milliseconds to wait after a key before suggestions come.",
        values: &["10", "0", "100", "250", "500", "1000"],
    },
    Setting {
        key: "editor.suggestOnTriggerCharacters",
        title: "Editor · Suggest On Trigger Characters",
        help: "Show suggestions after characters such as a dot.",
        values: &["true", "false"],
    },
    Setting {
        key: "editor.acceptSuggestionOnEnter",
        title: "Editor · Accept Suggestion On Enter",
        help: "Let Enter accept a suggestion, like Tab does. With smart, only if the suggestion changes the text.",
        values: &["on", "smart", "off"],
    },
    Setting {
        key: "editor.acceptSuggestionOnCommitCharacter",
        title: "Editor · Accept Suggestion On Commit Character",
        help: "Let characters such as a semicolon accept a suggestion before they are typed, if its extension says so.",
        values: &["true", "false"],
    },
    Setting {
        key: "editor.suggestSelection",
        title: "Editor · Suggest Selection",
        help: "Which suggestion to select first: the best one, the one you used last, or the one you used last after the same letters.",
        values: &["first", "recentlyUsed", "recentlyUsedByPrefix"],
    },
    Setting {
        key: "editor.tabCompletion",
        title: "Editor · Tab Completion",
        help: "Let Tab insert the best suggestion, and the next one if you press it again, or only expand snippets.",
        values: &["off", "on", "onlySnippets"],
    },
    Setting {
        key: "editor.snippetSuggestions",
        title: "Editor · Snippet Suggestions",
        help: "Where snippets are in the list of suggestions.",
        values: &["inline", "top", "bottom", "none"],
    },
    Setting {
        key: "editor.snippets.codeActions.enabled",
        title: "Editor · Snippets: Code Actions",
        help: "Offer snippets in Quick Fix: to put around selected text, or to start an empty file with.",
        values: &["true", "false"],
    },
    Setting {
        key: "editor.wordBasedSuggestions",
        title: "Editor · Word Based Suggestions",
        help: "Suggest words from open files if no extension has suggestions.",
        values: &[
            "offWithInlineSuggestions",
            "off",
            "currentDocument",
            "matchingDocuments",
            "allDocuments",
        ],
    },
    Setting {
        key: "editor.suggestFontSize",
        title: "Editor · Suggest Font Size",
        help: "Text size in the list of suggestions. With 0 it is that of the editor.",
        values: &["0", "11", "12", "13", "14", "16", "18", "20"],
    },
    Setting {
        key: "editor.suggestLineHeight",
        title: "Editor · Suggest Line Height",
        help: "Height of a row in the list of suggestions. With 0 it is that of the editor.",
        values: &["0", "18", "20", "22", "24", "28", "32"],
    },
    Setting {
        key: "editor.parameterHints.enabled",
        title: "Editor · Parameter Hints",
        help: "Show the parameters of a function while you type its arguments.",
        values: &["true", "false"],
    },
    Setting {
        key: "editor.parameterHints.cycle",
        title: "Editor · Parameter Hints: Cycle",
        help: "Go from the last variant of a function to the first one instead of closing the hints.",
        values: &["true", "false"],
    },
    Setting {
        key: "editor.suggest.insertMode",
        title: "Editor · Suggest Insert Mode",
        help: "Keep or replace a word’s suffix when accepting a completion.",
        values: &["insert", "replace"],
    },
    Setting {
        key: "editor.suggest.filterGraceful",
        title: "Editor · Suggest: Filter Graceful",
        help: "Accept small typos when suggestions are filtered.",
        values: &["true", "false"],
    },
    Setting {
        key: "editor.suggest.matchOnWordStartOnly",
        title: "Editor · Suggest: Match On Word Start Only",
        help: "The first letter has to start a word of the suggestion.",
        values: &["true", "false"],
    },
    Setting {
        key: "editor.suggest.localityBonus",
        title: "Editor · Suggest: Locality Bonus",
        help: "Prefer words that are close to the cursor.",
        values: &["false", "true"],
    },
    Setting {
        key: "editor.suggest.selectionMode",
        title: "Editor · Suggest: Selection Mode",
        help: "When a list that opens by itself has a selected suggestion.",
        values: &[
            "always",
            "never",
            "whenTriggerCharacter",
            "whenQuickSuggestion",
        ],
    },
    Setting {
        key: "editor.suggest.shareSuggestSelections",
        title: "Editor · Suggest: Share Suggest Selections",
        help: "Remember which suggestions you used in all windows and workspaces. Needs Suggest Selection.",
        values: &["false", "true"],
    },
    Setting {
        key: "editor.suggest.snippetsPreventQuickSuggestions",
        title: "Editor · Suggest: Snippets Prevent Quick Suggestions",
        help: "Do not show suggestions by themselves while you fill in a snippet.",
        values: &["false", "true"],
    },
    Setting {
        key: "editor.suggest.reopenOnDelete",
        title: "Editor · Suggest: Reopen On Delete",
        help: "Show the list again when you delete the text that closed it.",
        values: &["false", "true"],
    },
    Setting {
        key: "editor.suggest.preview",
        title: "Editor · Suggest: Preview",
        help: "Show what the selected suggestion adds as grey text at the cursor.",
        values: &["false", "true"],
    },
    Setting {
        key: "editor.suggest.showIcons",
        title: "Editor · Suggest: Show Icons",
        help: "Show an icon for each kind of suggestion.",
        values: &["true", "false"],
    },
    Setting {
        key: "editor.suggest.showStatusBar",
        title: "Editor · Suggest: Show Status Bar",
        help: "Show the keys for the selected suggestion under the list.",
        values: &["false", "true"],
    },
    Setting {
        key: "editor.suggest.showInlineDetails",
        title: "Editor · Suggest: Show Inline Details",
        help: "Show details such as types in the list instead of only in the panel next to it.",
        values: &["true", "false"],
    },
    Setting {
        key: "editor.suggest.fitWidthToDetails",
        title: "Editor · Suggest: Fit Width To Details",
        help: "Make the list wide enough for the details of its suggestions.",
        values: &["false", "true"],
    },
    Setting {
        key: "editor.suggest.showDeprecated",
        title: "Editor · Suggest: Show Deprecated",
        help: "Also suggest what should not be used any more.",
        values: &["true", "false"],
    },
    suggest_kind!("editor.suggest.showMethods", "Methods"),
    suggest_kind!("editor.suggest.showFunctions", "Functions"),
    suggest_kind!("editor.suggest.showConstructors", "Constructors"),
    suggest_kind!("editor.suggest.showFields", "Fields"),
    suggest_kind!("editor.suggest.showVariables", "Variables"),
    suggest_kind!("editor.suggest.showClasses", "Classes"),
    suggest_kind!("editor.suggest.showStructs", "Structs"),
    suggest_kind!("editor.suggest.showInterfaces", "Interfaces"),
    suggest_kind!("editor.suggest.showModules", "Modules"),
    suggest_kind!("editor.suggest.showProperties", "Properties"),
    suggest_kind!("editor.suggest.showEvents", "Events"),
    suggest_kind!("editor.suggest.showOperators", "Operators"),
    suggest_kind!("editor.suggest.showUnits", "Units"),
    suggest_kind!("editor.suggest.showValues", "Values"),
    suggest_kind!("editor.suggest.showConstants", "Constants"),
    suggest_kind!("editor.suggest.showEnums", "Enums"),
    suggest_kind!("editor.suggest.showEnumMembers", "Enum Members"),
    suggest_kind!("editor.suggest.showKeywords", "Keywords"),
    suggest_kind!("editor.suggest.showWords", "Words"),
    suggest_kind!("editor.suggest.showColors", "Colors"),
    suggest_kind!("editor.suggest.showCustomcolors", "Custom Colors"),
    suggest_kind!("editor.suggest.showFiles", "Files"),
    suggest_kind!("editor.suggest.showFolders", "Folders"),
    suggest_kind!("editor.suggest.showReferences", "References"),
    suggest_kind!("editor.suggest.showTypeParameters", "Type Parameters"),
    suggest_kind!("editor.suggest.showSnippets", "Snippets"),
    suggest_kind!("editor.suggest.showUsers", "Users"),
    suggest_kind!("editor.suggest.showIssues", "Issues"),
    Setting {
        key: "editor.links",
        title: "Editor · Links",
        help: "Underline links and open them with Ctrl+click or Cmd+click.",
        values: &["true", "false"],
    },
    several_places!(
        "editor.gotoLocation.multipleDefinitions",
        "Multiple Definitions",
        "Go to Definition"
    ),
    several_places!(
        "editor.gotoLocation.multipleDeclarations",
        "Multiple Declarations",
        "Go to Declaration"
    ),
    several_places!(
        "editor.gotoLocation.multipleTypeDefinitions",
        "Multiple Type Definitions",
        "Go to Type Definition"
    ),
    several_places!(
        "editor.gotoLocation.multipleImplementations",
        "Multiple Implementations",
        "Go to Implementations"
    ),
    several_places!(
        "editor.gotoLocation.multipleReferences",
        "Multiple References",
        "Go to References"
    ),
    other_command!(
        "editor.gotoLocation.alternativeDefinitionCommand",
        "Alternative Definition Command",
        "Go to Definition",
        REFERENCES_FIRST
    ),
    other_command!(
        "editor.gotoLocation.alternativeDeclarationCommand",
        "Alternative Declaration Command",
        "Go to Declaration",
        REFERENCES_FIRST
    ),
    other_command!(
        "editor.gotoLocation.alternativeTypeDefinitionCommand",
        "Alternative Type Definition Command",
        "Go to Type Definition",
        REFERENCES_FIRST
    ),
    other_command!(
        "editor.gotoLocation.alternativeImplementationCommand",
        "Alternative Implementation Command",
        "Go to Implementations",
        NOTHING_FIRST
    ),
    other_command!(
        "editor.gotoLocation.alternativeReferenceCommand",
        "Alternative Reference Command",
        "Go to References",
        NOTHING_FIRST
    ),
    Setting {
        key: "editor.definitionLinkOpensInPeek",
        title: "Editor · Definition Link Opens in Peek",
        help: "Show the definition below the line after a Ctrl+click or Cmd+click on a name.",
        values: &["false", "true"],
    },
    Setting {
        key: "editor.stablePeek",
        title: "Editor · Stable Peek",
        help: "Keep the peek view open after Escape and after a double-click in its preview.",
        values: &["false", "true"],
    },
    Setting {
        key: "editor.peekWidgetDefaultFocus",
        title: "Editor · Peek Widget Default Focus",
        help: "Start in the list of the peek view or in its preview.",
        values: &["tree", "editor"],
    },
    Setting {
        key: "editor.codeLens",
        title: "Editor · CodeLens",
        help: "Show extension actions above the code they apply to.",
        values: &["true", "false"],
    },
    Setting {
        key: "editor.inlayHints.enabled",
        title: "Editor · Inlay Hints",
        help: "Show type and parameter hints alongside your code. The other two show or hide them for as long as you hold down Ctrl and Alt, or Control and Option on a Mac.",
        values: &["on", "onUnlessPressed", "offUnlessPressed", "off"],
    },
    Setting {
        key: "editor.inlayHints.maximumLength",
        title: "Editor · Inlay Hints: Maximum Length",
        help: "Letters of all hints on one line before the rest is cut off. 0 never cuts.",
        values: &["43", "0", "20", "80", "120"],
    },
    Setting {
        key: "editor.inlayHints.padding",
        title: "Editor · Inlay Hints: Padding",
        help: "Leave a little space around inlay hints.",
        values: &["false", "true"],
    },
    Setting {
        key: "editor.hover.enabled",
        title: "Editor · Hover",
        help: "Show a hover over code always, never, or only while Ctrl or Cmd is down. It is Alt if Ctrl or Cmd adds cursors.",
        values: &["on", "off", "onKeyboardModifier"],
    },
    Setting {
        key: "editor.hover.delay",
        title: "Editor · Hover: Delay",
        help: "Milliseconds until a hover shows.",
        values: &["300", "0", "100", "500", "1000", "2000"],
    },
    Setting {
        key: "editor.hover.sticky",
        title: "Editor · Hover: Sticky",
        help: "Keep a hover while the mouse is over it.",
        values: &["true", "false"],
    },
    Setting {
        key: "editor.hover.hidingDelay",
        title: "Editor · Hover: Hiding Delay",
        help: "Milliseconds until a hover hides after the mouse left it. Only sticky hovers wait.",
        values: &["300", "0", "100", "500", "1000", "2000"],
    },
    Setting {
        key: "editor.hover.above",
        title: "Editor · Hover: Above",
        help: "Prefer hovers above the line if there is room.",
        values: &["true", "false"],
    },
    Setting {
        key: "editor.hover.showLongLineWarning",
        title: "Editor · Hover: Show Long Line Warning",
        help: "Tell in a hover why a very long line has no colors.",
        values: &["true", "false"],
    },
    Setting {
        key: "editor.lightbulb.enabled",
        title: "Editor · Lightbulb",
        help: "Show a lightbulb where fixes and other code actions wait: beside code only, always or never.",
        values: &["onCode", "on", "off"],
    },
    Setting {
        key: "editor.codeActionWidget.showHeaders",
        title: "Editor · Code Action Widget: Show Headers",
        help: "Put fixes, refactorings and other code actions into groups with a title.",
        values: &["true", "false"],
    },
    Setting {
        key: "editor.codeActionWidget.includeNearbyQuickFixes",
        title: "Editor · Code Action Widget: Include Nearby Quick Fixes",
        help: "Also offer fixes for the nearest problem on the line if the cursor is beside it.",
        values: &["true", "false"],
    },
    Setting {
        key: "testing.automaticallyOpenTestResults",
        title: "Testing · Automatically Open Test Results",
        help: "Show the results in the panel when a run starts or when a test fails, or show Testing when a run starts.",
        values: &[
            "openOnTestStart",
            "openOnTestFailure",
            "openExplorerOnTestStart",
            "neverOpen",
        ],
    },
    Setting {
        key: "testing.automaticallyOpenPeekView",
        title: "Testing · Automatically Open Peek View",
        help: "Show the message of a test that fails below its line in the editor.",
        values: &["never", "failureInVisibleDocument", "failureAnywhere"],
    },
    Setting {
        key: "testing.automaticallyOpenPeekViewDuringAutoRun",
        title: "Testing · Automatically Open Peek View During Auto Run",
        help: "Also show messages below their line during a continuous run.",
        values: &["false", "true"],
    },
    Setting {
        key: "testing.resultsView.layout",
        title: "Testing · Results View Layout",
        help: "Choose the side for the tree in Test Results.",
        values: &["treeRight", "treeLeft"],
    },
    Setting {
        key: "testing.gutterEnabled",
        title: "Testing · Gutter Enabled",
        help: "Show tests beside the line numbers of their file.",
        values: &["true", "false"],
    },
    Setting {
        key: "testing.defaultGutterClickAction",
        title: "Testing · Default Gutter Click Action",
        help: "What a click on a test beside the line numbers does: run it, debug it, run it with coverage or open its menu.",
        values: &["run", "debug", "runWithCoverage", "contextMenu"],
    },
    Setting {
        key: "testing.showAllMessages",
        title: "Testing · Show All Messages",
        help: "Show the messages of all test runs behind their lines, not only those of the last one.",
        values: &["false", "true"],
    },
    Setting {
        key: "testing.countBadge",
        title: "Testing · Count Badge",
        help: "Which tests of the last run the number at the Testing icon counts.",
        values: &["failed", "off", "passed", "skipped"],
    },
    Setting {
        key: "testing.followRunningTest",
        title: "Testing · Follow Running Test",
        help: "Select the test that runs in Testing, or the closed group around it.",
        values: &["false", "true"],
    },
    Setting {
        key: "testing.alwaysRevealTestOnStateChange",
        title: "Testing · Always Reveal Test on State Change",
        help: "Open the groups around the test that runs, if Testing follows it.",
        values: &["false", "true"],
    },
    Setting {
        key: "testing.saveBeforeTest",
        title: "Testing · Save Before Test",
        help: "Save all files with changes before tests run.",
        values: &["true", "false"],
    },
    Setting {
        key: "testing.showCoverageInExplorer",
        title: "Testing · Show Coverage in Explorer",
        help: "Show how much of each file and folder the tests ran in Explorer.",
        values: &["true", "false"],
    },
    Setting {
        key: "testing.displayedCoveragePercent",
        title: "Testing · Displayed Coverage Percent",
        help: "Count statements, functions and branches together, only statements, or the lowest of the three.",
        values: &["totalCoverage", "statement", "minimum"],
    },
    Setting {
        key: THRESHOLDS,
        title: "Testing · Coverage Bar Thresholds",
        help: "From how many percent on the bars of test coverage are red, yellow and green.",
        values: &[],
    },
    Setting {
        key: "testing.coverageToolbarEnabled",
        title: "Testing · Coverage Toolbar Enabled",
        help: "Show a toolbar above files with test coverage.",
        values: &["false", "true"],
    },
    Setting {
        key: "testing.coverageMinimapEnabled",
        title: "Testing · Coverage Minimap Enabled",
        help: "Show in the minimap which lines the tests ran.",
        values: &["true", "false"],
    },
    Setting {
        key: "debug.openDebug",
        title: "Debug · Open Debug",
        help: "Choose when the Run and Debug view opens automatically.",
        values: &[
            "openOnDebugBreak",
            "openOnSessionStart",
            "openOnFirstSessionStart",
            "neverOpen",
        ],
    },
    Setting {
        key: "debug.toolBarLocation",
        title: "Debug · Tool Bar Location",
        help: "Float the controls above the editor, dock them in Run and Debug, put them in the title bar or hide them.",
        values: &["floating", "docked", "commandCenter", "hidden"],
    },
    Setting {
        key: "debug.showInStatusBar",
        title: "Debug · Show in Status Bar",
        help: "Choose when the debug configuration picker appears in the status bar.",
        values: &["onFirstSessionStart", "always", "never"],
    },
    Setting {
        key: "debug.enableStatusBarColor",
        title: "Debug · Enable Status Bar Color",
        help: "Use the theme’s debugging colors during a debug session.",
        values: &["true", "false"],
    },
    Setting {
        key: "debug.internalConsoleOptions",
        title: "Debug · Internal Console Options",
        help: "Choose when to open the Debug Console. A launch configuration can override this setting.",
        values: &["openOnFirstSessionStart", "openOnSessionStart", "neverOpen"],
    },
    Setting {
        key: "debug.console.closeOnEnd",
        title: "Debug · Console · Close on End",
        help: "Hide the Debug Console when the last session ends. Its output remains available.",
        values: &["false", "true"],
    },
    Setting {
        key: "debug.console.wordWrap",
        title: "Debug · Console · Word Wrap",
        help: "Wrap long lines in the Debug Console. Turn off to scroll sideways.",
        values: &["true", "false"],
    },
    Setting {
        key: "debug.console.collapseIdenticalLines",
        title: "Debug · Console · Collapse Identical Lines",
        help: "Show a line that a program repeats once, with a number beside it.",
        values: &["true", "false"],
    },
    Setting {
        key: "debug.console.historySuggestions",
        title: "Debug · Console · History Suggestions",
        help: "Suggest what you typed in the Debug Console before, together with the suggestions of the debugger.",
        values: &["true", "false"],
    },
    Setting {
        key: "debug.console.acceptSuggestionOnEnter",
        title: "Debug · Console · Accept Suggestion on Enter",
        help: "Enter takes the suggestion. When off, it evaluates what you typed, and Tab takes the suggestion.",
        values: &["off", "on"],
    },
    Setting {
        key: "debug.inlineValues",
        title: "Debug · Inline Values",
        help: "Show values beside source lines while paused. Auto uses language providers. On also matches local variable names.",
        values: &["auto", "on", "off"],
    },
    Setting {
        key: "debug.showVariableTypes",
        title: "Debug · Show Variable Types",
        help: "Show the type of each value in Variables and Watch.",
        values: &["false", "true"],
    },
    Setting {
        key: "debug.autoExpandLazyVariables",
        title: "Debug · Auto Expand Lazy Variables",
        help: "Show values that a debugger finds only when asked, such as getters. Auto does so when the editor is set up for a screen reader.",
        values: &["auto", "on", "off"],
    },
    Setting {
        key: "debug.allowBreakpointsEverywhere",
        title: "Debug · Allow Breakpoints Everywhere",
        help: "Set breakpoints in any file. Otherwise the language of the file needs a debugger.",
        values: &["false", "true"],
    },
    Setting {
        key: "debug.gutterMiddleClickAction",
        title: "Debug · Gutter Middle Click Action",
        help: "Choose what a click with the middle mouse button adds beside a line without a breakpoint.",
        values: &[
            "logpoint",
            "conditionalBreakpoint",
            "triggeredBreakpoint",
            "none",
        ],
    },
    Setting {
        key: "debug.breakpointsView.presentation",
        title: "Debug · Breakpoints View · Presentation",
        help: "Show the breakpoints of files in one list, or as a tree with a row for each file.",
        values: &["list", "tree"],
    },
    Setting {
        key: "debug.disassemblyView.showSourceCode",
        title: "Debug · Disassembly View · Show Source Code",
        help: "Show lines of code above their instructions in the Disassembly view.",
        values: &["true", "false"],
    },
    Setting {
        key: "debug.showSubSessionsInToolBar",
        title: "Debug · Show Sub Sessions in Tool Bar",
        help: "List sub-sessions in the debug toolbar, and stop them alone. Otherwise the toolbar only knows their parent.",
        values: &["false", "true"],
    },
    Setting {
        key: "debug.hideLauncherWhileDebugging",
        title: "Debug · Hide Launcher While Debugging",
        help: "Hide the button and the list for a new program in the title of Run and Debug while a program runs.",
        values: &["false", "true"],
    },
    Setting {
        key: "debug.terminal.clearBeforeReusing",
        title: "Debug · Terminal · Clear Before Reusing",
        help: "Clear the terminal of a program before the next start uses it.",
        values: &["false", "true"],
    },
    Setting {
        key: "debug.showBreakpointsInOverviewRuler",
        title: "Debug · Show Breakpoints in Overview Ruler",
        help: "Mark the lines with breakpoints beside the scroll bar.",
        values: &["false", "true"],
    },
    Setting {
        key: "debug.focusEditorOnBreak",
        title: "Debug · Focus Editor on Break",
        help: "Move the focus to the editor when a program stops.",
        values: &["true", "false"],
    },
    Setting {
        key: "debug.focusWindowOnBreak",
        title: "Debug · Focus Window on Break",
        help: "Bring the window to the front when a program stops.",
        values: &["true", "false"],
    },
    Setting {
        key: "debug.openExplorerOnEnd",
        title: "Debug · Open Explorer on End",
        help: "Show the Explorer in the side bar after the last program ends.",
        values: &["false", "true"],
    },
    Setting {
        key: "debug.closeReadonlyTabsOnEnd",
        title: "Debug · Close Read-only Tabs on End",
        help: "Close the tabs with source from the debugger when its program ends.",
        values: &["false", "true"],
    },
    Setting {
        key: "debug.saveBeforeStart",
        title: "Debug · Save Before Start",
        help: "Choose which changed editors to save before a program starts. Untitled counts only for the active editor.",
        values: &[
            "allEditorsInActiveGroup",
            "nonUntitledEditorsInActiveGroup",
            "none",
        ],
    },
    Setting {
        key: "debug.onTaskErrors",
        title: "Debug · On Task Errors",
        help: "Choose what happens when the task before a program fails.",
        values: &["prompt", "debugAnyway", "showErrors", "abort"],
    },
    Setting {
        key: "debug.hideSlowPreLaunchWarning",
        title: "Debug · Hide Slow Pre-Launch Warning",
        help: "Say nothing when the task before a program takes longer than ten seconds.",
        values: &["false", "true"],
    },
    Setting {
        key: "debug.confirmOnExit",
        title: "Debug · Confirm on Exit",
        help: "Ask before a window closes or shows something else while its programs run.",
        values: &["never", "always"],
    },
    Setting {
        key: "debug.showInlineBreakpointCandidates",
        title: "Debug · Show Inline Breakpoint Candidates",
        help: "While debugging, show the other places on a line with a breakpoint where the debugger can stop.",
        values: &["true", "false"],
    },
    Setting {
        key: "git.blame.statusBarItem.enabled",
        title: "Git · Blame in Status Bar",
        help: "Show who last changed the current line. Click the author to open the commit diff.",
        values: &["true", "false"],
    },
    Setting {
        key: "git.blame.editorDecoration.enabled",
        title: "Git · Blame in Editor",
        help: "Show the commit subject, author and age at the end of the current line.",
        values: &["false", "true"],
    },
    Setting {
        key: "git.blame.ignoreWhitespace",
        title: "Git · Ignore Whitespace in Blame",
        help: "Look through whitespace-only changes when identifying a line’s author.",
        values: &["false", "true"],
    },
    Setting {
        key: "scm.diffDecorations",
        title: "Source Control · Diff Decorations",
        help: "Show line changes in the editor gutter, the overview ruler, the minimap, or all of them.",
        values: &["all", "gutter", "overview", "minimap", "none"],
    },
    Setting {
        key: "editor.multiCursorModifier",
        title: "Editor · Multi Cursor Modifier",
        help: "The key that adds a cursor with a click. With Ctrl or Cmd, Alt and a click open links and definitions.",
        values: &["alt", "ctrlCmd"],
    },
    Setting {
        key: "editor.columnSelection",
        title: "Editor · Column Selection",
        help: "Select columns with the mouse, and with Shift and the arrow keys.",
        values: &["false", "true"],
    },
    Setting {
        key: "editor.dragAndDrop",
        title: "Editor · Drag and Drop",
        help: "Move selected text with the mouse. Ctrl, or Option on macOS, copies it.",
        values: &["true", "false"],
    },
    Setting {
        key: "editor.doubleClickSelectsBlock",
        title: "Editor · Double Click Selects Block",
        help: "A double-click beside a bracket or a quote selects the text inside.",
        values: &["true", "false"],
    },
    Setting {
        key: "editor.mouseMiddleClickAction",
        title: "Editor · Mouse Middle Click Action",
        help: "What the middle button does. By default it selects columns.",
        values: &["default", "openLink", "ctrlLeftClick"],
    },
    Setting {
        key: "editor.scrollOnMiddleClick",
        title: "Editor · Scroll on Middle Click",
        help: "The middle button scrolls towards the mouse, until the next click.",
        values: &["false", "true"],
    },
    Setting {
        key: "editor.roundedSelection",
        title: "Editor · Rounded Selection",
        help: "Round the corners of selected text.",
        values: &["true", "false"],
    },
    Setting {
        key: "editor.selectionHighlight",
        title: "Editor · Selection Highlight",
        help: "Mark other places with the selected text.",
        values: &["true", "false"],
    },
    Setting {
        key: "editor.selectionHighlightMultiline",
        title: "Editor · Selection Highlight Multiline",
        help: "Mark them also if the selected text has more than one line.",
        values: &["false", "true"],
    },
    Setting {
        key: "editor.selectedTextMatchMode",
        title: "Editor · Selected Text Match Mode",
        help: "How marks and commands that add occurrences compare text. By default they do the same as the find box.",
        values: &["findOptions", "caseSensitive", "caseInsensitive"],
    },
    Setting {
        key: "editor.find.seedSearchStringFromSelection",
        title: "Editor · Find · Seed Search String from Selection",
        help: "Put the selected text or the word at the cursor into the find box when it opens. With selection only selected text counts.",
        values: &["always", "selection", "never"],
    },
    Setting {
        key: "editor.find.findOnType",
        title: "Editor · Find · Find on Type",
        help: "Search while you type. Otherwise Enter starts the search.",
        values: &["true", "false"],
    },
    Setting {
        key: "editor.find.cursorMoveOnType",
        title: "Editor · Find · Cursor Move on Type",
        help: "Go to the first match while you type in the find box.",
        values: &["true", "false"],
    },
    Setting {
        key: "editor.find.autoFindInSelection",
        title: "Editor · Find · Auto Find in Selection",
        help: "Search only in the selected text when the find box opens. With multiline this needs a selection of more than one line.",
        values: &["never", "always", "multiline"],
    },
    Setting {
        key: "editor.find.loop",
        title: "Editor · Find · Loop",
        help: "Go on from the other end of the file after the last or the first match.",
        values: &["true", "false"],
    },
    Setting {
        key: "editor.find.closeOnResult",
        title: "Editor · Find · Close on Result",
        help: "Close the find box when Enter or a shortcut has gone to a match from it.",
        values: &["false", "true"],
    },
    Setting {
        key: "editor.find.addExtraSpaceOnTop",
        title: "Editor · Find · Add Extra Space on Top",
        help: "Leave room above the first line while the find box is open, so that it can move out from under it.",
        values: &["true", "false"],
    },
    #[cfg(target_os = "macos")]
    Setting {
        key: "editor.find.globalFindClipboard",
        title: "Editor · Find · Global Find Clipboard",
        help: "Share the text in the find box with other apps through the find clipboard.",
        values: &["false", "true"],
    },
    Setting {
        key: "editor.find.history",
        title: "Editor · Find · History",
        help: "Keep the texts you searched for when you open the workspace again.",
        values: &["workspace", "never"],
    },
    Setting {
        key: "editor.find.replaceHistory",
        title: "Editor · Find · Replace History",
        help: "Keep the replacements you typed when you open the workspace again.",
        values: &["workspace", "never"],
    },
    Setting {
        key: "editor.smartSelect.selectLeadingAndTrailingWhitespace",
        title: "Editor · Smart Select · Leading and Trailing Whitespace",
        help: "Expand Selection stops at whole lines with and without the space around them.",
        values: &["true", "false"],
    },
    Setting {
        key: "editor.smartSelect.selectSubwords",
        title: "Editor · Smart Select · Subwords",
        help: "Expand Selection stops at parts of a word, such as foo in fooBar.",
        values: &["true", "false"],
    },
    Setting {
        key: "editor.colorDecorators",
        title: "Editor · Color Decorators",
        help: "Show a box with the color before each color in the text.",
        values: &["true", "false"],
    },
    Setting {
        key: "editor.colorDecoratorsActivatedOn",
        title: "Editor · Color Decorators: Activated On",
        help: "What opens the color picker: resting the mouse on a color, a click on its box, or both.",
        values: &["clickAndHover", "hover", "click"],
    },
    Setting {
        key: "editor.colorDecoratorsLimit",
        title: "Editor · Color Decorators: Limit",
        help: "How many colors of a file have a box.",
        values: &["500", "100", "1000", "5000"],
    },
    Setting {
        key: "editor.defaultColorDecorators",
        title: "Editor · Default Color Decorators",
        help: "Find colors as in CSS in any file: if no extension knows its colors, always, or never.",
        values: &["auto", "always", "never"],
    },
];

use host::Preference;
use settings::{Action, Page, Scope};

/// Its value has one choice for each kind of text.
const QUICK: &str = "editor.quickSuggestions";
const THRESHOLDS: &str = "testing.coverageBarThresholds";

/// One list. A chain of this many iterators needs megabytes of stack without
/// optimization, and the threads of tests have two.
struct All(Vec<Preference>);

impl All {
    fn chain(mut self, more: impl IntoIterator<Item = Preference>) -> Self {
        self.0.extend(more);
        self
    }
}

pub(in crate::workbench) fn native() -> impl Iterator<Item = Preference> {
    let own = SETTINGS
        .iter()
        .map(|setting| {
            let choices: Vec<Value> = setting
                .values
                .iter()
                .map(|raw| serde_json::from_str(raw).unwrap_or_else(|_| json!(raw)))
                .collect();
            Preference {
                key: setting.key.into(),
                title: setting.title.into(),
                help: setting.help.into(),
                default: choices
                    .first()
                    .cloned()
                    .unwrap_or_else(|| match setting.key {
                        "files.exclude" | "search.exclude" => {
                            workspace::Excludes::defaults(setting.key == "search.exclude")
                        }
                        "explorer.autoRevealExclude" => {
                            json!({"**/node_modules": true, "**/bower_components": true})
                        }
                        "explorer.fileNesting.patterns" => {
                            workspace::tree::Nesting::defaults().into()
                        }
                        QUICK => {
                            json!({"other": "offWhenInlineCompletions", "comments": "off", "strings": "off"})
                        }
                        "editor.unicodeHighlight.allowedLocales" => {
                            json!({"_os": true, "_vscode": true})
                        }
                        THRESHOLDS => json!({"red": 0, "yellow": 60, "green": 90}),
                        _ => json!({}),
                    }),
                kind: if choices.is_empty() {
                    "object"
                } else {
                    "native"
                }
                .into(),
                collection: choices.is_empty().then(|| {
                    match setting.key {
                        "explorer.fileNesting.patterns" => settings::collection::text_schema(),
                        QUICK => settings::collection::choice_schema(
                            &["other", "comments", "strings"],
                            &["on", "inline", "off", "offWhenInlineCompletions"],
                        ),
                        THRESHOLDS => {
                            settings::collection::percent_schema(&["red", "yellow", "green"])
                        }
                        _ => settings::collection::exclude_schema(),
                    }
                }),
                choices,
                scope: if setting.key.starts_with("editor.") {
                    "language-overridable"
                } else {
                    "window"
                }
                .into(),
                ..Default::default()
            }
        });
    All(own.collect())
        .chain(file_settings::preferences())
        .chain(frame::border::preferences())
        .chain(sites::preferences())
        .chain(crate::workbench::trust::preferences())
        .chain(terminals::profiles::preferences())
        .chain(terminals::preferences::preferences())
        .chain(fonts::preferences())
        .chain(sash::preferences())
        .chain(grips::preferences())
        .chain(crate::workbench::system_look::preferences())
        .chain(tip_delay::preferences())
        .chain(tree_lines::preferences())
        .chain(paste_choices::preferences())
        .chain(detection::preferences())
        .chain(inline::preferences())
        .chain(scrolling::preferences())
        .chain(developer::screencast::preferences())
        .chain(lines::preferences())
        .chain(selecting::preferences())
        .chain(diff::options::preferences())
        .chain(scm_gutter::preferences())
        .chain(notebook::preferences())
        .chain(crate::workbench::source_control::change_preferences())
        .chain(crate::workbench::source_control::git_preferences())
        .chain(local_history::preferences())
        .chain(settings::other_preferences())
        .chain(settings::more_preferences())
        .chain(settings::files::preferences())
        .chain(crate::workbench::source_control::merge::options::preferences())
        .chain(crate::workbench::repl::preferences())
        .chain(crate::workbench::signals::preferences())
        .chain(crate::workbench::accessible_view::preferences())
        .chain(crate::workbench::reading::preferences())
        .chain(crate::workbench::updates::preferences())
        .chain(crate::workbench::developer::report::preferences())
        .chain(crate::workbench::gallery::rules::preferences())
        .0
        .into_iter()
        .map(|mut row| {
            settings::registered::apply(&mut row);
            locale::describe(&mut row);
            row
        })
}

#[test]
fn native_settings_keep_exclusion_maps_and_editor_choices_in_their_scopes() {
    let rows: Vec<_> = native().collect();
    let get = |key: &str| rows.iter().find(|item| item.key == key).unwrap();
    // A workspace can't make the editor send the installed IDs.
    for key in ["autoCheckUpdates", "autoUpdate", "autoUpdateDelay"] {
        assert_eq!(get(&format!("extensions.{key}")).scope, "application");
    }
    // Nor can it decide what runs before it is trusted.
    let support = get(crate::host::restricted::SUPPORT);
    assert_eq!(support.scope, "application");
    // Nor which ones can be installed, and how.
    for (key, default) in [
        ("allowed", json!("*")),
        ("verifySignature", json!(true)),
        ("requestTimeout", json!(60_000)),
    ] {
        let row = get(&format!("extensions.{key}"));
        assert_eq!((&*row.scope, &row.default), ("application", &default));
    }
    assert_eq!(get("extensions.autoRestart").scope, "window");
    for key in ["files.exclude", "search.exclude"] {
        assert_eq!(get(key).kind, "object");
        assert_eq!(
            get(key)
                .collection
                .as_ref()
                .unwrap()
                .entry
                .as_ref()
                .unwrap()
                .kind,
            "boolean"
        );
        assert_eq!(
            get(key).default[if key == "files.exclude" {
                "**/.git"
            } else {
                "**/target"
            }],
            true
        );
        assert!(get(key).choices.is_empty());
        assert_eq!(get(key).scope, "resource");
    }
    for key in ["editor.minimap.enabled", "editor.stickyScroll.enabled"] {
        assert_eq!(get(key).scope, "language-overridable");
        assert_eq!(get(key).default, true);
        assert_eq!(get(key).choices, [json!(true), json!(false)]);
    }
}

fn label(value: &Value) -> String {
    if value.is_object()
        || value
            .as_array()
            .is_some_and(|list| !list.iter().all(Value::is_number))
    {
        return "Edit in JSON".into();
    }
    let text = settings::text(value);
    match text.as_str() {
        "\n" => "LF".into(),
        "\r\n" => "CRLF".into(),
        "true" if value.is_boolean() => say("On").into(),
        "false" if value.is_boolean() => say("Off").into(),
        "" if value.is_null() => say("Not set").into(),
        "" => "Empty string".into(),
        "[]" => "Off".into(),
        "[80]" => "80".into(),
        "[100]" => "100".into(),
        "[120]" => "120".into(),
        "[80,120]" => "80 and 120".into(),
        "afterDelay" => "After Delay".into(),
        "onFocusChange" => "On Focus Change".into(),
        "onWindowChange" => "On Window Change".into(),
        "onHover" => "On Hover".into(),
        _ => text
            .chars()
            .take(120)
            .map(|c| if c.is_control() { ' ' } else { c })
            .collect(),
    }
}

fn button(
    id: &'static str,
    index: usize,
    title: impl Into<SharedString>,
    action: Action,
    active: bool,
    cx: &mut Context<Workbench>,
) -> impl IntoElement {
    let p = theme::palette(cx);
    let title = title.into();
    div()
        .id((id, index))
        .named(Role::Button, title.clone())
        .aria_selected(active)
        .min_w_0()
        .cursor_pointer()
        .text_size(px(12.))
        .px(px(9.))
        .py(px(3.))
        .rounded(px(2.))
        .map(|s| match active {
            true => s.filled(p).outlined(p),
            false => {
                let p = theme::field(cx, "settings.dropdown", p);
                s.field(p).lined(p.edge)
            }
        })
        .hover(move |s| s.bg(rgb(if active { p.button_hover } else { p.hover })))
        .child(div().truncate().child(title))
        .on_click(cx.listener(move |app, _, w, cx| {
            cx.stop_propagation();
            app.preference_action(action.clone(), w, cx);
        }))
}

fn option(item: &Preference, index: usize) -> String {
    item.labels
        .get(index)
        .filter(|v| !v.is_empty())
        .cloned()
        .unwrap_or_else(|| label(&item.choices[index]))
}

/// What a setting shows that an administrator fixes: its value, and why it
/// can't change.
fn managed_controls(
    app: &Workbench,
    index: usize,
    value: String,
    cx: &mut Context<Workbench>,
) -> Div {
    let p = theme::palette(cx);
    let sign = app.product_icons.get("briefcase", icons::drawn('\u{eaac}'));
    let note = row()
        .id(("managed", index))
        .named(
            Role::Note,
            "Managed by your organization; setting value not applied",
        )
        .gap(px(4.))
        .child(icon(sign, 14., p.dim))
        .child(div().text_color(rgb(p.dim)).child(say(managed::TITLE)))
        .tooltip_show_delay(tip_delay::delay())
        .tooltip(|w, cx| Tooltip::new(say(managed::TIP)).build(w, cx))
        .tooltip_show_delay(tip_delay::delay());
    row()
        .gap(px(10.))
        .min_w_0()
        .overflow_hidden()
        .text_size(px(12.))
        .child(
            div()
                .min_w_0()
                .truncate()
                .px(px(9.))
                .py(px(3.))
                .rounded(px(2.))
                .field(theme::field(cx, "settings.dropdown", p))
                .opacity(0.6)
                .child(value),
        )
        .child(note)
        .child(
            div()
                .id(("managed-all", index))
                .link("View policy settings", cx)
                .flex_none()
                .cursor_pointer()
                .text_color(rgb(p.link))
                .child(say("View policy settings"))
                .on_click(cx.listener(|app, _, w, cx| {
                    cx.stop_propagation();
                    app.preference_action(Action::Managed, w, cx);
                })),
        )
}

fn setting_row(
    app: &Workbench,
    page: &Page,
    index: usize,
    cx: &mut Context<Workbench>,
) -> Stateful<Div> {
    let p = theme::palette(cx);
    let item = &page.rows[index];
    let managed = app.settings.policies.get(&item.key).is_some();
    let slot = page.scope.slot(&app.settings, &item.key, &page.language);
    let slot = slot.filter(|_| !managed);
    let (effective, source) =
        page.scope
            .effective(&app.settings, item, &page.language, &app.workspace.project);
    let current = slot.unwrap_or(effective);
    let mut controls = row().gap(px(4.)).min_w_0().overflow_hidden();
    if managed {
        let choice = item.choices.iter().position(|value| value == current);
        let value = choice.map_or_else(
            || match current {
                Value::Object(_) => current.to_string().chars().take(120).collect(),
                _ => label(current),
            },
            |choice| option(item, choice),
        );
        controls = managed_controls(app, index, value, cx);
    } else if item.kind == "native" && item.choices.len() <= 6 && item.key != "files.encoding" {
        for (i, value) in item.choices.iter().enumerate() {
            controls = controls.child(button(
                "native-option",
                i,
                option(item, i),
                Action::Quick(
                    index,
                    i,
                    item.key.clone(),
                    page.scope.clone(),
                    page.language.clone(),
                ),
                current == value,
                cx,
            ));
        }
    } else {
        let display = if item.kind == "terminal-profile" {
            format!("{}   ▾", current.as_str().unwrap_or("System Default"))
        } else if item.kind == "json" {
            say("Edit in settings.json").into()
        } else if item.collection.is_some() {
            if item.kind == "array" {
                "Edit List…"
            } else {
                "Edit Properties…"
            }
            .into()
        } else {
            let text = item
                .choices
                .iter()
                .position(|v| v == current)
                .map_or_else(|| label(current), |i| option(item, i));
            if item.choices.is_empty() {
                format!("{text}   ·   {}", say("Edit"))
            } else {
                format!("{text}   ▾")
            }
        };
        controls = controls.child(button(
            "edit",
            index,
            display,
            Action::Edit(index),
            false,
            cx,
        ));
    }
    if slot.is_some() {
        controls = controls.child(button(
            "reset",
            index,
            say("Reset"),
            Action::Reset(index),
            false,
            cx,
        ));
    }
    if page.shares(app, item) {
        let on = app.applies_everywhere(&item.key);
        controls = controls.child(button(
            "everywhere",
            index,
            say("Apply Setting to all Profiles"),
            Action::Everywhere(item.key.clone(), !on),
            on,
            cx,
        ));
    }
    let mut hint = if item.kind == "object" {
        "Edit individual properties and review inherited values".into()
    } else if item.kind == "json" || item.collection.is_some() {
        format!("Source · {source}")
    } else if page.language.starts_with('[') {
        format!(
            "Group · {}    From {source}    Single-language settings take priority",
            label(effective)
        )
    } else {
        format!(
            "Effective · {}    From {source}    Default · {}",
            label(effective),
            label(page.scope.usual(&app.settings, item, &page.language))
        )
    };
    if !item.owner.is_empty() {
        hint.push_str(&format!("    {}", item.owner));
    }
    let menu = {
        let key = app.page_label(settings::keys::MENU, cx);
        let tip = match &*key {
            "" => say("More Actions...").into(),
            key => format!("{} ({key})", say("More Actions...")),
        };
        let gear = app.product_icons.get("settings-gear", icons::SETTINGS_GEAR);
        tool_button(("setting-menu", index), tip, cx)
            .child(icon(gear, 16., p.text))
            .on_click(cx.listener(move |app, event: &gpui::ClickEvent, w, cx| {
                cx.stop_propagation();
                app.setting_menu(index, event.position(), w, cx);
            }))
    };
    let notes = app.setting_notes(page, item);
    let title = if item.owner.is_empty() {
        format!("{}    {}", item.title, item.key)
    } else {
        format!("{}   ·   {}", item.title, item.key)
    };
    let marked = theme::line(cx, "settings.modifiedItemIndicator");
    let over = theme::line(cx, "settings.rowHoverBackground");
    col()
        .id(("preference", index))
        .named(
            Role::TreeItem,
            roles::words([
                &*item.title,
                &label(current),
                if managed { managed::TITLE } else { "" },
                &notes.spoken(),
                &item.help,
            ]),
        )
        .aria_position_in_set(index)
        .aria_selected(index == page.selected)
        .follows(index == page.selected, app)
        .h(px(111.))
        .w_full()
        .min_w_0()
        .overflow_hidden()
        .gap(px(4.))
        .px(px(12.))
        .py(px(8.))
        .border_l_2()
        .when(slot.is_some(), |s| s.border_color(marked))
        .when(index == page.selected, |s| {
            s.bg(theme::line(cx, "settings.focusedRowBackground"))
                .when(app.has_keyboard(&page.focus), |s| {
                    s.lined(theme::ink(cx, "settings.focusedRowBorder", 0, 0))
                })
        })
        .hover(move |s| s.bg(over).dashed(p))
        .group("setting")
        .relative()
        .on_mouse_down(
            gpui::MouseButton::Right,
            cx.listener(move |app, event: &gpui::MouseDownEvent, w, cx| {
                cx.stop_propagation();
                app.setting_menu(index, event.position, w, cx);
            }),
        )
        .on_click(cx.listener(move |app, event: &gpui::ClickEvent, w, cx| {
            app.preference_action(
                if event.click_count() > 1 {
                    Action::Edit(index)
                } else {
                    Action::Select(index)
                },
                w,
                cx,
            )
        }))
        .child(
            row()
                .min_w_0()
                .gap(px(8.))
                .mr(px(28.))
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(theme::color(
                            cx,
                            "settings.headerForeground",
                            p.editor,
                            p.bright,
                        )))
                        .child(title),
                )
                .children(notes::render(app, &notes, &item.key, index, cx)),
        )
        .child(
            div()
                .truncate()
                .text_size(px(12.))
                .child(item.help.replace('\n', " ")),
        )
        .child(controls)
        .child(
            div()
                .truncate()
                .text_size(px(11.))
                .text_color(rgb(p.dim))
                .child(hint),
        )
        .child(
            div()
                .absolute()
                .top(px(5.))
                .right(px(8.))
                .when(index != page.selected, |s| {
                    s.invisible().group_hover("setting", |s| s.visible())
                })
                .child(menu),
        )
}

impl Workbench {
    pub(super) fn preferences_view(
        &self,
        page: &Page,
        width: f32,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let p = theme::palette(cx);
        let project = &self.workspace.project;
        let room = width >= settings::toc::NARROW;
        if page.contents.room.replace(room) != room {
            let app = cx.entity();
            cx.defer(move |cx| {
                app.update(cx, |app, cx| {
                    app.refresh_preferences(cx);
                    cx.notify();
                })
            });
        }
        let mut area = col()
            .id("preferences")
            .key_context(page_keys::CONTEXT)
            .rows("Settings", page.rows.len())
            .track_focus(&page.focus)
            .flex_1()
            .min_h_0()
            .min_w_0()
            .overflow_hidden()
            .px(px(18.))
            .py(px(15.))
            .gap(px(9.))
            .text_size(px(13.));
        if !page.notice.is_empty() {
            area = area.child(
                div()
                    .text_color(rgb(p.link))
                    .child(translated(page.notice.clone())),
            );
        }
        if let Some(draft) = &page.draft {
            let item = &draft.item;
            if !page.rows.contains(item) {
                return area
                    .child("This setting or its schema changed. Review the setting again.")
                    .child(button(
                        "cancel-pref",
                        0,
                        say("Back"),
                        Action::Cancel,
                        false,
                        cx,
                    ));
            }
            let mut content = col()
                .id("preference-details")
                .gap(px(10.))
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .child(
                    div()
                        .text_size(px(18.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(item.title.clone()),
                )
                .child(format!("{}     {}", item.key, item.owner))
                .child(format!(
                    "{}    {}",
                    draft.scope.label(project),
                    draft.language
                ))
                .child(div().text_color(rgb(p.dim)).child(item.help.clone()));
            if let Some(list) = &draft.collection {
                return area.child(components::render(self, content, page, item, list, cx));
            }
            if item.collection.is_none()
                && item.kind != "json"
                && draft.language.starts_with('[')
                && draft.language == page.language
                && draft.scope == page.scope
            {
                content = content.child("Current values by language");
                for id in page.members() {
                    let (value, source) = draft.scope.effective(&self.settings, item, id, project);
                    content = content.child(
                        div()
                            .text_color(rgb(p.dim))
                            .child(format!("{id}    {}    From {source}", label(value))),
                    );
                }
                content = content
                    .child("Only this group will change. Single-language settings take priority.");
            }
            if draft.reset && item.kind == "object" {
                content = content.child("Remove all overrides for this setting at this scope, including any unlisted properties? Inherited properties will still apply.");
            } else if draft.reset {
                content=content.child("Remove this setting from the selected scope? Inherited settings will still apply.");
            } else if item.choices.is_empty() {
                let kind = match &*item.kind {
                    "number" | "integer" => "settings.numberInput",
                    _ => "settings.textInput",
                };
                let p = theme::field(cx, kind, p);
                content = if draft.typing_lines() {
                    let field = Textarea::new(&page.lines).aria_label(item.title.clone());
                    content.child(field.field(p))
                } else {
                    content.child(Input::new(&page.input).field(p).cleanable(true))
                };
            } else {
                let mut choices = row().gap(px(6.)).flex_wrap();
                for i in 0..item.choices.len() {
                    choices = choices.child(button(
                        "choice",
                        i,
                        option(item, i),
                        Action::Choice(i),
                        i == draft.index,
                        cx,
                    ));
                }
                content = content.child(choices);
                if let Some(note) = item.descriptions.get(draft.index) {
                    content = content.child(note.clone());
                }
            }
            if item.kind != "json" && item.collection.is_none() {
                let usual = draft.scope.usual(&self.settings, item, &draft.language);
                content = content.child(format!("Default · {}", label(usual)));
            }
            return area.child(content).child(
                row()
                    .gap(px(8.))
                    .flex_wrap()
                    .child(button(
                        "save-pref",
                        0,
                        say(if draft.reset { "Reset" } else { "Save" }),
                        Action::Confirm,
                        true,
                        cx,
                    ))
                    .child(button(
                        "cancel-pref",
                        0,
                        say("Cancel"),
                        Action::Cancel,
                        false,
                        cx,
                    ))
                    .child(div().text_size(px(11.)).text_color(rgb(p.dim)).child(
                        match (draft.typing_lines(), cfg!(target_os = "macos")) {
                            (false, _) => "Enter confirms    ·    Esc cancels",
                            (_, true) => "⌘Enter confirms    ·    Esc cancels",
                            (_, false) => "Ctrl+Enter confirms    ·    Esc cancels",
                        },
                    )),
            );
        }
        let mut scopes = row().gap(px(5.)).flex_wrap();
        for (i, target) in Scope::available(project).into_iter().enumerate() {
            scopes = scopes.child(button(
                "scope",
                i,
                target.label(project),
                Action::Scope(target.clone()),
                page.scope == target,
                cx,
            ));
        }
        let count = page.rows.len();
        let modified = page
            .filter
            .read(cx)
            .value()
            .split_whitespace()
            .any(|word| word == "@modified");
        let lang = if page.language.is_empty() {
            say("Language").into()
        } else {
            page.language.clone()
        };
        let categories =
            (page.contents.shown).then_some((settings::keys::CATEGORIES, "categories"));
        let keys = [
            categories,
            Some((settings::keys::CONTROL, "edit")),
            Some((settings::keys::MENU, "menu")),
        ];
        let keys = keys.into_iter().flatten();
        let keys = keys.map(|(id, what)| (self.page_label(id, cx), what));
        let keys = keys.filter(|(key, _)| !key.is_empty());
        let keys = keys.map(|(key, what)| format!("    ·    {key} {what}"));
        let alt = with_keys("⌥", "Alt+");
        let found = match count {
            1 => say("1 Setting Found").into(),
            _ => phrase(&format!("{count} Settings Found")).into_owned(),
        };
        let hint = format!(
            "{found}    ·    ↑ ↓ select{}    ·    {alt}← → change scope    ·    Delete reset",
            keys.collect::<String>()
        );
        let app = cx.weak_entity();
        let take = move |row, w: &mut Window, cx: &mut gpui::App| {
            let _ = app.update(cx, |app, cx| app.take_filter(Some(row), w, cx));
        };
        let offers = page.offers.as_ref();
        let offers = offers.map(|offers| offers.view("setting-filters", 32., take, cx));
        area = area
            .child(
                div()
                    .relative()
                    .child(Input::new(&page.filter).field(p).cleanable(true))
                    .children(offers),
            )
            .child(
                scopes
                    .child(spacer())
                    .child(button(
                        "language",
                        0,
                        lang,
                        Action::Language,
                        !page.language.is_empty(),
                        cx,
                    ))
                    .child(button(
                        "modified",
                        0,
                        say("Modified"),
                        Action::Modified,
                        modified,
                        cx,
                    ))
                    .child(button(
                        "settings-json",
                        0,
                        say("Open Settings (JSON)"),
                        Action::Json,
                        false,
                        cx,
                    )),
            );
        if !page.groups.is_empty() {
            let mut groups = row()
                .id("language-groups")
                .min_w_0()
                .gap(px(5.))
                .overflow_x_scroll()
                .child(
                    div()
                        .flex_shrink_0()
                        .text_size(px(12.))
                        .text_color(rgb(p.dim))
                        .child("Language groups"),
                );
            for (i, group) in page.groups.iter().enumerate() {
                groups = groups.child(div().flex_shrink_0().child(button(
                    "language-group",
                    i,
                    group.clone(),
                    Action::Group(group.clone()),
                    group == &page.language,
                    cx,
                )));
            }
            area = area.child(groups);
        }
        area = area.child(
            div()
                .text_size(px(11.))
                .text_color(rgb(p.dim))
                .truncate()
                .child(hint),
        );
        if count == 0 {
            return area.child(say("No Settings Found"));
        }
        let list = uniform_list(
            "settings-list",
            count,
            cx.processor(|app, range: std::ops::Range<usize>, _, cx| {
                let Some(Tab::Settings(page)) =
                    app.tabs.iter().find(|t| matches!(t, Tab::Settings(_)))
                else {
                    return vec![];
                };
                range
                    .filter(|&i| i < page.rows.len())
                    .map(|i| setting_row(app, page, i, cx))
                    .collect()
            }),
        )
        .track_scroll(&page.scroll)
        .flex_1()
        .min_w_0()
        .h_full()
        .with_decoration(self.bars(&page.scroll));
        area.child(
            div()
                .flex()
                .flex_1()
                .min_h_0()
                .gap(px(8.))
                .children(page.contents.shown.then(|| {
                    let bars = self.bars(&page.contents.scroll);
                    contents::render(page, bars, cx)
                }))
                .child(list),
        )
    }
}
