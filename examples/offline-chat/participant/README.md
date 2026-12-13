# Text Stats chat participant

After building the extension host, launch the [local counter](../provider) and this participant together from the repository root.

```sh
cargo run -- . --extension examples/offline-chat/provider --extension examples/offline-chat/participant
```

Run **Chat: Open Chat** and select **Offline Text Counter**. Send `@stats /count red green red` to get `3 words · 13 characters · 1 line`. You can omit `/count`. The **Show count** button repeats the result in a notification.

Choose **Most frequent words** to see `red × 2 · green × 1`. That followup sends `@stats /top Use previous text` and reads the last request to this participant in the same chat. To analyze a different passage directly, type `@stats /top` followed by the text. The participant groups words case-insensitively and shows up to five, breaking ties by first occurrence.

The participant handles feedback with a local notification. It never writes the conversation to disk or sends a network request.

## Analyze files or selections

Attach a local text file or a selection from an open editor to Chat. Send `@stats /count` to count words, characters and lines, including unsaved changes. To see the most frequent words, attach the text again and send `@stats /top`. The participant reads only explicit attachments, ignores accompanying prompt text and performs both calculations locally without sending file contents to a model. It skips history followups for attached text.

Attach up to 16 files or selections. The combined limit is 65,536 UTF-16 code units including one newline between consecutive attachments. To analyze part of a file larger than 256 KiB, open it first and attach a selection.

## Scan typed text with a tool

Load the [marker tool](../../language-models/provider) alongside the two chat extensions.

```sh
cargo run -- . --extension examples/offline-chat/provider --extension examples/offline-chat/participant --extension examples/language-models/provider
```

Send `@stats #markers TODO tests FIXME flaky` to get `1 TODO and 1 FIXME. First marker on line 1.` You can also choose **Scan task markers** from the attachment menu and send `@stats TODO tests FIXME flaky`.

The participant invokes the local tool only when explicitly referenced. It removes inline tool mentions, preserves line breaks and passes only the typed text, up to 32,768 UTF-16 code units. Remove attached files and selections before scanning. The tool counts whole uppercase words.
