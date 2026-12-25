# Settings for a whole organization

An administrator can fix some settings for everybody who uses a computer. Such a policy wins over the settings of the user, of a profile and of a folder, also in Restricted Mode and with another data folder. The names and values of the policies are the same as in VS Code.

| Policy | Setting | Value |
| --- | --- | --- |
| `AllowedExtensions` | [`extensions.allowed`](extensions.md#allow-only-some-extensions) | JSON, such as `{"rust-lang": true, "ms-python.python": "stable"}` |
| `ExtensionsAutoUpdate` | [`extensions.autoUpdate`](extensions.md) | `on` or `off` |
| `ExtensionsAutoUpdateDelay` | `extensions.autoUpdateDelay` | A number of hours from 0 |
| `UpdateMode` | [`update.mode`](updates.md) | `none`, `manual`, `start` or `default` |

`UpdateMode` with `none` turns updates of Code GPUI off. The card about updates then says that your organization did this.

With `ExtensionsAutoUpdate` you decide about all extensions at once. People can still choose for a single extension in its menu, as in VS Code.

## Windows

Code GPUI reads its policies from the registry, from `Software\Policies\CodeGPUI`. Values for the computer (`HKEY_LOCAL_MACHINE`) come before values for the user (`HKEY_CURRENT_USER`).

To set them with group policies, copy these templates to your policy definitions, such as `C:\Windows\PolicyDefinitions`:

- [CodeGPUI.admx](policies/CodeGPUI.admx)
- [en-US/CodeGPUI.adml](policies/en-US/CodeGPUI.adml)

The policies are then under **Administrative Templates > Code GPUI**.

A script or another tool can also write the values. Text is `REG_SZ`, or `REG_MULTI_SZ` for JSON with several lines. A number is `REG_DWORD` or text.

Code GPUI reads the values when it starts, and again when Windows applies group policies. After a change by a script, run `gpupdate` or start Code GPUI again.

## macOS

Code GPUI uses the values that a configuration profile forces for `local.code-gpui.editor`. [code-gpui.mobileconfig](policies/code-gpui.mobileconfig) is a sample with all policies. Remove those that you don't want to fix, change the values, and give the file to the tool that manages your computers. Values that a user sets with `defaults write` don't count.

## Linux

Code GPUI reads `/etc/code-gpui/policy.json`, an object with the policies. [policy.json](policies/policy.json) is a sample with all of them:

```json
{
  "AllowedExtensions": { "rust-lang": true },
  "UpdateMode": "none"
}
```

The file can't have comments. Everybody has to be able to read it. Only let administrators change it and its folder, because Code GPUI doesn't check who wrote it.

## See what is fixed

- In [Settings](settings.md), such a setting says **Managed by your organization** and can't be changed. Click **View policy settings** or search for `@hasPolicy` to see all of them.
- In a `settings.json`, a setting that a policy overrides is gray. Rest the mouse on it to read why.
- **Developer: Policy Diagnostics** opens a page that lists each policy, its value and where it comes from.
- An extension that tries to change such a setting gets an error.

A change arrives while Code GPUI runs. A new list of allowed extensions restarts the extensions.

A value that a policy can't have, such as `never` for `UpdateMode`, is ignored. The diagnostics and the log of the window in [Output](output.md) say so. If there is a value for the computer and one for the user, the other one then counts.

People with administrator rights on their computer can change policies. They are not a protection against them.

## What nobody has tried yet

The checks of the project use a file with policies, and read other values from the registry of Windows. The templates in the editor for group policies, the signal after `gpupdate`, and policies on a real Mac or Linux computer still need somebody who tries them.

## Change the templates

The list of policies is `host/src/policies.json`. The app reads it, and `node scripts/policy-templates.mjs` writes the templates and samples from it.
