// The colors of the active theme as a theme file, in the form that VS Code
// gives it. What the theme leaves to the defaults is commented out.
import { Color } from 'vs/base/common/color.js';
import { Registry } from 'vs/platform/registry/common/platform.js';
import { Extensions } from 'vs/platform/theme/common/colorUtils.js';
import 'vs/platform/theme/common/colorRegistry.js';
import 'vs/editor/common/core/editorColorRegistry.js';
import 'vs/workbench/common/theme.js';
import 'vs/workbench/contrib/debug/browser/debugColors.js';
import 'vs/workbench/contrib/mergeEditor/browser/view/colors.js';
import 'vs/workbench/contrib/preferences/common/settingsEditorColorRegistry.js';
import 'vs/workbench/contrib/scm/common/quickDiff.js';
import 'vs/workbench/contrib/terminal/common/terminalColorRegistry.js';
import 'vs/workbench/contrib/testing/browser/theme.js';

export const themeSchema = 'vscode://schemas/color-theme';
const registry = Registry.as(Extensions.ColorContribution);
const hex = color => Color.Format.CSS.formatHexA(color, true);

export function resolveColors(kind, colors) {
  const theme = {
    type: kind,
    defines: id => Object.hasOwn(colors, id),
    getColor(id, useDefault) {
      if (theme.defines(id)) return Color.Format.CSS.parseHex(colors[id]) ?? undefined;
      return useDefault === false ? undefined : registry.resolveDefaultColor(id, theme);
    },
  };
  const known = registry.getColors().filter(color => !color.deprecationMessage).map(color => color.id);
  const explicit = {}, inherited = {}, empty = {};
  for (const id of [...new Set([...known, ...Object.keys(colors)])].sort()) {
    const own = theme.getColor(id, false), color = own ?? theme.getColor(id);
    if (own) explicit[id] = hex(own);
    else if (color) inherited[id] = hex(color);
    else empty[id] = null;
  }
  return { explicit, defaults: { ...inherited, ...empty } };
}

// Rules next to each other often share their style.
function grouped(rules) {
  const result = [];
  for (const { scope, settings } of rules) {
    const last = result.at(-1);
    if (last && last.settings.foreground === settings.foreground && last.settings.fontStyle === settings.fontStyle) {
      last.scope.push(scope);
    } else result.push({ scope: [scope], settings });
  }
  return result.map(({ scope, settings }) => ({ scope: scope.length === 1 ? scope[0] : scope, settings }));
}

export function themeDocument(kind, colors, rules) {
  const { explicit, defaults } = resolveColors(kind, colors);
  const marked = Object.fromEntries(Object.entries(defaults).map(([id, value]) => ['__' + id, value]));
  return JSON.stringify({
    $schema: themeSchema, type: kind, colors: { ...explicit, ...marked }, tokenColors: grouped(rules),
  }, null, '\t').replace(/"__/g, '//"');
}
