// Tooltips that are more than a line of text. The window asks for them when
// somebody stays on an entry, so extensions can look things up only then.
import { hoverPart } from './hovers.mjs';

/** What an entry sends: its text, which can be empty, or that there is more. */
export function plainTip(tooltip, resolves) {
  if (tooltip == null) return resolves ? { asks: true } : {};
  if (typeof tooltip === 'string') return { tooltip };
  return tooltip.value?.trim() ? { asks: true } : { tooltip: '' };
}

const plain = text => ({ value: text.replace(/[\\`*_{}[\]()#+\-!~<>|&]/g, '\\$&').replace(/\r?\n/g, '  \n') });

/** `sources` find the tooltip of what the window asks about. */
export function richTips({ send, sources }) {
  return async ({ request, of, ...at }) => {
    let tooltip;
    try { tooltip = await sources[of]?.(at); }
    catch (error) { console.warn(error); }
    if (typeof tooltip === 'string') tooltip = plain(tooltip);
    send({ type: 'tip', request, text: hoverPart([tooltip])?.contents[0] });
  };
}
