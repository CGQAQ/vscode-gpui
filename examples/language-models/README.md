# Offline marker counter

After building the host, launch both trusted extensions from the repository root.

```sh
cargo run -- . --extension examples/language-models/provider --extension examples/language-models/client
```

Open a text file and run **GPUI: Count TODOs and FIXMEs Offline** in the Command Palette. The command counts uppercase whole words in the primary selection or, with no selection, the entire live editor buffer. It reports the first matching line in the file. For inputs larger than 32,768 UTF-16 code units, select a smaller region.

The [client](client/extension.cjs) selects the local model and offers one tool from `vscode.lm.tools`. The [provider](provider/extension.cjs) requests a scan. The client invokes the tool with `vscode.lm.invokeTool`, sends the matching call and result back to the model, then joins the streamed reply. The model uses fixed rules. Both extensions work offline without accounts, downloads or file edits.
