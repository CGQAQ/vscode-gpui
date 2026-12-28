# Themes and icons

The color themes and file icons of VS Code are part of the editor. You can use them without an extension, find more online and make your own.

## Choose a color theme

Press **⌘K** then **⌘T** on macOS, or **Ctrl+K** then **Ctrl+T**, to open the list. The window shows each theme while you move through the list. Press **Enter** to keep one or **Escape** to go back.

| Light | Dark | High contrast |
| --- | --- | --- |
| Light 2026 | Dark 2026 | Dark High Contrast |
| Light Modern | Dark Modern | Light High Contrast |
| Light+ | Dark+ | |
| Light (Visual Studio) | Dark (Visual Studio) | |
| Quiet Light | Abyss | |
| Solarized Light | Kimbie Dark | |
| | Monokai, Monokai Dimmed | |
| | Red | |
| | Solarized Dark | |
| | Tomorrow Night Blue | |

Dark 2026 is the usual theme. Themes of extensions are in the same list. **Install Additional Color Themes...** at its end searches Open VSX for themes with what you typed. **Preferences: Browse Color Themes in Marketplace** opens the same search without a word.

Your choice is saved in `workbench.colorTheme` in your user settings, or in the workspace if it has the setting already. Names that VS Code used earlier, such as `Default Dark Modern`, still work.

## Change between light and dark

**Preferences: Try New Default Themes** lists only Light 2026 and Dark 2026. The one you choose becomes your theme, and the two become your preferred light and dark themes again.

**Preferences: Toggle between Light/Dark Themes** changes from a light theme to a dark one and back. A theme with high contrast changes to the other one with high contrast. The command uses the themes of the four settings below.

## Follow the system

Your system can decide instead. The button beside the search field of the list opens the setting for it.

| Setting | Default | What it does |
| --- | --- | --- |
| `window.autoDetectColorScheme` | `false` | Uses one theme while the system is dark, and another while it is light |
| `window.autoDetectHighContrast` | `true` | Uses a high contrast theme while the system uses high contrast |
| `window.systemColorTheme` | `default` | Menus that the system draws, such as the one of the title bar, are `light` or `dark`, or follow the color theme with `auto`. Not on Linux, and not while `window.autoDetectColorScheme` is on |
| `workbench.preferredDarkColorTheme` | `Dark 2026` | The theme for a dark system |
| `workbench.preferredLightColorTheme` | `Light 2026` | The theme for a light system |
| `workbench.preferredHighContrastColorTheme` | `Default High Contrast` | The theme for a dark system with high contrast |
| `workbench.preferredHighContrastLightColorTheme` | `Default High Contrast Light` | The theme for a light system with high contrast |

While the system decides, the list of themes changes the setting for the mode of now, and the command to toggle only offers to open the setting. In **Settings**, click **Edit** beside one of the four themes to choose it from the list. On Linux, high contrast is known if the desktop tells it to apps, as GNOME does. Otherwise choose a high contrast theme yourself.

## High contrast

High contrast themes draw lines around the parts of the window. A line marks the selected row of a list, and a dashed line the row under the pointer.

## Change colors

`workbench.colorCustomizations` changes colors of the window, and `editor.tokenColorCustomizations` those of code. Write the name of a theme in brackets to change only that theme. A `*` stands for any text.

```json
{
  "workbench.colorCustomizations": {
    "[Dark 2026]": { "editor.background": "#161a20" }
  },
  "editor.tokenColorCustomizations": {
    "[*Dark*]": { "comments": { "foreground": "#92ac92", "fontStyle": "italic" } }
  }
}
```

Set a color of the window to `"default"` to use its usual value instead of the one of the theme.

The names of colors are those of VS Code. The first part of a name says where the color belongs:

