# Debug a Counter program

The Counter extension contributes a debugger, a configuration provider and two commands. Its [standalone Node adapter](adapter.cjs) interprets a tiny language over the Debug Adapter Protocol (DAP). The instructions `add` and `sub` change one integer called `count`. The instruction `print` sends it to the Debug Console.

## Try it

Build the extension host as described in the [project README](../../README.md). Run these commands from the repository root.

```sh
npm run build --prefix host
cargo run --locked -- examples/counter-debug examples/counter-debug/demo.counter --extension examples/counter-debug
```

1. In `demo.counter`, click the gutter to the left of line 3 or put the caret there and press **F9**.
2. Press **F5**, review the configuration from [launch.json](.vscode/launch.json) and select **Debug Counter**. The program pauses on entry with `count` at 0.
3. Press **F10** to step over the first instruction. **Variables** now shows 2.
4. Press **F5** again. Execution pauses at line 3 with `count` at 7. Click **Evaluate…** and type `co` in the Debug Console. Accept `count` with **Tab**, then press **Return**. The console displays 7. Press **↑** to recall the expression.
5. Run **Counter: Inspect Session** in the Command Palette to ask the extension for the session name, current value, breakpoint count and stack frame ID.
6. Resume with **F5** to print 7 and 4, or stop with **⇧F5**. Use **Run** in the application menu if your keyboard maps the function keys to system controls.

**Counter: Debug Active File** exercises `vscode.debug.startDebugging`. A native picker appears even when an extension proposes a single launch. Press **Escape** to cancel. Opening a folder alone never starts a debug configuration.

## Inspect the counter

When the debugger pauses on `add 2`, look for `count = 0` at the end of the line. Press **F10** and `count = 2` appears beside `add 5`. The extension supplies a variable lookup for each paused instruction. These labels leave the file unchanged. Set `debug.inlineValues` to `off` to hide them.

While paused in `demo.counter`, hover over `add`, `sub` or `print`. You can also place the caret on the instruction and run **Debug: Show Hover**. The extension maps each instruction to the expression `count`. Step with **F10** and hover again to see the new value.

## Step backward

With the program paused at line 3, choose **Run → Step Back**. The debugger returns to line 2 with `count` at 2. **Run → Reverse Continue** goes back to the previous recorded breakpoint or, if there is none, the start of the program. Press **F5** to run forward to line 3 again. Counter restores values and hit counters as it rewinds. Previously printed output stays in the console. Breakpoint edits apply to future execution.

## Run two sessions

Start **Debug Counter** with **F5** and step once with **F10**. With `count` at 2, click **+** in the Run and Debug toolbar and select **Counter from ten**. This second program starts at 10. Click the session name above the toolbar and select **Debug Counter**. Its value is still 2. Press **Shift+F5** to close it and return to **Counter from ten**. Press **Shift+F5** again to finish.

To compare their consoles, start both programs again. Evaluate `count` in **Counter from ten**, then type a draft and leave it in the input. Select **Debug Counter** in the Debug Console header and evaluate `count` there. The second console shows 0. Switch back to see 10 and your unfinished draft. Stop **Counter from ten** and select its ended console to review the output. **Clear Console** removes the ended transcript while **Debug Counter** keeps running.

To start both programs as one group, press **F5** and select **Compare counters**. Both sessions pause at the start of the same program. The first starts at 0 and the second at 10. Step once with **F10**, then select the other session in Run and Debug or choose **Debug: Focus Next Session**. Check that only the first value advanced to 2. Stepping the second session now changes its value to 12.

The sample compound sets `stopAll` to `true`, so **⇧F5** ends both members and leaves other launches running. With `stopAll` set to `false`, **⇧F5** ends only the selected member. Use **Debug: Stop Launch Group** to finish the compound or **Debug: Stop All Sessions** to end every group.

## Watch and change a value

Use **+** beside **Watch** to add `count`. It follows the selected frame while you step through the program. While paused, double-click `count` in **Variables** and enter another integer. Both rows update and the program resumes with the new value. The workspace remembers the expression across runs and clears the value when execution resumes.

