# JSON and its schemas

A schema says what can be in a JSON file. With one you get names, values and descriptions while you write, and problems for what doesn't fit. This works in trusted folders, in JSON files and in JSON with comments.

Many files have a schema without any work of yours: `package.json`, `tsconfig.json`, the [files of the editor](built-in-extensions.md#settings-and-other-configuration-files), and those that your extensions know. Some of these schemas come from the web, mostly from `schemastore.org`.

## Give a file a schema

Write the place of the schema into the file:

```json
{ "$schema": "./my.schema.json" }
```

Or name files in your settings, which leaves the files as they are:

```json
"json.schemas": [
  { "fileMatch": ["recipes/*.json", "!recipes/old.json"], "url": "./recipe.schema.json" },
  { "fileMatch": ["${workspaceFolder}/menu.json"], "url": "https://example.com/menu.schema.json" }
]
```

- `url` is an address, a file, or a path that starts with `./`. Such a path belongs to the folder of the settings, so use it in workspace and folder settings only.
- `schema` in place of `url` has the schema itself.
- `fileMatch` has patterns. The last one that fits decides, and `!` takes files out. `${workspaceFolder}` stands for the folder.

The `{}` in the status bar tells whether a schema is in use. Click it and choose **Show Schemas** to see which ones, and to open one.

## Schemas from the web

The editor asks a server for a schema when you open a file that needs it. It only does this in a trusted folder, and only at places that you trust. An address in `json.schemas` counts as trusted, and so does one that an extension names. For all others there is a list.

If the place isn't trusted, the file gets a problem. Choose **Configure Trusted Domains...** in its quick fixes to trust the whole site or only this address.

| Setting | What it does |
| --- | --- |
| `json.schemaDownload.enable` | Turn off to never ask a server. Files then have no help from these schemas, and the status bar says so |
| `json.schemaDownload.trustedDomains` | The places that you trust. `https://*.example.com` stands for all its subdomains, and `*` for the whole web |

Schemas stay on your computer, and the editor only asks if there is a new version. If one can't be loaded, choose **Retry** in the `{}` of the status bar. **JSON: Clear Schema Cache** forgets them all.

## Sort and format

**JSON: Sort Document** sorts the names in all objects of a file.

| Setting | What it does |
| --- | --- |
| `json.format.enable` | Turn off to have no formatter |
| `json.format.keepLines` | Keep the lines as they are when you format |
| `json.validate.enable` | Turn off to have no problems |
| `json.maxItemsComputed` | How many entries the outline can have, `5000` at first. The status bar says when a file has more |

In a `.jsonc` file, a comma after the last entry is a warning. A schema can allow it.
