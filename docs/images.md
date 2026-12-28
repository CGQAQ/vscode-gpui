# Images

PNG, JPEG, GIF, BMP, ICO, WebP, AVIF and SVG files open as images. GIF, PNG and WebP animations play. The kind of an image is known by its contents, so a wrong ending does no harm.

Photos and screenshots often have a color profile, because cameras and screens can show different colors. Code GPUI uses it, so the image looks as it was meant. On a Mac, all images are fitted to the colors of the main screen.

An image is shown whole at first, and never larger than its own size. Squares show where it is transparent. Code GPUI reads the file again when another program changes it. If the file is gone, the last image stays.

## Zoom

| To | Do this |
| --- | --- |
| Zoom in | Click the image, or turn the mouse wheel up with <kbd>Ctrl</kbd> |
| Zoom out | Click with <kbd>Ctrl</kbd>, or turn the mouse wheel down with <kbd>Ctrl</kbd> |
| Choose a size, or see the whole image again | Click the zoom level in the status bar |

On a Mac, use <kbd>Option</kbd> instead of <kbd>Ctrl</kbd>. The first click on an image that does not have the keyboard only gives it the keyboard.

**Image Preview: Zoom In**, **Zoom Out** and **Select Zoom Level** are in the Command Palette too. They have no keys of their own. To set some:

```json
{ "key": "ctrl+=", "command": "imagePreview.zoomIn", "when": "activeImagePreview" }
```

Scroll a large image with the mouse wheel, the scroll bars, the arrow keys, <kbd>Page Up</kbd>, <kbd>Page Down</kbd>, <kbd>Home</kbd>, <kbd>End</kbd> and <kbd>Space</kbd>.

The status bar shows the zoom level, the width and height, and the size of the file.

## Copy and save

<kbd>Ctrl+C</kbd> (<kbd>Cmd+C</kbd> on a Mac), or **Copy** in the context menu, copies the image as PNG in its own size. **Save As** makes a copy of the file.

## All images of a folder

Right-click an image in the Explorer and choose **Open in Images Preview**. A page [above the editors](modal-editor.md) shows that image large, and all images of its folder as a row of small ones below. This also works for:

- a folder, but without the images in its subfolders
- several selected images and folders, which show only those

Press <kbd>←</kbd> and <kbd>→</kbd> for the image before and the next one. Or click a small image, or the arrows that show at the sides while the mouse is over the page. Scroll the row sideways with <kbd>Shift</kbd> and the mouse wheel.

Clicks, the wheel and copying work like in the tab of one image. The next image is shown whole again. The button **Download** saves a copy of the file. A file that is no image has a warning sign.

MP4, WebM and MOV videos of the folder are shown too, with a play sign in the row. After a click on a video, the arrow keys go to other places in it.

There is one such page. It shows other images when you open more, and it is not opened again after a restart. To remove the menu entry, turn off `imageCarousel.explorerContextMenu.enabled`.

The command is `workbench.action.openImagesInCarousel`. It is not in the Command Palette, but can have a key.

## Compare

Two images are compared side by side, the older one on the left. This works for:

- changed images in **Source Control**, and their versions in the **Timeline**
- two files, with **Compare Selected** in the Explorer or `code-gpui --diff`
- comparisons that extensions open

A new or deleted image has only one side. A file on the disk is read again when it changes.

The comparison opens again after a restart, unless one of its images only came from an extension.

Each side has its own zoom. The commands and the status bar are about the side that you used last, at first the right one. Drag the line between the images to give one of them more room. Double-click the line to put it back in the middle.

If Git LFS has not fetched an old version, its side says so.

SVG files are compared as images too. **Reopen Editor With…** compares their text instead. To always do that, set:

```json
"workbench.diffEditorAssociations": { "*.svg": "default" }
```

`workbench.diffEditorAssociations` comes before `workbench.editorAssociations`. The file on the right decides. An image with a merge conflict opens as it is on the disk. An extension can have [an editor of its own](comparisons.md#compare-in-the-editor-of-an-extension) for such comparisons.

## SVG

An SVG file opens as an image. The button **Reopen as Source Text** in the title of the editor shows its text, and **Reopen as Image Preview** goes back. Save or discard changes first.

Scripts in an SVG file never run. Images that an SVG file links to are not loaded. Only images that are written into the file itself are shown.

## Other editors

If an extension has an editor for a kind of image that opens by default, it is used. **Reopen Editor With…** lists all editors for a file.

`workbench.editorAssociations` chooses the editor for files by their names. The longest matching pattern wins:

```json
"workbench.editorAssociations": {
  "*.svg": "default",
  "*.icon.svg": "imagePreview.previewEditor"
}
```

`default` is the text editor.

## Limits

An image is not shown when its file is larger than 256 MB, when a side is longer than 100,000 pixels, or when it has more than 134 million pixels. Animations with more than 33 million pixels per frame show their first frame. An SVG file that takes longer than 20 seconds to draw is not shown.

## Differences from VS Code

- AVIF images need macOS 13, or Windows with the AV1 Video Extension from the Microsoft Store. Animated ones show their first frame.
- On a Mac with several screens, colors are only exact on the main one.
- The color profile of an AVIF image is ignored on Windows, and so are the color settings that a PNG file can have instead of a profile.
- A version from Git or from an extension can have 64 MB at most in a comparison.
- **Open in Images Preview** opens a tab, not a window above the editor. It leaves AVIF images out. The arrows beside a video always show.
- The mouse pointer does not change to a magnifying glass.
