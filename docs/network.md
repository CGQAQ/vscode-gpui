# Ports and proxies

## Forward a port

A service on this computer can get a second address. This helps if something else needs its usual port, or to see a service that an extension started.

In a trusted folder, run **Ports: Forward a Port...** and type a port such as `3000`, or an address such as `localhost:3000` or `[::1]:3000`. Check it and choose **Forward Locally**. The new address begins with `127.0.0.1`, so only programs on this computer can use it.

The tab **Ports** in the panel lists your ports. **Ports: Focus on Ports View** opens it.

| Do this | Windows and Linux | macOS |
| --- | --- | --- |
| Name a port | F2 | Enter |
| Stop it | Delete | ⌘⌫ |

The buttons of a row also copy its address, open it in your browser or show it in an editor. The menu of a right click changes the port on your side, and chooses `https` for its links. The last row forwards one more port.

Ports end when you close the window, change its folders or restart the extension host.

`remote.portsAttributes` gives a port a name and says what happens with it. The name of an entry is a port, a range or a host with a port. `remote.otherPortsAttributes` is for all others.

```json
"remote.portsAttributes": { "3000": { "label": "Web", "protocol": "https" } }
```

If an extension wants to forward a port, a question names it. **Use Extension Provider** lets that extension carry the traffic. Choose it only if you trust the extension with it.

On your own computer, Code GPUI doesn't find open ports by itself, and other computers can't reach the ones that you forward. In a window for [another computer](remote.md#ports), this view lists the ports over there, and many of them come by themselves.

### Check a forwarded port

**Ports: Verify Browser Connection...** sends one `HEAD /` request through a port and shows the status that comes back. Any status means that the connection works. It sends no cookies, follows no redirects and gives up after five seconds. It doesn't work for `https` or for ports that an extension forwards.

## Use a proxy

Code GPUI uses the proxy of your system, like a browser. This is for extensions, for the search on Open VSX and for new versions of the app.

| System | What it uses |
| --- | --- |
| Windows | The proxy in the settings of Windows, a script (PAC), or a script that Windows finds in the network (WPAD) |
| macOS | The proxy in the settings of macOS, a script (PAC), or the script that a network has at `http://wpad/wpad.dat` (WPAD) |
| Linux with GNOME | The proxy in the settings of GNOME, a script (PAC), or a script in the network (WPAD) |

Environment variables such as `HTTPS_PROXY` come before the system, and `http.proxy` comes before both. Search the settings for `@id:http.*` to change this.

| Setting | What it does |
| --- | --- |
| `http.proxy` | The address of the proxy |
| `http.noProxy` | A list of hosts that need no proxy. `*` stands for all of them |
| `http.proxySupport` | `off` uses no proxy for extensions |
| `http.systemCertificates` | `false` leaves out the certificates of the system |

These settings only count in your own settings. A folder can't send the traffic somewhere else.

Some proxies look into encrypted connections and sign them with a certificate of their own. If your system trusts that certificate, Code GPUI does too.

The system runs the script. On Linux this needs `gdbus` and the helper for proxies of GNOME, which most systems have in the package `glib-networking`.

A script only learns the place, such as `https://open-vsx.org`, and its answer counts for five minutes. If a proxy doesn't answer, Code GPUI tries the next one of the script. If a search for extensions fails, the Extensions view says what the proxy answered.

## Sign in to a proxy

Some proxies want to know who you are. A question then names the proxy. Your answer is for extensions, for the search on Open VSX and for new versions of the app, so the question comes only once.

| Choose | What happens |
| --- | --- |
| **Use My Account** | Your system proves who you are, without your password. The setting `http.proxyKerberosAllowedProxies` remembers that you agreed |
| **Sign In and Remember…** | You type a name and a password. Windows and macOS keep them encrypted. On Linux [the keyring](accounts.md#where-secrets-are-on-linux) has them |
| **Sign In…** | The same until you quit Code GPUI |
| **Cancel** | The request fails. Others don't ask again for a minute |

You only see what the proxy takes. If it doesn't accept a password, the question comes again. A password for a proxy that starts with `http` goes there without encryption.

These settings can answer before anybody asks. They only count in your own settings.

| Setting | What it does |
| --- | --- |
| `http.proxy` | The address can have a name and a password: `http://name:password@proxy.example.org:8080`. Everybody who can read your settings can read them too |
| `http.proxyAuthorization` | The whole value of the header `Proxy-Authorization` |
| `http.proxyKerberosAllowedProxies` | Proxies that may learn your account, such as `["http://proxy.example.org:8080"]`, with the port |
| `http.proxyKerberosServicePrincipal` | The name of the proxy in the directory of your company. Without it this is `HTTP/` and the host of the proxy |

### Your account

On Windows this is Negotiate, which is Kerberos or NTLM. Extensions can only use Kerberos, as in VS Code. On macOS and Linux it is Kerberos for both, and on Linux it needs the library `libgssapi_krb5.so.2`.

The checks sign in to a proxy on the same computer with a password, and on Windows also with the account. Nobody has tried the proxy of a company, or an account on macOS or Linux yet.

### Extensions on another computer

If a folder is on [another computer](remote.md), its extensions have a question of their own, which names that computer. They never get a password that you typed for this one, and they can't use your account here.

## Check a connection of an extension

Some extensions can find a server for a name, for example a container. In a trusted folder, run **Remote: Check Managed Connection...**, choose the extension and type the name. The extension can start a program for this. Code GPUI looks whether the server answers, and closes the connection. This doesn't sign in or open a folder. To open folders on another computer, see [Folders on other computers](remote.md).
