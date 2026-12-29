# PDF files

PDF files open in the viewer of the system. On Windows this is the one of WebView2. Its bar has buttons for the outline, the zoom, the page, the rotation and two pages side by side. On macOS it is the one of WebKit, which shows its buttons when you move the mouse over the end of the page. Right-click the document there for the zoom and two pages side by side. Click in the document to scroll it with the keys. The viewer asks for the password of a protected file. On Linux it is the viewer of an [installed browser](extension-ui.md#pages-on-linux).

Code GPUI shows the file again when another program has changed it, and waits until the file is complete. It then starts at the first page.

## Find text

**PDF: Find** (`Ctrl+F`, or `⌘F` on macOS) opens an input above the document. All matches have a color, and the list shows which one is current. Press `Enter` for the next match, or choose **Previous Match**. `Escape` closes the input.

`F3` and `Shift+F3` go to the next and the previous match of the last text without the input. On macOS these are `⌘G` and `⇧⌘G`.

On macOS only the current match is marked, and nothing says how many there are. On Linux you can't look for text yet.

## Copies and text

**PDF: Save As...** makes a copy of the file. **Reopen Editor With…** opens the file as text or as [binary file](opening.md) in the same tab. To do that with all PDF files, set:

```json
"workbench.editorAssociations": {
  "*.pdf": "default"
}
```

The other way round, a file with another ending can open here if it is a PDF file inside, like many files of Adobe Illustrator:

```json
"workbench.editorAssociations": {
  "*.ai": "vscode.pdfPreview"
}
```

For keyboard shortcuts, `activeCustomEditorId` is `vscode.pdfPreview` in the tab of a PDF file.

## Files from others

- Scripts in a PDF file don't run.
- The viewer has no network. It reads only the file of its tab.
- `Ctrl+Click` follows a link. On macOS a click is enough. Code GPUI shows the address and asks before it opens the browser. Only links to web pages and mail addresses work.
- Files of more than 256 MB are not shown.

## Differences from VS Code

- The viewer of the system has no commands for the zoom, a page or a section of the document. Use its bar. The status bar doesn't show the page and the zoom.
- The bar and the document don't take the colors of the theme.
- A changed file does not keep its position.
- A click without `Ctrl` does not follow links to web pages on Windows.
- Two versions of a PDF file are not compared.
