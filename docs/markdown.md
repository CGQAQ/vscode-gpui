# Markdown

Open a Markdown file in a trusted workspace. The editor suggests links and headings, and a preview shows the finished page.

## Previews

| Command | Windows, Linux | macOS |
| --- | --- | --- |
| Open Preview to the Side | Ctrl+K V | Cmd+K V |
| Toggle Preview | Ctrl+Shift+V | Cmd+Shift+V |
| Find in the preview | Ctrl+F | Cmd+F |

The preview follows the file while you type, before you save. It shows the file of the editor you use. To keep it on one file, run **Toggle Preview Locking**, or start with **Open Locked Preview to the Side**. A locked preview has `[Preview]` in its title, and you can have several of them.

**Toggle Preview** turns the editor into its preview and back. **Open Source File** goes from a preview to the text. **Refresh Preview** loads the page again.

Scroll the editor and the preview scrolls with it, and the other way round. A bar marks the block at the cursor if you turn on `markdown.preview.markEditorSelection`.

## Links and images

A click on a link to a heading scrolls to it. A link to another Markdown file opens in the same preview. Other files open in an editor. A link to a web site asks before it leaves the app.

Images load from the folders of the workspace. If a file is outside of every folder, its images load from its own folder.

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

## Writing

Press **Ctrl+Space** for paths and headings while you type a link. **F12** follows a link. **F2** on a heading renames it and updates the links to it. Turn on `markdown.validate.enabled` to see broken links.

## What is missing

Math and Mermaid diagrams don't appear in the preview. To turn off Markdown support, set `codeGPUI.markdown.enabled` to `false` and reopen the workspace.
