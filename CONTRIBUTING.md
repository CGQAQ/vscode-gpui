# Contribute to Code GPUI

Reports, ideas and changes are welcome. A small report from macOS or Linux helps a lot: the app is made on Windows, and [few things have been tried elsewhere](ROADMAP.md#behavior-still-to-verify).

## Report a problem

Choose **Help: Report Issue…** in the Command Palette. It collects the version, the system and the extensions, and shows you the text before anything leaves your computer. You can also [write an issue](https://github.com/CGQAQ/vscode-gpui/issues/new) yourself. Say what you did, what happened, and what VS Code does in the same place.

If you found a way to harm the users of the app, please don't write it into a public issue. Use **Report a vulnerability** in the **Security** tab of the repository.

## What belongs here

Code GPUI should do what VS Code does, with the same names, keys and settings. The [roadmap](ROADMAP.md#next-milestones) says what comes next and [what is missing](ROADMAP.md#what-works-today). Some parts of VS Code are [left out on purpose](ROADMAP.md#scope), such as Copilot, the chat, services that only work with Microsoft's products, and telemetry.

Open an issue before you start something large, so that nobody does it twice.

## Make a change

1. [Build the app from source](README.md#build-from-source).
2. Look for the part that you want to change. The window is in [`src/workbench`](src/workbench), and the extension host in [`host`](host/README.md).
3. Add a test. What a user does in the window belongs into a [desktop check](#run-desktop-checks).
4. Run the checks below.
5. Describe the change for users: in the guide in [`docs`](docs), and in the [changelog](CHANGELOG.md) under the next version.

Keep one feature or one correction in each change. If you take code or tests from VS Code or another project, say so in the file, with its license.

Your contributions are under the [license of the project](LICENSE).

## Checks

```sh
cargo fmt --check
cargo test --locked
cargo clippy --locked --all-targets --features smoke -- -D warnings
npm test --prefix host
npm run test:upstream --prefix host
npm run test:protocol --prefix host
node --test scripts/*.test.mjs
```

`test:upstream` loads samples from Microsoft with known checksums and runs them. `test:protocol` compares what the host answers with the [coverage report](host/protocol/coverage.md). To find out on one system whether the code still compiles for another, see [this guide](scripts/README.md#check-the-code-for-another-system).

Two more checks need a network or a desktop:

```sh
# Search and packages of Open VSX, in a temporary profile
cargo test --locked live_open_vsx -- --ignored --nocapture

# A web page in a window of its own
cargo run --locked --example webview_smoke
```

## Run desktop checks

These checks use the app in its real window, with the mouse and the keyboard. Each one has a temporary profile. Build the host first, and keep the window visible.

```sh
cargo build --locked --features smoke
node scripts/desktop-checks.mjs --list
node scripts/desktop-checks.mjs --jobs 6 --report target/desktop.json
```

| Option | What it does |
| --- | --- |
| `--list` | Only prints the checks |
| `--area editor,git` | Runs only these areas |
| `--probe MOVE_VIEWS,DETACH` | Runs only these checks |
| `--jobs 6` | Runs six at a time. One that fails runs again by itself, and the report counts it under `repeated` |
| `--report FILE` | Writes the results into a new file. `complete` is only true if every check passed and none was left out |
| `--pictures FOLDER` | Keeps the pictures of the window that the checks make |
| `--verbose` | Shows the log of the app |
| `--binary FILE` | Checks another build with the feature `smoke` |
| `--drawn` | Windows only: Microsoft Edge draws browser tabs and the pages of extensions, as an [installed browser](docs/extension-ui.md#pages-on-linux) does on Linux |

A check has three minutes. **WORKBENCH** goes through the whole window and takes the longest. Two checks with Bash need Unix. The [checklist](ROADMAP.md#native-workbench-checklist) in the roadmap says what the checks don't cover.

On Linux, the checks don't ask your session for its settings, passwords or dialogs. Those with pages need a [browser](docs/extension-ui.md#pages-on-linux). Nobody has run the checks there yet.

You have no Mac, no Windows or no Linux? In your fork on GitHub, open **Actions**, choose **Checks** and then **Run workflow**. This runs the tests and the checks that you name on a computer of GitHub. At the end of the run is a file with the pictures. It publishes nothing.

A single check also runs without the script, for example in PowerShell:

```powershell
$env:CODE_GPUI_SPLIT_PROBE = '1'
cargo run --locked --features smoke -- --smoke-test
Remove-Item Env:CODE_GPUI_SPLIT_PROBE
```

Without such a variable, `--smoke-test` runs **WORKBENCH** and writes pictures into `target/smoke`. `CODE_GPUI_DATA_DIR` names a folder for its data. `CODE_GPUI_LIVE_REGISTRY=1` adds a search on Open VSX. `CODE_GPUI_CLAUDE_VSIX` with the path of a Claude Code package checks that its page starts. If `ANTHROPIC_BASE_URL` names a server on `127.0.0.1` that stands in for Claude, the check also sends two messages and stops the second answer. `CODE_GPUI_CLAUDE_FOLDER` names the folder that it opens. The package can run its own program, so use one that you trust.