| Part of the window | Names |
| --- | --- |
| Title bar and menus | `titleBar`, `commandCenter`, `menubar`, `menu` |
| Icons and views at the sides | `activityBar`, `activityBarTop`, `activityBarBadge`, `sideBar`, `sideBarTitle`, `sideBarSectionHeader` |
| Panel | `panel`, `panelTitle`, `panelTitleBadge`, `panelSection`, `panelSectionHeader` |
| Editor groups and tabs | `editorGroup`, `editorGroupHeader`, `tab`, `breadcrumb` |
| Lines that stay on top of the editor | `editorStickyScroll`, `editorStickyScrollGutter`, `editorStickyScrollHover` |
| Status bar | `statusBar`, `statusBarItem` |
| Lists and the Command Palette | `list`, `quickInput`, `quickInputList`, `pickerGroup` |
| Fields, options and buttons | `input`, `inputOption`, `inputValidation`, `dropdown`, `checkbox`, `button`, `toolbar` |
| Messages | `notifications`, `notificationToast`, `notificationCenter`, `notificationCenterHeader`, `notificationLink`, `notificationsErrorIcon` |
| Settings and Keyboard Shortcuts | `settings`, `keybindingTable`, `keybindingLabel` |
| Comparisons | `diffEditor`, `diffEditorGutter`, `multiDiffEditor.background` |
| Problems in the text | `editorError.foreground`, `editorWarning.foreground`, `editorInfo.foreground` |
| Breakpoints and the debug toolbar | `debugIcon`, `editor.stackFrameHighlightBackground` |
| Files with changes | `gitDecoration` |

Tabs have more names for groups without the keyboard, such as `tab.unfocusedActiveBackground`, and for [several chosen ones](tabs.md#choose-several-tabs), such as `tab.selectedBackground`. The active tab has a line at the top in `tab.selectedBorderTop` if the theme has no `tab.activeBorderTop`. The title bar and the status bar have some for a window in the background: `titleBar.inactiveBackground` and `statusBar.inactiveBackground`. Lists use `list.inactiveSelectionBackground` while the keyboard is somewhere else.

Some themes leave the more precise colors of language extensions out. Set `editor.semanticHighlighting.enabled` to `true` or `false` to decide this yourself.

## Make a theme

**Developer: Generate Color Theme From Current Settings** opens a new file with all colors that you see now, including your own changes. Colors with their usual value are comments. Remove the `//` to change one.

**Developer: Preview Color Theme File** shows the colors of the theme file in the active editor. You don't have to save or install it. The Command Palette has the command while a JSON file with a theme is active: its name ends with `-color-theme.json`, or it contains `tokenColors` or the theme schema. Run the command again after a change. To end the preview, open the list of themes and press **Escape**.

Both need a running extension host. To use the theme every day, put the file in an extension like the [Paper theme](../examples/paper-theme).

## File icons

Run **Preferences: File Icon Theme** to choose the icons of files and folders. The list shows them as you move through it.

| Name | Value of `workbench.iconTheme` |
| --- | --- |
| Seti (Visual Studio Code), the usual one | `"vs-seti"` |
| Minimal (Visual Studio Code) | `"vs-minimal"` |
| VS Code Modern Icons | `"vscode-modern-icons"` |
| VS Code Modern Color Icons | `"vscode-modern-color-icons"` |
| Simple (Code GPUI) | `""` |
| None | `null` |

Extensions can add more. If the extension with your icons is gone, the usual icons are shown.

Icons can be PNG files, simple SVG files, or letters of a font in the formats TrueType, OpenType and WOFF. WOFF 2 fonts and SVG files with many parts are left out.

## Icons of the window

**Preferences: Product Icon Theme** changes the icons of buttons and views in the same way. The editor brings only the usual ones, and extensions add others. What a theme doesn't have keeps its usual icon. The setting is `workbench.productIconTheme`.

## Limits

- Some colors of VS Code have no effect because the window has no such part: `modern...` and `surface...` of its new layout. Pages of extensions still get them.
- The windows of one app share their colors.
- An extension can preview a theme that is installed with `workbench.action.previewColorTheme`. Themes from the catalog have to be installed first.
