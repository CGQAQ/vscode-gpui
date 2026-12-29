# Accounts of extensions

Some extensions let you sign in to a service, and other extensions can then use that account. Code GPUI has no sign-in of its own. The accounts are there after you install an extension that brings them.

The **Accounts** button is above the gear at the end of the activity bar. While the icons are at the top or at the bottom of the side bars, both buttons are at the right end of the title bar.

## See who is signed in

The menu lists each account with the service it belongs to, for example **alice (GitHub)**. **Sign Out** first names the extensions that use the account and asks. Then the extension that brought the account ends its sessions.

A service is missing until its extension has started. If the extension cannot say who is signed in, the menu says that the service is currently unavailable. It asks again each time you open the menu.

## Answer an extension

An extension that needs an account asks right away. The question shows the extension, the service and the permissions that it wants. If you have several accounts, choose one in the list, or choose **Sign in to another account**.

Other extensions wait until you have time. The button then has a number, and the menu ends with lines such as **Sign in with GitHub to use Notes (1)** or **Grant access to GitHub for Notes... (1)**. Choose a line to answer it. You can also leave it there. The extension gets no account until you answer.

## Decide who may use an account

An extension that you allowed keeps its access, also after a restart. **Manage Trusted Extensions** in the menu of an account shows all of them and when they last used it. Clear the check box of an extension to take the access back.

If you have several accounts of a service, each extension remembers the one that you chose. Change it with **Manage Extension Account Preferences...** in the Accounts menu, or with **Account Preferences** in the menu of the extension in the Extensions view. The choice is for this folder. Folders without a choice of their own use the latest one.

Code GPUI stores the names of accounts and extensions in its data folder, but no passwords or access tokens. Those stay with the extension that brought the account. Most extensions let Code GPUI keep them safe: Windows encrypts them for your user, and on macOS they are in the keychain.

## Where secrets are on Linux

What an extension keeps secret goes into the keyring of your desktop. So do the passwords for [proxies](network.md#sign-in-to-a-proxy) that Code GPUI remembers. This works with GNOME Keyring, with newer versions of KWallet, and with every other program that offers the *Secret Service*. If the keyring is locked, your desktop asks for its password.

Without a keyring, or if you don't unlock it, everything works until you quit. Then the sign-ins are gone. Code GPUI tells you this when the first of them has no safe place. You can:

- Install and start a keyring, for example the package `gnome-keyring`. Then start Code GPUI again.
- Choose **Keep Them in a File**. The files are in `~/.code-gpui/secrets`, and only your user can read them. They are not encrypted, so a backup or an administrator can show what is in them.

Your choice is the line `"password-store": "basic"` in `~/.code-gpui/argv.json`, as in VS Code. Remove it to use the keyring again after a restart. The sign-ins don't move from the files to the keyring, so sign in once more. For one start only there is `code-gpui --password-store basic`.

## Hide the button

Right-click the button and choose **Hide Accounts**. To bring it back, right-click the activity bar and check **Accounts**. In the title bar, right-click the gear instead.

## Commands

| Command | What it does |
| --- | --- |
| Accounts: Manage Accounts | Choose an account, then see its extensions or sign out |
| Accounts: Manage Trusted Extensions For Account | Choose which extensions may use an account |
| Accounts: Manage Extension Account Preferences... | Choose the account that an extension uses |
| Accounts: Sign Out... | Choose a service and an account to sign out of. It also starts the extension that brings the service. |

Two more commands open the menus of the buttons. They are not in the Command Palette, but you can [give them shortcuts](settings.md#add-a-shortcut-in-json): `workbench.actions.accounts` and `workbench.actions.manage`.

**Authentication: Remove Dynamic Authentication Providers** has nothing to remove. Code GPUI forgets the sign-in for an MCP server after each inspection.
