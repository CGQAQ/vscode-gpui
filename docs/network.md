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
| macOS | A proxy with an address, but no script |
| Linux with GNOME | A proxy with an address, but no script |

Environment variables such as `HTTPS_PROXY` come before the system, and `http.proxy` comes before both. Search the settings for `@id:http.*` to change this.

| Setting | What it does |
| --- | --- |
| `http.proxy` | The address of the proxy |
| `http.noProxy` | A list of hosts that need no proxy. `*` stands for all of them |
| `http.proxySupport` | `off` uses no proxy for extensions |
| `http.systemCertificates` | `false` leaves out the certificates of the system |

These settings only count in your own settings. A folder can't send the traffic somewhere else.

Some proxies look into encrypted connections and sign them with a certificate of their own. If your system trusts that certificate, Code GPUI does too.

A script only learns the place, such as `https://open-vsx.org`, and its answer counts for five minutes. If a proxy doesn't answer, Code GPUI tries the next one of the script. If a search for extensions fails, the Extensions view says what the proxy answered.

## Sign in to a proxy

Some proxies ask for a name and a password. A question then shows the proxy and the place that the extension wants to reach. Choose **Enter Credentials** only if you know both and trust the extensions of this window. Type them and choose **Send Once**. They are not kept, so the next connection can ask again.

This works with an `https` proxy, and with an `http` proxy on this computer. An `http` proxy gets the password without encryption.

## Kerberos on macOS

On macOS, extensions can go through an `https` proxy with your system account. Write the proxy into **User Settings (JSON)** twice, with the same text:

```json
{
  "http.proxy": "https://proxy.example.org:8443",
  "http.proxyKerberosAllowedProxies": ["https://proxy.example.org:8443"]
}
```

Use the whole name in small letters, with the port and without a slash at the end. A question shows the proxy and the place. **Use Once** tells the proxy who you are, for this connection only.

It works for GET and HEAD requests with the global `fetch` of Node.js, without redirects. The proxy needs a certificate that everybody trusts, and must be done after one exchange. NTLM doesn't work. A proxy in this list can't also ask for a password. Nobody has tried this with a real account yet.

## Check a connection of an extension

Some extensions can find a server for a name, for example a container. In a trusted folder, run **Remote: Check Managed Connection...**, choose the extension and type the name. The extension can start a program for this. Code GPUI looks whether the server answers, and closes the connection. This doesn't sign in or open a folder. To open folders on another computer, see [Folders on other computers](remote.md).
