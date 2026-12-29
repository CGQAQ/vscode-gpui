# Markdown

Open a Markdown file. The editor suggests links and headings, and a preview shows the finished page. You can also [write in the finished page](#write-in-the-finished-page) itself. In Restricted Mode your own style sheets are off, and pasting or dropping a file doesn't add a link.

## Previews

| Command | Windows, Linux | macOS |
| --- | --- | --- |
| Open Preview to the Side | Ctrl+K V | Cmd+K V |
| Toggle Preview | Ctrl+Shift+V | Cmd+Shift+V |
| Find in the preview | Ctrl+F | Cmd+F |

The preview follows the file while you type, before you save. It shows the file of the editor you use. To keep it on one file, run **Toggle Preview Locking**, or start with **Open Locked Preview to the Side**. A locked preview has `[Preview]` in its title, and you can have several of them.

**Toggle Preview** turns the editor into its preview and back. **Open Source File** goes from a preview to the text. **Refresh Preview** loads the page again.

Scroll the editor and the preview scrolls with it, and the other way round. A bar marks the block at the cursor if you turn on `markdown.preview.markEditorSelection`.

### Compare previews

To see the changes of a file in its finished page, open the comparison of the file, run **Reopen Editor With…** and choose **Markdown Preview**. What was added or changed has a color, and in two pages also what was removed. Both pages scroll together. Set `diffEditor.renderSideBySide` to `false` to see only the page of the new version.

To compare all Markdown files like this, name the preview in your settings:

```json
"workbench.diffEditorAssociations": { "*.md": "vscode.markdown.preview.editor" }
```

## Write in the finished page

The Markdown Editor shows a file as in the preview, and you type right there. Run **Reopen Editor With…** in the Command Palette, or right-click the tab, and choose **Markdown Editor**. It is there for Markdown and `.txt` files. **Reopen Editor With…** also leads back to the text.

A file opens to read first. The switch in the corner of the page changes between reading and writing, and the editor remembers your choice. Empty and new files are always open to write.

The marks of Markdown, such as `**`, show only in the block with the cursor. Click a box in a list of tasks to tick it off. Tables have commands for rows and columns. Point at a block of code to copy it.

| Do this | Windows, Linux | macOS |
| --- | --- | --- |
| New paragraph | Enter | Enter |
| New line in the same paragraph | Shift+Enter | Shift+Enter |
| Move or copy a block | Alt+Up/Down, Shift+Alt+Up/Down | Option+Up/Down, Shift+Option+Up/Down |
| Suggest | Ctrl+Space | Ctrl+Space |
| Rename a heading or link | F2 | F2 |
| Find | Ctrl+F | Cmd+F |

While a Markdown Editor is in front, all its commands are in the Command Palette. You can give them [other shortcuts](shortcuts.md).

To open all Markdown files like this, set:

```json
"workbench.editorAssociations": { "*.md": "vscode.markdown.editor" }
```

Files over 64 KB then still open as text. Use **Reopen Editor With…** for them.

| Setting | Default | What it does |
| --- | --- | --- |
| `markdown.editor.initialMode` | `read` | How files open until you use the switch: `read` or `edit` |
| `markdown.editor.zoom` | `100` | Size of the page in percent, from 25 to 400 |
| `markdown.editor.highlightActiveBlock` | `true` | Marks the block with the cursor |
| `markdown.editor.renderWhitespace` | `false` | Shows spaces and tabs in the marks of Markdown |
| `markdown.editor.quickSuggestions` | `false` | Suggests while you type |
| `markdown.experimental.richLinks.enabled` | `true` | Shows links to files and commits with an icon and details |

The font comes from the [settings of the preview](#settings-of-the-preview). Extensions can show blocks of code in a way of their own with `markdown.codeBlockEditorProviders`.

## Links and images

A click on a link to a heading scrolls to it. A link to another Markdown file opens in the same preview. Other files open in an editor. A link to a website opens in your browser. If you don't trust the folder, a [question](links.md) comes first.

Images load from the folders of the workspace. If a file is outside of every folder, its images load from its own folder.

Right-click an image to choose **Copy Image** or **Open Image**. The menu elsewhere on the page has **Copy**. On the table with the front matter, it also leads to the setting that shows or hides the table.

## Formulas

Write a formula in the language of LaTeX between two dollars, such as `$a^2 + b^2$`. Between double dollars, or in a block of code with the language `math`, it gets a line of its own:

````markdown
The area is $A = \pi r^2$, and it costs $5.

$$
x = \frac{-b \pm \sqrt{b^2 - 4ac}}{2a}
$$

```math
\begin{align}
f(x) &= x^2 \\
f'(x) &= 2x
\end{align}
```
````

There are fractions, roots, sums, integrals, accents, arrows, colors, letters in other fonts, matrices, cases, and aligned equations with numbers. `\newcommand` gives something a short name for the rest of the document. For names that you need everywhere, use the setting `markdown.math.macros`:

```json
{ "markdown.math.macros": { "\\R": "\\mathbb{R}", "\\half": "\\frac{1}{2}" } }
```

If the app can't read a formula, you see its source in red. Point at it to see what is wrong. To see all formulas as they are written, set `markdown.math.enabled` to `false`.

The cells and outputs of [notebooks](notebooks.md) show formulas, too. There, an environment such as `\begin{align}` needs no dollars.

Formulas use a font for mathematics that your computer has: Cambria Math on Windows and STIX Two Math on macOS. On Linux, install Latin Modern Math or STIX Two Math for the best look.

## Diagrams

A block of code in the language `mermaid` is a diagram, in the preview and in [notebooks](notebooks.md). You write what is in it, and the app finds a place for everything:

````markdown
```mermaid
flowchart LR
  write[Write] --> good{Good?}
  good -->|yes| keep[(Keep)]
  good -->|no| write
```
````

The text is the one of [Mermaid](https://mermaid.js.org/intro/). The lines `:::mermaid` and `:::` around it do the same. The app draws these kinds by itself, without an extension or a connection:

| For | First word |
| --- | --- |
| Steps and decisions | `flowchart`, `stateDiagram-v2`, `block-beta` |
| Who does what, in order | `sequenceDiagram`, `journey` |
| Programs and data | `classDiagram`, `erDiagram`, `requirementDiagram`, `packet-beta` |
| Systems | `C4Context` and the other C4 diagrams, `architecture-beta` |
| Plans and history | `gantt`, `timeline`, `gitGraph`, `kanban` |
| Ideas | `mindmap`, `quadrantChart` |
| Numbers | `pie`, `xychart-beta`, `radar-beta`, `sankey-beta`, `treemap-beta` |

The drawings are not the same as those of Mermaid in every detail, such as the exact place of a box. If a text has a mistake, the message says in which line.

To look at a diagram more closely, point at it in the preview. The buttons at its corner move it and make it larger. Drag its lower edge to give it more room. Right-click it and choose **Open Diagram in Editor** to see it in a tab of its own, or **Copy Diagram Source**. In a notebook, both are buttons at the corner of the diagram.

| Setting | Default | What it does |
| --- | --- | --- |
| `markdown-mermaid.lightModeTheme`, `markdown-mermaid.darkModeTheme` | `vscode` | The colors in light and dark themes. `vscode` takes those of your theme |
| `markdown-mermaid.languages` | `["mermaid"]` | Languages whose blocks are diagrams in the preview |
| `markdown-mermaid.controls.show` | `onHoverOrFocus` | When the buttons show: also `always` or `never` |
| `markdown-mermaid.mouseNavigation.enabled` | `alt` | Whether dragging and the mouse wheel move a diagram: with Alt, `always` or `never` |
| `markdown-mermaid.resizable` | `true` | Whether you can drag the lower edge |
| `markdown-mermaid.maxHeight` | | The most height in the preview, such as `400px` |
| `markdown-mermaid.maxTextSize` | `50000` | Longer texts are not drawn |

A flowchart can have up to 500 links, as in Mermaid.

## Security

A Markdown file can come from anyone, so its page can't run scripts and loads only over secure connections. If something was blocked, the page says so. Click the message, or run **Change Preview Security Settings**, to choose another level for this workspace:

- **Strict** loads only secure content.
- **Allow insecure local content** also loads from `http://localhost`.
- **Allow insecure content** also loads images and styles over `http`.
- **Disable** allows everything, also scripts. Use it only for files that you trust.

The same list can turn off the message.

## Your own styles

Name style sheets in `markdown.styles`. A relative path starts at the folder of the workspace.

```json
{ "markdown.styles": ["docs/preview.css"] }
```

Extensions can add styles, scripts and Markdown syntax with `markdown.previewStyles`, `markdown.previewScripts` and `markdown.markdownItPlugins`.

## Settings of the preview

| Setting | Default | What it does |
| --- | --- | --- |
| `markdown.styles` | `[]` | Style sheets for the page, as paths or addresses |
| `markdown.preview.fontFamily` | system font | Font of the page |
| `markdown.preview.fontSize` | `14` | Size of the font in pixels |
| `markdown.preview.lineHeight` | `1.6` | Height of a line, relative to the font size |
| `markdown.preview.breaks` | `false` | Shows a line break where a paragraph has one |
| `markdown.preview.linkify` | `true` | Turns addresses into links |
| `markdown.preview.typographer` | `false` | Shows typographic quotes and dashes |
| `markdown.preview.frontMatter` | `table` | How the block between `---` at the start appears: `table`, `codeBlock` or `hide` |
| `markdown.preview.scrollPreviewWithEditor` | `true` | The page follows the editor |
| `markdown.preview.scrollEditorWithPreview` | `true` | The editor follows the page |
| `markdown.preview.markEditorSelection` | `false` | Marks the block at the cursor |
| `markdown.preview.doubleClickToSwitchToEditor` | `false` | A double click opens the source at that line |
| `markdown.preview.openMarkdownLinks` | `inPreview` | Where links to Markdown files open: `inPreview` or `inEditor` |
| `markdown.links.openLocation` | `currentGroup` | Where other files open: `currentGroup` or `beside` |

## Links while you write

Type `(` or `#` in a link for paths and headings, or press **Ctrl+Space**. Type `##` for the headings of all files. **Ctrl+click** on Windows and Linux, or **Cmd+click** on macOS, follows a link. A link to a folder shows it in the Explorer.

**F2** on a heading or the name of a link definition renames it everywhere. On the address of a link, it moves the file and changes all links to it. **Shift+F12** lists the places that lead to it. To see all links to a file, right-click it in the Explorer and choose **Find File References**.

**Extract to link definition** in the **Refactor…** list moves the address of a link to the end of the file. All links to that address use the definition, and you can type a name for it right away. **Organize link definitions** in the **Source Action…** list sorts the definitions and removes the ones that nothing uses.

## Paste and drop

These work in saved files:

- Paste an address over selected words to make a link of them.
- Paste a picture, or an image, video or audio file that you copied. The file is copied next to the document, and the text shows it. Files that are already in the workspace stay where they are.
- Paste any other file to link to it.
- Hold **Shift** and drop a file into the text to link to it, or to show the image. Use the button below it, or Ctrl+. (⌘. on macOS), to insert only the path.
- **Insert Link to File in Workspace** and **Insert Image from Workspace** ask for the files.

The words of a new link are selected, so type to replace them. In code and inside of other links, an address stays plain text.

If you copy text with links to a file in another folder, choose **Paste As…** and **Paste and update pasted links**. The links then still lead to their files.

`markdown.copyFiles.destination` chooses the folder and the name of new files. Each pattern on the left matches documents. A folder that doesn't exist yet is created.

```json
{ "markdown.copyFiles.destination": { "/docs/**/*": "images/${documentBaseName}/" } }
```

## Move files

Set `markdown.updateLinksOnFileMove.enabled` to `prompt` or `always` to update links if you move or rename a file or a folder in the Explorer. The changed files open, so that you can look at them before you save.

## Check links

Set `markdown.validate.enabled` to `true` to see links to files, headings and definitions that don't exist. The lightbulb can leave an address out of the check. The `{}` in the status bar turns the check on and off.

## Settings for writing

| Setting | Default | What it does |
| --- | --- | --- |
| `markdown.suggest.paths.enabled` | `true` | Suggests paths in links |
| `markdown.suggest.paths.includeWorkspaceHeaderCompletions` | `onDoubleHash` | When to suggest headings of other files: `onDoubleHash`, `onSingleOrDoubleHash` or `never` |
| `markdown.preferredMdPathExtensionStyle` | `auto` | Whether new links end in `.md`: `auto`, `includeExtension` or `removeExtension` |
| `markdown.editor.pasteUrlAsFormattedLink.enabled` | `smartWithSelection` | When a pasted address becomes a link: `smartWithSelection`, `smart`, `always` or `never` |
| `markdown.editor.filePaste.enabled` | `smart` | When pasted files become links: `smart`, `always` or `never` |
| `markdown.editor.filePaste.copyIntoWorkspace` | `mediaFiles` | `mediaFiles` copies pasted media from outside of the workspace, `never` links to it |
| `markdown.editor.drop.enabled` | `smart` | The same as `filePaste.enabled` for dropped files |
| `markdown.editor.drop.copyIntoWorkspace` | `mediaFiles` | The same as `filePaste.copyIntoWorkspace` for dropped files |
| `markdown.editor.filePaste.videoSnippet`, `audioSnippet` | HTML player | The text for a video or a sound, with `${src}` and `${title}` |
| `markdown.editor.updateLinksOnPaste.enabled` | `true` | Offers to update links in pasted text |
| `markdown.copyFiles.destination` | `{}` | Where new files go |
| `markdown.copyFiles.overwriteBehavior` | `nameIncrementally` | If a name is taken: `nameIncrementally` finds a free one, `overwrite` replaces the file after a question |
| `markdown.updateLinksOnFileMove.enabled` | `never` | Updates links to moved files: `prompt`, `always` or `never` |
| `markdown.updateLinksOnFileMove.include` | Markdown and images | Patterns of the files that count |
| `markdown.updateLinksOnFileMove.enableForDirectories` | `true` | Also for folders |
| `markdown.occurrencesHighlight.enabled` | `false` | Marks the other places with the same target as the one at the cursor |
| `markdown.validate.enabled` | `false` | Checks links |
| `markdown.validate.fileLinks.enabled` | `warning` | Links to missing files: `ignore`, `warning` or `error` |
| `markdown.validate.fileLinks.markdownFragmentLinks` | `inherit` | Links to missing headings of other files |
| `markdown.validate.fragmentLinks.enabled` | `warning` | Links to missing headings of the same file |
| `markdown.validate.referenceLinks.enabled` | `warning` | Links to missing definitions |
| `markdown.validate.unusedLinkDefinitions.enabled` | `hint` | Definitions that nothing uses |
| `markdown.validate.duplicateLinkDefinitions.enabled` | `warning` | Definitions with the same name |
| `markdown.validate.ignoredLinks` | `[]` | Addresses to leave out, as patterns |

## What is missing

[Diagrams](#diagrams) can't have ZenUML, the layouts ELK and tidy tree, or pictures from icon packs. Links in a diagram don't open. Links are checked and updated in up to 512 Markdown files with 8 MB together. If a workspace has more, a message says so when links are updated. To turn off Markdown support, set `codeGPUI.markdown.enabled` to `false` and reopen the workspace.
