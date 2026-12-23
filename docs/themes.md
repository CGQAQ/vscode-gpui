# Color themes

A color theme sets the colors of the window and of your code. Code GPUI has Dark Modern and Light Modern. Extensions bring more.

## Choose a theme

Press ⌘K ⌘T, or Ctrl+K Ctrl+T on Windows. The list starts at your theme. Move through it with **↑** and **↓**, and the window shows each theme after a moment. **Enter** keeps the theme, and **Escape** goes back to the one that you had. Light, dark and high contrast themes have their own groups.

The choice is saved in `workbench.colorTheme`, in the workspace settings if they already have a theme and in your user settings otherwise.

**Install Additional Color Themes...** at the end of the list searches Open VSX for themes with what you typed. **Preferences: Browse Color Themes in Marketplace** opens the same search without a word.

## Change between light and dark

**Preferences: Toggle between Light/Dark Themes** changes from a light theme to a dark one and back. To let the system decide, set `window.autoDetectColorScheme` to `true`. The window then follows the light or dark mode of the system. The toggle command only offers to open the setting then, because the system would decide again.

Both use the themes in these settings:

| Setting | Default |
| --- | --- |
| `workbench.preferredDarkColorTheme` | `Default Dark Modern` |
| `workbench.preferredLightColorTheme` | `Default Light Modern` |
| `workbench.preferredHighContrastColorTheme` | `Default High Contrast` |
| `workbench.preferredHighContrastLightColorTheme` | `Default High Contrast Light` |

While the system decides, ⌘K ⌘T changes the theme for the current mode. In **Settings**, click **Edit** beside one of the four to choose from the list.

The two for high contrast are only for the toggle command: a dark theme with high contrast changes to the light one. Code GPUI has no such themes of its own, so install an extension and set its themes first.

## Make a theme

**Developer: Generate Color Theme From Current Settings** opens a new file with all colors that you see now, including your changes in `workbench.colorCustomizations`. Colors with their default value are comments. Remove the `//` to change one.

**Developer: Preview Color Theme File** shows the colors of the theme file in the active editor. You don't have to save or install it. The command is in the Command Palette while a JSON file with a theme is active: its name ends with `-color-theme.json`, or it contains `tokenColors` or the theme schema. Run the command again after a change. To end the preview, open the list of themes and press **Escape**.

To use the theme every day, put the file in an extension like the [Paper theme](../examples/paper-theme).

Both commands need a running extension host.

## Limits

- The windows of one app share their colors.
- `window.autoDetectHighContrast` has no effect. The system can choose between light and dark only.
- An extension can preview a theme that is installed with `workbench.action.previewColorTheme`. Themes from the catalog have to be installed first.
