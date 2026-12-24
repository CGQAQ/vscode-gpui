# Sound and video

MP3, WAV, OGG and OGA files open with a player for sound, MP4 and WebM files with one for videos. The status bar shows the size of the file.

Code GPUI reads the file again when another program changes it. Sound goes on in a tab that you can't see.

**Save As** makes a copy of the file. You can also split the tab. Each side then plays on its own.

## Settings

| Setting | Effect |
| --- | --- |
| `mediaPreview.video.autoPlay` | Start videos without sound as soon as they are opened. Off by default. |
| `mediaPreview.video.loop` | Start videos again when they end. Off by default. |

They count for videos that you open after you changed them.

## Files that can't be played

The browser of the system plays the files, WebView2 on Windows and WebKit on a Mac. It does not know all kinds of sound and video. If it can't play what is in a file, a message above the player names the codec. **Open File** opens the file with the program that the system has for it.

Other files with sound or video open as [binary files](opening.md). To try the player with them, set:

```json
"workbench.editorAssociations": {
  "*.flac": "vscode.audioPreview",
  "*.mov": "vscode.videoPreview"
}
```

`default` is the text editor. **Reopen Editor With…** changes the editor of one tab.

The player can't use the network or read other files. It does not open playlists.

## Differences from VS Code

- Videos can't fill the whole screen. The button for it shows them [above the editors](modal-editor.md#videos).
- Two versions of a sound or video are not compared.
