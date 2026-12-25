# Output and logs

Shortcuts are for Windows unless noted. On macOS use **⌘** for **Ctrl**.

Press **Ctrl+Shift+U** to open Output and press it again to close it. The box in the header names the channel. Click it to change to another one. **Code GPUI** has the messages of the app and **Tasks** says how your [tasks](tasks.md) went. The other channels belong to extensions. **Developer: Show Window Log** goes straight to **Code GPUI**.

The text can be selected and copied but not changed. **Clear Output** in the header empties the channel. It does not change the log file.

## Find something in a channel

Type into the filter above the text. Separate alternatives with commas and put `!` before words that you do not want to see. Put a text with a comma in quotes. In a log, a message with several lines stays together. **Escape** clears the filter, and once more goes to the text.

Press **Ctrl+F** in the text, or **⌘F** on macOS, for the [find box](find.md) of the editors. It goes from one match to the next and hides nothing.

The filter button hides messages by level: trace, debug, info, warning or error. Only logs have this button. A window remembers its filter.

## Stop and go on scrolling

New text scrolls into view. Click a line above the last one to stop that. Click the last line, or the lock in the header, to go on. Set `output.smartScroll.enabled` to `false` if only the lock should decide.

## Show several logs as one

Run **Output: Add Compound Log…** and choose the logs. The new channel shows their messages in the order of time, and each message names its log. **Output: Remove Output…** takes it away again.

**Developer: Import Log…** opens log files as a channel. Several files become one, sorted by time. A file can have up to 20 MB.

## Keep Output closed when an extension shows a channel

An extension can open Output to show you a channel. To stay where you are, change this setting:

```json
"workbench.view.showQuietly": { "workbench.panel.output": true }
```

The status bar then shows an icon while a channel waits. Point at it to see the name, and click it to open the channel.

## Open and save logs

- **Output: Open Output in Editor** opens the log file. New messages appear there too.
- **Output: Open Output in New Window** does the same in a window of its own.
- **Output: Save Output As…** saves the channel. **Developer: Export Logs…** saves several logs as one file.
- **Developer: Open Log…** opens any log of this window. **Developer: Open Window Log File (Session)…** also finds the logs of earlier starts.
- **Developer: Open Logs Folder** and **Developer: Open Extension Logs Folder** show the files on your computer.

The files are in `logs` in the profile folder, which is `~/.code-gpui` unless you changed it. There is a folder for each start and in it one for each window. The last 10 starts stay. A file of more than 5 MB starts again, and its old text stays in a second file beside it.

## Choose how much a log tells

Click the level beside the name of a log, or run **Developer: Set Log Level…**. That command can also set the level of all logs that have no level of their own.

A level counts until you close the window. To keep it, open the levels of a log again and choose **Set As Default**. For an extension this is the level of all its logs.

## For extensions and shortcuts

Extensions can run these commands with a value. The first one also takes it from the `args` of a [shortcut](settings.md#add-a-shortcut-in-json), and `workbench.action.output.show.` with the ID behind it does the same:

| Command | Value |
| --- | --- |
| `workbench.output.action.switchBetweenOutputs` | The ID of a channel, or `window` for the log of the app. Output opens with it, and the keyboard stays where it is |
| `workbench.action.openLogFile` | The ID of a log |
| `workbench.action.exportLogs` | `{ outputPath, outputChannelIds }`, where `["*"]` means all logs and `window` the log of the app |
| `workbench.action.setDefaultLogLevel` | A `LogLevel`. It counts for all extensions without a default of their own |
