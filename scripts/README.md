# Desktop bundles and installers

## Publish a release

Open **Actions** on GitHub, choose **Release** and then **Run workflow**. It always builds the newest commit of `main`, whatever branch you select, and publishes that version with

- `CodeGPUI-<version>-macos-arm64.dmg` for Macs with Apple silicon,
- `CodeGPUI-<version>-windows-x64-setup.exe` for Windows on x64, which installs for the current user,
- `SHA256SUMS.txt` with the checksums of both.

Select **Make a draft that only maintainers see** to look at the release before others can. The notes come from the [changelog](../CHANGELOG.md) and have every version since the last published release. A version can be released once. To repeat it, remove the release and its tag first.

The installers have no signature of a registered developer. macOS and Windows warn before they open them for the first time.

To make the installers on your computer, follow the steps for [Windows](#windows) or [macOS](#macos) below. Then run `node scripts/package-setup.mjs` on Windows, which needs [Inno Setup 6](https://jrsoftware.org/isinfo.php), or `bash scripts/package-dmg.sh` on macOS.

The setup program also writes to the registry of the current user: the address `code-gpui:`, the menus of Explorer, PATH, and an entry for each file type in `scripts/file-types.mjs`. After a change to it, run `node --test scripts/windows-setup.test.mjs`. This needs no Inno Setup. The release workflow installs and removes the setup program and looks at the registry with `scripts/check-setup.ps1`.

## The icon

The icon has two drawings in `assets/icon`: `code-gpui.svg`, and `code-gpui-small.svg` for sizes up to 32 pixels, where thin lines would blur. After a change, run

```sh
node scripts/app-icon.mjs
node --test scripts/app-icon.test.mjs
```

This writes `code-gpui.ico` for Windows, `code-gpui.icns` for macOS and `code-gpui.png` for the task bar of Linux. Commit them with the drawings, because builds and packages only read these files. The script knows rectangles, straight lines and gradients with two colors.

On Windows, the build puts the icon into both programs. This needs the MSVC toolchain.

## The pictures in the docs

The pictures in `docs` come from the workflow `DOCS_PICTURES`, which opens a small project and searches a registry that exists only in the workflow. To make them again after the look of the app has changed, run

```sh
npm run build --prefix host
cargo build --locked --features smoke
node scripts/docs-pictures.mjs
```

A window opens for a moment. Look at the six pictures before you commit them.

## The templates for administrators

The files in `docs/policies` come from `host/src/policies.json`, the list of settings that [an administrator can fix](../docs/policies.md). After a change to the list, write them again:

```sh
node scripts/policy-templates.mjs
```

A host test compares the files with the list, and the list with VS Code.

## Windows

Use a native x64 or ARM64 MSVC Rust toolchain, Visual Studio C++ Build Tools, the Windows SDK, WebView2 Runtime and a matching official Node.js 24 zip distribution. Keep npm and its `LICENSE` beside `node.exe`. From the checkout in PowerShell, run

```powershell
npm ci --prefix host
npm run build --prefix host
cargo build --locked --release
node scripts/package-windows.mjs
& '.\dist\Code GPUI\bin\node.exe' .\scripts\package-windows.mjs --verify
& '.\dist\Code GPUI\bin\code-gpui.exe' .
```

Packaging takes packages from the npm and Cargo caches and downloads those that are missing. The lock files have their checksums. Use `cargo build --locked` and `node scripts/package-windows.mjs --debug` for debug builds.

Keep the generated `dist\Code GPUI` folder together. It includes the editor, Node.js, the extension host and third-party notices. Open `bin\code-gpui-window.exe` to start the editor without a console window. In a terminal, use `bin\code-gpui.exe`. The folder is unsigned and uses the system WebView2 Runtime. The build checks executable architecture, versions, bundled files and host behavior before publishing. The SHA-256 inventory helps detect accidental changes. If the output has changed, move it aside before rebuilding. The verification command needs the checkout for test fixtures. It does not exercise the desktop UI.

### Windows desktop checks

Run these checks in PowerShell from the same checkout, after installing the Windows prerequisites above and building the host. Run them in an interactive desktop session. The verifier opens native windows and writes a new JSON file for each run.

```powershell
cargo test --locked cli::routing
node --test host/test/panels.test.mjs host/test/tasks.test.mjs
cargo build --locked --features smoke
$report = "target/desktop-windows-$(Get-Date -Format yyyyMMdd-HHmmss).json"
node scripts/desktop-checks.mjs --report $report
```

Keep the report with the tested release and review failed, skipped and unrun checks. To repeat just the window checks, use `node scripts/desktop-checks.mjs --probe ROUTING,WAIT,DETACH,DETACH_RESTORE --verbose`. With `--reader`, every workflow also reads the window as a screen reader does and stops where something that can be clicked has no name. Use the [Windows checklist](../ROADMAP.md#windows-verification) for the remaining manual checks. The release executable built above omits the desktop probes.

## Tests of the extension API

`scripts/api-tests.mjs` runs the tests that VS Code has for its extension API inside the app. They come from the pinned archive of Code - OSS that the host is built from, so nothing is downloaded. Build the host and the app with the `smoke` feature first. Without arguments, the script runs all tests for one folder in about five minutes. Both arguments are regular expressions, for files and for the names of tests.

```sh
node scripts/api-tests.mjs
node scripts/api-tests.mjs "^workspace.test" "applyEdit"
node scripts/api-tests.mjs --several
```

`--several` runs those for a workspace with several folders. The results and the questions that the app asked are in `target/api-tests`. [failing.json](api-tests/failing.json) lists the tests that fail, with the reason. The script ends with an error if any other test fails, and also if one of these passes: take it out of the list then. Deleted files go to a temporary folder in place of the Recycle Bin, and the clipboard is left alone.

The built-in extensions of VS Code have tests of their own. `--extensions` runs those of the extensions whose name matches:

```sh
node scripts/api-tests.mjs --extensions .
node scripts/api-tests.mjs --extensions "^(css|html)"
node scripts/api-tests.mjs --extensions "^git$" "smoke.test"
```

Tests that need an editor run in the app. The others run in Node or in a page of the app. For CSS and HTML, they ask the app's own services in `host/builtin`. [extensions.mjs](api-tests/extensions.mjs) says for each extension how its tests run and which ones are left out, and [extensions.json](api-tests/extensions.json) lists those that fail, with the reason. The results are in `target/extension-tests`. Tests for accounts, chat and Settings Sync are left out, because the app has none of them, and so are those that need the internet.

## Syntax colors

VS Code has 109 samples of the languages that it colors and, for each word in them, its scopes and its color in ten themes. `scripts/colorize-tests.mjs` opens these samples in the app and compares what you would see. Samples and results come from the archive, nothing is downloaded. Build the host and the app with the `smoke` feature first.

```sh
node scripts/colorize-tests.mjs
node scripts/colorize-tests.mjs "\.(ts|js)$" --differences
```

`--differences` lists what has another color, with the scopes in VS Code and the name of the color in the app. The scopes must be the same everywhere. The colors must be the same in languages that the grammars of VS Code color. In those that the window colors itself, [expected.json](colorize-tests/expected.json) has the part that is the same in percent, and the reasons for the rest. The script ends with an error if a number changes in any direction. Write better numbers with `--save`.

## VS Code's own tests of the editor

`scripts/conform.mjs` runs unit tests of Code - OSS in Node and writes down what each command does to a text and its cursors. They come from the pinned archive that the host is built from, so nothing is downloaded. The results are in [src/workbench/smoke/conform](../src/workbench/smoke/conform). The desktop check `CONFORM` gives the same texts to the commands of the app.

```sh
node scripts/desktop-checks.mjs --probe CONFORM --verbose
```

[differences.json](../src/workbench/smoke/conform/differences.json) lists the cases that end in another way here, with the reason. The check fails if any other case does, and also if one of these agrees: take it out of the list then. Run `node scripts/conform.mjs` again after an update of Code - OSS.

With the name of a group, it writes only that one:

| Group | What it has |
| --- | --- |
| `lines` | Lines, words, comments, brackets and several cursors |
| `smart` | **Expand Selection** and **Shrink Selection** |
| `typing` | Typing, deleting, cursor keys and undo |
| `snippets` | Made-up snippets, and keys that go through their fields |
| `diffs` | Pairs of texts with the changes that VS Code finds between them. A Rust test in [src/workbench/diff](../src/workbench/diff) reads them. |

The script can also make up texts, cursors and commands. The kinds are `lines`, `words`, `cursors`, `comments`, `brackets`, `smart`, `indents` and `snippets`. The check then only counts what agrees and writes the differences to `conform.txt` in the temporary folder.

```sh
node scripts/conform.mjs fuzz words 1500 1 target/words.json
CODE_GPUI_CONFORM_CASES=target/words.json CODE_GPUI_CONFORM_PROBE=1 target/debug/code-gpui --smoke-test
```

`scripts/conform-functions.mjs` does the same for functions that the app has written itself in Rust. It runs the functions of Code - OSS in Node and writes down what they return. The unit tests of the app read these files.

| Group | What it has |
| --- | --- |
| `names` | The order of files, short labels, patterns such as `**/*.ts`, the text that replaces a match, and which files the fields of a search mean ([names.json](../src/workspace/conform/names.json)) |
| `terminal` | Links and words of a line in a terminal with the places that they open, and the order of suggestions, on Windows and elsewhere ([terminal.json](../src/terminal/conform/terminal.json)) |
| `shortcuts` | `keybindings.json` with mistakes, changes in such files and their layout, names of keys, and what the search in Keyboard Shortcuts finds ([shortcuts.json](../src/workbench/menus/user/shortcuts/conform/shortcuts.json)) |
| `settings` | Settings of several files together, and what the search in Settings finds, in its order ([settings.json](../src/workbench/settings/conform/settings.json)) |
| `matching` | What lists, Quick Open and the symbols of files and folders find for a text, in which order and with which letters marked, and how folding, nested files and the headers in the minimap come from a text ([matching.json](../src/workbench/conform/matching.json)) |

```sh
node scripts/conform-functions.mjs names
```

`many names 1000 1 out.json` makes up a thousand cases of each kind instead. `calls PLAN OUT` runs VS Code's own tests and writes down what they give to the functions in `PLAN`, and what comes back.

## VS Code's own tests of the parts around the editor

`scripts/conform-parts.mjs` gives examples to the code of VS Code that a part of the app stands for, and writes down what it answers. A Rust test of that part gives the same examples to the app. The examples come from VS Code's own unit tests, with some more around them.

```sh
node scripts/conform-parts.mjs
node scripts/conform-parts.mjs problems
cargo test filters_show_what_they_show_in_vs_code
```

| Part | What it has |
| --- | --- |
| `problems` | The filter of **Problems**: [cases.json](../src/workbench/problems/cases.json) |

## Speed

`scripts/speed.mjs` measures how long the app takes to start, how much the window works for a typed letter and a scrolled frame in files of 500, 10,000, 200,000 and 1,000,000 lines, how long a folder with 100,000 files takes in Explorer, Quick Open and Search, and how much memory stays after closing 200 files, 50 terminals and 20 web pages. `hosted` opens the 200 files with the extension host. The lines with `programs` and `others` count the programs below the app and their memory.

```sh
npm run build --prefix host
cargo build --release --locked --features smoke
node scripts/speed.mjs --save before.json
node scripts/speed.mjs --only large,start --against before.json
```

Save the numbers before a change and compare with them after it, on the same computer. On Windows, the work of the window is counted without that of other programs. It still grows on a busy computer, so the smallest value of several runs counts. The first run writes the files to `target/speed`. `node scripts/speed.mjs --help` lists the options.

## macOS

Use Xcode command line tools, the Rust toolchain pinned in this repository, and the official standalone Node.js 24 distribution with npm on `PATH`. An installation via nvm works. From the project root, run

```sh
npm ci --prefix host
npm run build --prefix host
cargo build --locked --release
scripts/package-macos.sh
"dist/Code GPUI.app/Contents/MacOS/code-gpui" .
```

For a debug bundle, run `cargo build --locked` and `scripts/package-macos.sh --debug`. The script packages the existing build and replaces the previous generated app in `dist`. It installs production npm dependencies in a staging directory and verifies the ad hoc signature. Keep the Cargo cache available for generating the Rust notices.

The app uses its own Node executable and Code - OSS host. Run `node scripts/smoke-package.mjs` after packaging to verify the runtime and the bundled TypeScript, JSON, CSS, HTML, Markdown and Emmet extensions with an empty `PATH`. The HTML checks include CSS value and JavaScript DOM completions. Pass `--extension` with a trusted extension directory or VSIX when launching the executable. Extensions have your user account's access to files and processes.

The scripts skip Developer ID signing and notarization. The [license of Code GPUI](../LICENSE) and the notices of everything inside are in `Contents/Resources/Notices`.

## Linux

There is no package for Linux yet. The app runs from the folder that you built it in, and uses the `node` that your shell finds:

```sh
npm ci --prefix host
npm run build --prefix host
cargo build --locked --release
node scripts/linux-desktop.mjs
```

The last line adds Code GPUI to the menu of your desktop. It also makes Code GPUI open `code-gpui:` links and `.code-workspace` files. All of this is only for your account and goes to `~/.local/share`. Run it again after you moved the folder. To undo it, run `node scripts/linux-desktop.mjs --remove`.

To make a package, install the files of `assets/linux` and the icons as they are, in the places that the script lists. They expect `code-gpui` on `PATH`. The app looks for `node` beside itself, and for the extension host in `../Resources/host`.

After a change to these files, run `node --test scripts/linux-desktop.test.mjs`.

## Check the code for another system

A change made on Windows can break the build on macOS or Linux. Find that out without such a computer:

```sh
rustup target add x86_64-unknown-linux-gnu aarch64-apple-darwin
node scripts/check-system.mjs linux
node scripts/check-system.mjs macos
```

This type-checks the app, then the tests and the desktop workflows. With `--clippy` it also runs Clippy, and warnings are errors. The first run takes some minutes. If the libraries of Rust for a system are missing, the script says how to get them.

Nothing gets linked, so you need no compiler, no SDK and no libraries of that system. `scripts/stand-in.rs` takes the place of the C compiler and of `pkg-config`. It makes empty files. The results are only good for this check, and Cargo keeps them in the folder of the target, apart from your own builds. If you build for that system on this computer in another way, run `cargo clean --target` with its name first.

The script can't tell whether the app links, starts or behaves well there. Tests have to run on the system itself, for example [on a computer of GitHub](../CONTRIBUTING.md#run-desktop-checks).
