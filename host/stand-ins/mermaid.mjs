// Takes the place of the library `mermaid` in the pages of its extension.
import { draw } from '../src/diagrams/index.mjs';

let config = {};
const pen = document.createElement('canvas').getContext('2d');
const usual = () => getComputedStyle(document.body).fontFamily || 'sans-serif';
const nothing = () => {};

function measure(text, { size, bold, italic }) {
  pen.font = `${italic ? 'italic ' : ''}${bold ? '600 ' : ''}${size}px ${config.themeVariables?.fontFamily || usual()}`;
  return pen.measureText(text).width;
}

async function render(id, text) {
  const { theme, themeVariables = {}, maxTextSize = 50000, look, startOnLoad, ...settings } = config;
  if (text.length > maxTextSize) throw new Error(`The diagram is longer than ${maxTextSize} characters, the limit of the setting "markdown-mermaid.maxTextSize".`);
  const size = parseFloat(themeVariables.fontSize) || parseFloat(getComputedStyle(document.body).fontSize) || 14;
  return draw(text, { id, theme, themeVariables, settings, size, measure, family: themeVariables.fontFamily || usual(), fits: true });
}

let count = 0;

export default {
  initialize(next) { config = next; },
  // Whatever is wrong shows when it is drawn.
  parse: async () => true,
  render,
  /** Every element gets the drawing of its text. */
  async run({ nodes }) {
    for (const node of nodes) {
      node.innerHTML = (await render(`mermaid-${++count}`, node.textContent)).svg;
      node.dataset.processed = 'true';
    }
  },
  registerIconPacks: nothing,
  registerLayoutLoaders: nothing,
  registerExternalDiagrams: async () => {},
};
