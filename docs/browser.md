# Browser tabs

A browser tab shows a web page next to your files. Run **Browser: Open Integrated Browser**, or press Ctrl+Alt+/ (Cmd+Option+/ on macOS). The browser of the system draws the page: WebView2 on Windows and WebKit on macOS. On Linux it is a [browser that you installed](#on-linux), such as Chromium or Chrome.

On macOS and Linux browser tabs can do less. What works on Windows only says so below.

## Go to a page

Type into the address bar and press Enter.

- An address opens. `localhost:3000` and `example.org` get `http://` in front.
- Other text becomes a search. Choose the search engine with `workbench.browser.searchEngine`, or `none` to open only addresses.

While you type, a list offers pages from the history, your favorites and, in an empty tab, the other browser tabs. Use the arrow keys and Enter, or click. The button at the end of a row removes it from the history or from the favorites. Escape closes the list. Escape again brings back the address of the page.

| Key on Windows and Linux | Key on macOS | What it does |
| --- | --- | --- |
| Ctrl+L | Cmd+L | Go to the address bar |
| Alt+Left, Alt+Right | Cmd+[, Cmd+] | Go back and forward |
| Ctrl+R or F5 | Cmd+R | Load the page again |
| Ctrl+Shift+R or Ctrl+F5 | Cmd+Shift+R | Load the page and all its files again from the server |
| Ctrl+T | Cmd+T | Open an empty browser tab |
| Ctrl+Shift+A | Cmd+Shift+A | List the browser tabs |
| Ctrl+D | Cmd+D | Add the page to the favorites, or remove it |
| Ctrl+H | Cmd+Y | Show the history |
| Ctrl+F | Cmd+F | Find in the page |
| F3, Shift+F3 | Cmd+G, Cmd+Shift+G | Go to the next or previous match |
| Ctrl+=, Ctrl+- | Cmd+=, Cmd+- | Make the page larger or smaller |
| Ctrl+0 on the number pad | Cmd+0 | Go back to the usual size |
| F12 | F12 | Open the developer tools, not on Linux |

Your other [shortcuts work in a page](shortcuts.md#keys-in-pages) too, unless the page uses the key itself.

While a page loads, the reload button stops it. A click on that button with Alt loads everything again. The other commands are in the menu at the end of the bar and in the palette under **Browser**.

## Tabs

A link that wants a new window gets a tab next to its page. Ctrl+click a link (Cmd+click on macOS) to open it behind the page. A page can open tabs only when you click.

On Windows and Linux, right-click a page for its menu: open or copy links and pictures, and cut, copy and paste in fields. On macOS WebKit shows a menu of its own. Right-click a browser tab to duplicate it or to close all browser tabs of the group.

**Quick Open Browser Tab…** lists all browser tabs with buttons to close them. The globe in the title bar does the same.

Your browser tabs come back when you open the folder again. The pages in front load at once. Each of the others loads when you go to its tab. Forms that you filled in and the way back to earlier pages are gone. Private tabs come back too, but without what they stored. **View: Reopen Closed Editor** brings back a tab that you closed.

## Size

A page has the zoom of the window. To use another size for all pages, set `workbench.browser.pageZoom`. If you zoom a page, all pages of its site get this size, and they keep it.

## Pages on a phone

Choose **Device Emulation** in the menu at the end of the bar to see a page as a phone or tablet shows it. A second bar opens:

- **Dimensions** is the size of the screen. An empty field takes the size of the tab. The button between the fields swaps them.
- **DPR** says how many dots of the screen a pixel of the page has.
- **Scale** makes the page smaller or larger in the tab. **Auto** shows all of it.
- **Apply Preset** has an iPhone 15 Pro, an iPhone SE, a Pixel 8 and an iPad Mini.
- **Set User Agent** changes the name of the browser that sites get. Reload the page to use it.
- **Mobile Emulation** turns the mouse into a finger, and pages use their layout for phones.
- **Reset** takes everything back, and **Close** also closes the bar.

Drag the handles beside and below the page to change its size. Double-click one to fill the tab again.

WebKit on macOS can't pretend to be a phone, so Code GPUI gives the page its size and tells its scripts the rest. Some things are different there:

- Styles that ask for a finger, such as `@media (pointer: coarse)`, still find a mouse. Scripts that ask get the right answer.
- A page without a layout for phones is as narrow as the phone. A real one would show it small, with 980 pixels.
- Only one finger can touch the page.
- Reload the page after you turn on **Mobile Emulation**, as many pages look for a touch screen only once.

## Find in a page

Press Ctrl+F (Cmd+F on macOS) and type. All matches have a color, and their number stands beside the field. Enter goes to the next one and Shift+Enter to the previous one. The button in the field is for capital letters. Escape closes the search and selects the last match.

On macOS and Linux the search leaves out the text of input fields and frames of other sites. macOS 13 and the first versions of 14 can only go from one match to the next.

## Developer tools

Press F12, or use the button at the end of the bar. The tools have a window of their own: those of Chromium on Windows, and the Web Inspector of WebKit on macOS. There, **Inspect Element** in the menu of the page opens them too. On Linux there are none. Choose **Open in External Browser** in the menu at the end of the bar to look into the page with your browser.

An extension that wants to look into a page asks you first. On Windows and Linux it then gets everything that these tools have for this page, and it can open more tabs. It can run scripts there and see what you type, so allow only extensions that you trust. On macOS it can only read the page.

To debug the scripts of a page yourself, use [a configuration for browser tabs](debugging-pages.md#a-browser-tab).

## Files

Right-click an HTML file in Explorer or on its tab and choose **Open in Integrated Browser**, or click the globe above the editor. The page can use the other files of your workspace. It can't read files outside of it. The folder has to be [trusted](extensions.md).

The address of such a tab can't be changed. Its links open in tabs of their own.

When a program changes the file, the page loads again. The reload button then has two arrows. Turn this off for a tab with **Refresh Automatically** in the menu at the end of the bar, or for all with `workbench.browser.autoReloadOnFileChange`.

Files that end in `.mht` or `.mhtml` have a page with all its pictures in one file. Their scripts don't run.

On macOS we could not try pages of workspaces with several folders yet. If a page can't read the files of the other folders there, open its folder alone.

## Cookies and other data

Sites can store data such as cookies. `workbench.browser.dataStorage` says where:

| Value | Where |
| --- | --- |
| `default`, `global` | In one place for all folders |
| `workspace` | In a place of its own for each folder |
| `ephemeral` | Nowhere. When the tab closes, everything is gone |

The setting is for new tabs. A tab that opens from a page shares the data of this page. In a folder that you don't [trust](extensions.md), tabs are always `ephemeral`.

The history, permissions and accepted certificates belong to the data too. **Clear Storage** in the menu at the end of the bar removes all of it. The palette has a command for each place.

On macOS 13 the data only lasts until you quit Code GPUI, as WebKit can't keep it apart from that of other pages there.

## Permissions

A page has to ask before it uses your location, camera, microphone or clipboard, or shows notifications. **Allow** and **Block** count for the whole site from then on. **Cancel** says no until you load the page again.

**Browser: Site Permissions** lists what the site of the page may do. Use the buttons of a row to allow or block something, or to go back to the question. Then choose **Save Changes** or press Enter.

Pages can't use devices such as USB, serial ports or Bluetooth.

Notifications of a page are those of your system. A click on one shows the tab again. On macOS and Linux they only come from open tabs.

macOS asks too, the first time that a page uses the location, the camera, the microphone or notifications. You can change these answers in **System Settings > Privacy & Security** and **Notifications**. We could not try the location and the notifications on a Mac yet.

## Messages and sign-ins

A page can show a message or ask for something. The page waits until you answer. On macOS and Linux its second message offers to show no more of them, until another page comes.

If a site asks for a name and a password, a dialog opens. On Linux you type them at the top of the window instead, and Escape says no. You see it if others in the network could read the password. Code GPUI doesn't keep either.

## Downloads

When a page wants to save a file, Code GPUI asks you first, with the name, size and site. Then you choose the place. A message tells you when the file is there. On macOS a file that is not complete has a name that ends in `.part`.

## History and favorites

The history has the pages and files that you opened in browser tabs. Each [place for data](#cookies-and-other-data) has its own, so that of `ephemeral` tabs goes away with them. Favorites belong to the folder that is open. Both are in the file `browser.json` in the data folder of Code GPUI, and nothing of them leaves your computer.

**Browser: History** lists the pages by day. Its buttons remove a page, a day or everything.

## Pages that don't load

If a page can't be loaded, the tab shows the reason and its code, such as `ERR_CONNECTION_REFUSED (-102)`.

If the certificate of a site is not valid, the page stays closed. The tab shows the certificate. **Proceed anyway (unsafe)** accepts it for this site for a week. The address bar then says **Not Secure**. Click that and choose **Revoke and Close** to take it back.

## On Linux

Browser tabs need [Chromium or a browser made of it](extension-ui.md#pages-on-linux), as the pages of extensions do. It runs without a window, and ends with the last tab.

It has a profile of its own. So sites don't know you in a tab until you sign in there, and your browser doesn't see what you do in the tabs. If the browser is a Snap package, the data is in `~/snap/NAME/common/code-gpui`, as such a browser can't use hidden folders.

- **Clear Storage** loads the open tabs again. They can't go back to earlier pages then.
- Some sites could think that a program uses them. They ask whether you are a person, or send you away. Open them in your browser.
- We have only tried this with Microsoft Edge on Windows. [Tell us](../CONTRIBUTING.md) if a page doesn't work on your computer.

## Settings

| Setting | What it does |
| --- | --- |
| `workbench.browser.openLocalhostLinks` | Open links to servers on this computer in a browser tab, such as `http://localhost:3000`. This is for links in hovers, in files, in notebooks, in problems and on pages of extensions. |
| `workbench.browser.searchEngine` | `bing`, `google`, `yahoo`, `duckduckgo` or `none` |
| `workbench.browser.newTabPlacement` | `sideGroup` opens browser tabs in a group to the side, and `window` in a window of their own. The group or window is locked, so files open elsewhere. |
| `workbench.browser.showInTitleBar` | Show the globe in the title bar: `true`, `false`, or `whenOpen` while a browser tab is open |
| `workbench.browser.pageZoom` | `Match Window`, or a size from `25%` to `500%` |
| `workbench.browser.userAgent` | The name of the browser that sites get. A device can have another one. |
| `workbench.browser.dataStorage` | Where sites [store data](#cookies-and-other-data): `default`, `global`, `workspace` or `ephemeral` |
| `workbench.browser.autoReloadOnFileChange` | Load the page of a file again when the file changes |
| `workbench.browser.maxHistoryEntries` | How many pages the history keeps, up to 10,000. With `0` it keeps none. |

## What a page can't do

A page has no access to the editor, to extensions or to files. It can't open windows without a click, and it can't save files without a question. The [guide to pages in tabs](built-in-extensions.md#pages-in-a-tab) shows how to choose what opens an address.
