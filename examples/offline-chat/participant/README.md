# Text Stats chat participant

After building the extension host, launch the [local counter](../provider) and this participant together from the repository root.

```sh
cargo run -- . --extension examples/offline-chat/provider --extension examples/offline-chat/participant
```

Run **Chat: Open Chat** and select **Offline Text Counter**. Send `@stats /count red green red` to get `3 words · 13 characters · 1 line`. You can omit `/count`. The **Show count** button repeats the result in a notification.

Choose **Most frequent words** to see `red × 2 · green × 1`. That followup sends `@stats /top Use previous text` and reads the last request to this participant in the same chat. To analyze a different passage directly, type `@stats /top` followed by the text. The participant groups words case-insensitively and shows up to five, breaking ties by first occurrence.

The participant handles feedback with a local notification. It never writes the conversation to disk or sends a network request.
