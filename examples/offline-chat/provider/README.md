# Offline Text Counter

Build the extension host, then run this from the repository root.

```sh
cargo run -- . --extension examples/offline-chat/provider
```

In the Command Palette, run **Chat: Open Chat**, select **Offline Text Counter** and send `Hello world`. The response is `2 words · 11 characters · 1 line`. Send `Hello world again` in the same conversation to compare word counts with your previous message.

The extension uses `vscode.lm.registerLanguageModelChatProvider` to stream fixed calculations. It counts words and user-perceived characters with `Intl.Segmenter`. An emoji sequence can count as one character. The input budget uses UTF-16 code units. The provider reads only chat messages and makes no network calls.
