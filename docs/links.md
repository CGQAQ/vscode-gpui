# Links to websites

A link to a website opens in your browser. Before that, Code GPUI shows the address and asks, unless you trust the site.

## Answer the question

| Button | What it does |
| --- | --- |
| **Open** | Opens the page this time |
| **Copy** | Copies the address and opens nothing |
| **Configure Trusted Domains** | Lets you trust the site, or everything |

The question shows the whole site. If an address is long, the middle of the part after `?` is left out.

These links open without a question:

- Links in files, in notebooks and in web pages that extensions show, if you trust the folder. Turn on `workbench.trustedDomains.promptInTrustedWorkspace` to have the question there, too.
- Pages of this computer, such as `http://localhost:3000`.
- Sites that you trust.
- An address that you type in Quick Open.

An address with a name or password in front of the site, such as `https://me@example.com`, always asks unless you trust all domains. Extensions can't open such an address at all.

## Links in a file

Hold Ctrl (⌘ on macOS) and click an underlined address or path in a text. With Alt as well, a file opens beside the editor. **Open Link** does the same for the link at the cursor. A path can end with a place, such as `#L12` or `#L2,3-L4,5`. Set `editor.links` to `false` to have no links in texts.

## Links that start other programs

An extension can open more than websites, for example a meeting in its app, or a file. Such an address never opens without a question. The question names the program, or the kind of address if the system doesn't tell the program. It shows the whole address, and for a file its path. Trusted domains don't change this, not even the rule for all of them.

An address for a mail opens your mail program at once, because nothing is sent from there without you.

## Trust a site

Choose **Configure Trusted Domains** in the question, and then what to trust: this site, its domain with everything below it, or all domains. The page opens afterwards.

**Manage Trusted Domains** in the Command Palette opens the list as a file. Changes count when you save it. All windows and profiles share the list.

| Rule | What it covers |
| --- | --- |
| `https://example.com` | This site with `https` |
| `https://example.com:8080` | This site at one port |
| `https://example.com:*` | This site at every port |
| `https://example.com/docs` | This page and those below it, but not `/docsearch` |
| `example.com` | This site with `http` or `https` |
| `*.example.com` | `example.com` and all names below it |
| `http://192.168.0.*` | All addresses that start like this |
| `*` | All websites. There are no questions about them any more. |

If the file has a mistake, no rule counts until you correct it.

## Choose a browser

| Setting | What it does |
| --- | --- |
| `workbench.externalBrowser` | `edge`, `chrome`, `firefox`, or the absolute path of a browser. When it is empty or the browser is missing, the default browser of the system opens the page. |

Some pages can open [in a tab of the editor](built-in-extensions.md#pages-in-a-tab) instead.

## Type an address

**Developer: Open URL** asks for an address and opens it like a link. It also opens files with an address such as `file:///C:/notes.txt`. Next time it starts with the last address of this folder.
