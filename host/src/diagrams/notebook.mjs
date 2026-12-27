// Draws the diagrams of notebooks, which the window shows as pictures.
import { draw, Mistake } from './index.mjs';

const MOST = 200;

// As in the pages of VS Code: each color of a drawing, and the names of the theme that it can come from.
const COLORS = {
  background: ['editor.background'],
  textColor: ['charts.foreground', 'editor.foreground', 'foreground'],
  lineColor: ['chart.line', 'charts.lines', 'editor.foreground', 'foreground'],
  primaryColor: ['editorWidget.background'],
  primaryTextColor: ['charts.foreground', 'editor.foreground', 'foreground'],
  primaryBorderColor: ['chart.line', 'editorWidget.border', 'focusBorder'],
  mainBkg: ['editorWidget.background'],
  nodeBorder: ['chart.line', 'editorWidget.border', 'focusBorder'],
  secondaryColor: ['input.background', 'editorWidget.background'],
  secondaryTextColor: ['input.foreground', 'foreground'],
  secondaryBorderColor: ['input.border', 'editorWidget.border'],
  tertiaryColor: ['textBlockQuote.background', 'input.background'],
  tertiaryTextColor: ['foreground'],
  tertiaryBorderColor: ['textBlockQuote.border', 'editorWidget.border'],
  clusterBkg: ['editor.background'],
  clusterBorder: ['chart.guide', 'editorWidget.border'],
  noteBkgColor: ['textBlockQuote.background', 'editorWidget.background'],
  noteTextColor: ['foreground'],
  noteBorderColor: ['textBlockQuote.border', 'editorWidget.border'],
  errorBkgColor: ['inputValidation.errorBackground', 'editorError.background'],
  errorTextColor: ['editorError.foreground', 'foreground'],
  titleColor: ['charts.foreground', 'editor.foreground', 'foreground'],
  edgeLabelBackground: ['editor.background'],
};
['blue', 'green', 'orange', 'red', 'purple', 'yellow'].forEach((name, ix) => {
  COLORS[`pie${ix + 1}`] = COLORS[`cScale${ix}`] = ['charts.' + name];
});

const SYSTEM = { win32: 'Segoe UI', darwin: 'Helvetica Neue' }[process.platform] ?? 'Noto Sans';

function variables(colors, dark) {
  const all = Object.entries(COLORS).map(([name, names]) => [name, names.map(name => colors[name]).find(Boolean)]);
  return { darkMode: dark, ...Object.fromEntries(all.filter(([, color]) => color)) };
}

/** A drawing for each text, or why there is none. `look` comes from the window. */
export function drawDiagrams(texts, { colors, dark, size, family, settings }) {
  const theme = settings[`markdown-mermaid.${dark ? 'dark' : 'light'}ModeTheme`] ?? 'vscode', most = settings['markdown-mermaid.maxTextSize'] ?? 50000;
  const own = theme === 'vscode' ? { theme: 'base', themeVariables: variables(colors, dark) } : { theme };
  const font = `${family.startsWith('.') ? SYSTEM : family}, sans-serif`;
  return texts.slice(0, MOST).map(text => {
    if (text.length > most) return { problem: `The diagram is longer than ${most} characters, the limit of the setting "markdown-mermaid.maxTextSize".` };
    try {
      const { svg, name, width, height } = draw(text, { ...own, size: Math.round(size * 0.95), family: font });
      return { svg, name, width, height };
    } catch (error) {
      if (!(error instanceof Mistake)) console.warn(`Could not draw a diagram. ${error.stack}`);
      return { problem: error.message };
    }
  });
}