Open `program` in **Variables** to see the current line. The next instruction shows an eye, because the adapter only reads it on request. Click the eye to see it. Right-click `program` and choose **Copy Value** to copy both as JSON.

## Break on a function

Remove the line breakpoint with **F9**. Choose **Run → Add Function Breakpoint…** and enter `print`. Open **…** on the new entry and set **Hit Count** to `2`. Start **Debug Counter**, then resume from the entry stop. Execution pauses at the second `print`, on line 5, with `count` at 4. You can also break on `add` and `sub`.

## Break when a value changes

Start **Debug Counter** without line or function breakpoints. At the entry stop, right-click `count` in **Variables** or **Watch**, choose **Add Data Breakpoint…** and select **Break on Value Change**. Under **Breakpoints**, set its condition to `count == 4` and press **F5**. The debugger pauses after subtraction, with the next instruction selected. To monitor reads as well, choose **Break on Value Access** when creating the breakpoint.

## Conditional breakpoints and logpoints

Right-click the gutter beside line 3 and choose **Add Conditional Breakpoint…**, or **Edit Breakpoint…** if there is one. Enter `count == 7`. The list below the input leads to the other fields. **Hit Count** accepts a positive integer in this adapter. The counter advances when the condition matches. Use **Log Message** with `Count is {count}` to print the value and continue without pausing. To clear a field, open it again and submit an empty value. **F9** removes the entire breakpoint.

While the program is paused, a line such as `sub 3` with a breakpoint shows a faint circle before its number. Click it to add a second breakpoint there. This sample runs a line at once, so both stop at the line.

These controls are also in the Command Palette. Other adapters define their own expression syntax. When an adapter lacks a requested capability, the view marks the point unverified and explains which feature is unavailable.

## Scope

- Only use trusted workspaces, adapters, launch configurations and extensions. These programs run with your account's permissions. Save source changes before launching. The adapter reads the files on disk.
- The selected session supplies the stack, variables and watches. Use **F6** to pause a running program, **F11** to step into an instruction and **⇧F11** to step out. Counter has one stack frame, so its step commands behave alike.
- The host reads a JSONC `.vscode/launch.json`. When the workspace has no configurations, it offers debugger contributions and initial configuration providers. It accepts launch and attach requests and resolves workspace and active file variables, including `${workspaceFolder}`, `${file}`, `${relativeFile}` and `${fileBasename}`.
- Source breakpoints last for the window session. Their line numbers stay fixed across edits. The native view shows up to 50 stack frames and 500 variable rows, opens local source files and can evaluate expressions in the selected frame.
- Compounds can reference local configurations by name or use `{ "folder": "API", "name": "Serve" }` to select a folder in a multi-root workspace. All groups share one task runner. Pre-launch tasks run in order. Place a long-running background watcher last, since it occupies the runner until its group finishes. Other launches without pre-launch tasks can still start. Post-debug tasks are reviewed after the last member exits and any debug watcher releases the task runner.
- Counter uses local files. For adapters that supply a positive `sourceReference`, selecting the stack frame requests the source from that adapter even if a file with the same path exists locally. These tabs are read-only and close with the session.
- For adapters that report loaded sources, **Debug: Open Loaded Script…** lists the active session’s files and generated scripts.
- Terminal requests, breakpoints in virtual sources, debug-server overrides and remote workspaces remain unsupported.

## Tests

```sh
npm run build --prefix host
(cd host && node --test test/debug.test.mjs)
CODE_GPUI_DATA_DIR="$PWD/target/smoke/data" cargo run --locked --features smoke -- --smoke-test
```

The host tests exercise the executable Counter adapter and a separate inline adapter. The native smoke test requires a macOS desktop session. It uses a disposable workspace, sends native keystrokes and a gutter click, checks the paused value and evaluates `count`. A screenshot is written to `target/smoke/debug.png`.
