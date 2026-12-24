# Browser tabs

A browser tab shows a web page next to your files. Run **Browser: Open Integrated Browser**, or press Ctrl+Alt+/ (Cmd+Option+/ on macOS). The browser of the system draws the page: WebView2 on Windows and WebKit on macOS.

## Go to a page

Type into the address bar and press Enter.

- An address opens. `localhost:3000` and `example.org` get `http://` in front.
- Other text becomes a search. Choose the search engine with `workbench.browser.searchEngine`, or `none` to open only addresses.

While you type, a list offers pages from the history, your favorites and, in an empty tab, the other browser tabs. Use the arrow keys and Enter, or click. The button at the end of a row removes it from the history or from the favorites. Escape closes the list. Escape again brings back the address of the page.

| Key on Windows | Key on macOS | What it does |
| --- | --- | --- |
| Ctrl+L | Cmd+L | Go to the address bar |
| Alt+Left, Alt+Right | Cmd+[, Cmd+] | Go back and forward |
| Ctrl+R or F5 | Cmd+R | Load the page again |
| Ctrl+Shift+R or Ctrl+F5 | Cmd+Shift+R | Load the page and all its files again from the server |
| Ctrl+T | Cmd+T | Open an empty browser tab |
| Ctrl+Shift+A | Cmd+Shift+A | List the browser tabs |
| Ctrl+D | Cmd+D | Add the page to the favorites, or remove it |
| Ctrl+H | Cmd+Y | Show the history |

While a page loads, the reload button stops it. A click on that button with Alt loads everything again. The other commands are in the menu at the end of the bar and in the palette under **Browser**.

## Tabs

A link that wants a new window gets a tab next to its page. Ctrl+click a link to open it behind the page. A page can open tabs only when you click.

Right-click a page for its menu: open or copy links and pictures, and cut, copy and paste in fields. Right-click a browser tab to duplicate it or to close all browser tabs of the group.

**Quick Open Browser Tab…** lists all browser tabs with buttons to close them. The globe in the title bar does the same.

Browser tabs do not come back after a restart.

## Files

Right-click an HTML file in Explorer or on its tab and choose **Open in Integrated Browser**, or click the globe above the editor. The page can use the other files of your workspace. It can't read files outside of it. The folder has to be [trusted](extensions.md).

The address of such a tab can't be changed. Its links open in tabs of their own.

This works on Windows only.

## History and favorites

The history has the pages and files that you opened in browser tabs, for all folders together. Favorites belong to the folder that is open. Both are in the file `browser.json` in the data folder of Code GPUI, and nothing of them leaves your computer.

**Browser: History** lists the pages by day. Its buttons remove a page, a day or everything.

## Pages that don't load

If a page can't be loaded, the tab shows the reason and its code, such as `ERR_CONNECTION_REFUSED (-102)`.

If the certificate of a site is not valid, the page stays closed. The tab shows the certificate. **Proceed anyway (unsafe)** accepts it for this site for a week, or until you close the window. The address bar then says **Not Secure**. Click that and choose **Revoke and Close** to take it back. This works on Windows only.

## Settings

| Setting | What it does |
| --- | --- |
| `workbench.browser.openLocalhostLinks` | Open links to servers on this computer in a browser tab, such as `http://localhost:3000`. This is for links in hovers, in files, in notebooks, in problems and on pages of extensions. |
| `workbench.browser.searchEngine` | `bing`, `google`, `yahoo`, `duckduckgo` or `none` |
| `workbench.browser.newTabPlacement` | `sideGroup` opens browser tabs in a group to the side. The group is locked, so files open elsewhere. |
| `workbench.browser.showInTitleBar` | Show the globe in the title bar: `true`, `false`, or `whenOpen` while a browser tab is open |
| `workbench.browser.maxHistoryEntries` | How many pages the history keeps, up to 10,000. With `0` it keeps none. |

VS Code can also open browser tabs in a window of their own. That is not available.

## What a page can't do

A page has no access to the editor, to extensions or to files. It can't open windows without a click, and it can't download files. The [guide to pages in tabs](built-in-extensions.md#pages-in-a-tab) shows how to choose what opens an address.
