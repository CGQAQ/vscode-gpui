# Terminal quick fixes

In an extension-owned interactive Bash or Zsh terminal, look for the lightbulb in the terminal toolbar after a command finishes. Click it, press **Cmd+.** on macOS or **Ctrl+.** on Linux, or choose **Terminal: Show Terminal Quick Fixes** in the Command Palette. The picker lists each suggestion and its extension.

- **Insert** types a single line and leaves it at the prompt for editing.
- **Run** first shows the exact line and the extension ID for confirmation. Cancel leaves the terminal unchanged.
- **Open** shows a confirmation before opening an HTTPS link in the system browser.
- An extension command runs only when you select its row.

Typing in the shell, starting a new command or closing the pane retires its fixes. Switching panes dismisses the picker. Each pane keeps its own results. The extension needs to supply the fixes. Private workbench shells, tasks, scripted or strict launches, pseudoterminals and Windows shells are outside the current shell integration.

## Extension authors

Declare the proposed `terminalQuickFixProvider` API and an entry in `contributes.terminalQuickFixes`. The host matches a signed shell command, its exit status and a window of output before activating the provider through `onTerminalQuickFixRequest:<id>`.

```json
{
  "enabledApiProposals": ["terminalQuickFixProvider"],
  "contributes": {
    "terminalQuickFixes": [{
      "id": "sample.retry",
      "commandLineMatcher": "^sample build$",
      "commandExitResult": "error",
      "outputMatcher": {
        "lineMatcher": "Cache miss",
        "anchor": "bottom",
        "offset": 0,
        "length": 3
      }
    }]
  }
}
```

```js
const vscode = require('vscode')
exports.activate = context => {
  context.subscriptions.push(vscode.window.registerTerminalQuickFixProvider('sample.retry', {
    provideTerminalQuickFixes(match, token) {
      if (token.isCancellationRequested) return
      return new vscode.TerminalQuickFixTerminalCommand('sample build --refresh')
    }
  }))
}
```

`commandExitResult` accepts `success` or `error`. Output matching uses logical lines in stream order with ANSI styling stripped. The matcher reads at most 40 lines, offset from the top or bottom. The host retains up to 128 Ki UTF-16 code units from each relevant end of a matching command's output and omits truncated boundary lines. Programs that overwrite the screen with cursor movement can differ from a rendered terminal.

Return one fix or an array of terminal commands, `TerminalQuickFixOpener` links and VS Code commands. Pass `true` as the terminal command's second argument to request **Run**. The host rejects control characters, multiline commands, credentials in links and non-HTTPS links. Opaque extension command arguments stay inside the host. See the [fixture](../host/test/terminal-fixes-fixture/extension.cjs) for all three action types.

## Verification

After building the host, run `node --test test/terminal-fixes.test.mjs` from `host/`. From the project root on macOS or Linux, `CODE_GPUI_TERMINAL_FIXES_PROBE=1 cargo run --features smoke -- --smoke-test` exercises the native picker with a disposable Bash session.
