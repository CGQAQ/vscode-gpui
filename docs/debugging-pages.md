# Debug pages in Chrome and Edge

- [Start](#start)
- [Write a configuration](#write-a-configuration)
- [Find your files](#find-your-files)
- [Start the server, too](#start-the-server-too)
- [A browser that runs already](#a-browser-that-runs-already)
- [A browser tab](#a-browser-tab)
- [Performance profiles](#performance-profiles)
- [What is missing](#what-is-missing)

The [debugger for JavaScript](debugging-javascript.md) also stops in pages, if Chrome or Edge is on this computer. You need no extension. The page [Debugging](debugging.md) explains breakpoints, values and the Debug Console.

## Start

Open an HTML file and press **F5**. Choose the browser, and the page opens with the debugger.

For an address, choose **Debug: Open Link** and type it, such as `localhost:3000`. In a [JavaScript Debug Terminal](debugging-javascript.md#the-debug-terminal), hold Ctrl (⌘ on macOS) and click an address of this computer. The setting `debug.javascript.debugByLinkOptions` does the same for every terminal with `always`, and for none with `off`.

The browser starts with a profile of its own for each folder. So you aren't signed in there, and your bookmarks and extensions are missing. What you do in it stays for the next time. **Stop** closes it.

The call stack lists each page, frame of another site, worker and service worker by itself. A page that opens another one gets a second entry. **Restart** loads the page again.

## Write a configuration

Add one to [`launch.json`](debugging.md#write-a-configuration) with **Chrome: Launch** or **Edge: Launch**:

```json
{
  "type": "chrome",
  "request": "launch",
  "name": "My page",
  "url": "http://localhost:8080",
  "webRoot": "${workspaceFolder}/public"
}
```

The type is `chrome` or `msedge`. The file suggests all properties and explains them. These are the most common ones:

| Property | What it does |
| --- | --- |
| `url`, `file` | The address of the page, or a file |
| `webRoot` | The folder that the server shows |
| `server` | [A server to start first](#start-the-server-too) |
| `runtimeExecutable` | An edition, such as `beta` or `canary`, or the path of another browser that is made from Chromium |
| `runtimeArgs` | Arguments for the browser, such as `["--headless=new"]` for one without a window |
| `userDataDir` | A folder for the profile |
| `cleanUp` | `onlyTab` leaves the browser open at the end |
| `skipFiles` | [Files that you don't want to see](debugging-javascript.md#files-that-you-dont-want-to-see). Patterns can also be addresses |
| `disableNetworkCache` | `false` lets the browser keep files. At first it loads them again each time |

A [server that is ready](debugging.md#open-the-page-of-a-server) can open its page with the debugger as well.

## Find your files

The debugger looks for `http://localhost:8080/js/app.js` in `webRoot`, at `js/app.js`. If an address has another folder, say so in `pathMapping`:

```json
"pathMapping": { "/static": "${workspaceFolder}/assets" }
```

It reads source maps from the server or from beside the file, so breakpoints work in TypeScript and in the files of a bundle. If the names in a map lead to another place, correct them with `sourceMapPathOverrides`. `${webRoot}` can be part of these paths.

A file that isn't on this computer opens as a copy that you can only read.

## Start the server, too

With `server`, the page waits until its server answers:

```json
"server": { "command": "npm start" }
```

`command` runs in the debug terminal. With `program` instead, a file runs in Node.js. All [properties for Node.js](debugging-javascript.md#write-a-configuration) are possible. The server has the debugger, too, and ends together with the page.

## A browser that runs already

Start the browser with `--remote-debugging-port=9222` and with a profile of its own (`--user-data-dir`), because new versions don't let anybody debug the usual one. Then use a configuration with `"request": "attach"` and `"port": 9222`.

| Property | What it does |
| --- | --- |
| `urlFilter` | Only pages with this address, such as `localhost:*/app*` |
| `targetSelection` | `pick` asks which page you mean |
| `address` | Another computer |
| `restart` | Connects again if the connection ends |

**Disconnect** leaves the browser and its pages alone.

Anybody on your computer can control a browser with such a port. Close it when you are done.

## A browser tab

On Windows and Linux the page can also be in a [browser tab](browser.md) of Code GPUI. Then you see it next to your files, and you don't need Chrome or Edge on Windows. Use **Integrated Browser: Launch**:

```json
{
  "type": "editor-browser",
  "request": "launch",
  "name": "My page",
  "url": "http://localhost:8080",
  "webRoot": "${workspaceFolder}/public"
}
```

`file` opens a [file](browser.md#files) of your workspace instead. `webRoot`, `pathMapping`, `server`, `skipFiles` and the properties for source maps work as above. Those for the program of a browser don't count here.

**Integrated Browser: Attach** connects to a tab that is open. You choose it from a list. With `urlFilter` the debugger takes the tab with this address, if only one fits.

The tab stays open when you stop. If you close it, debugging ends. A tab that the page opens isn't part of it.

## Performance profiles

**Debug: Take Performance Profile** works for pages and workers, too. See [Performance profiles](debugging-javascript.md#performance-profiles).

## What is missing

- Names that a tool has made shorter stay short in **Variables** and in the call stack. Lines and files are your own.
- Files of other sites aren't found in your folder, unless `pathMapping` names their addresses.
- The debugger works with folders of this computer, not with those of [other computers](remote.md).
- On macOS, pages in [browser tabs](browser.md) can't be debugged. WebKit only has [developer tools](browser.md#developer-tools) in a window of their own.
- Firefox and Safari need an extension.
