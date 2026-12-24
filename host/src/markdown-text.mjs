import { URI } from 'vs/base/common/uri.js';
import { codicon } from './extensions.mjs';

// Links that start commands work only in text that its extension trusts.
function trusted(value) {
  if (typeof value === 'boolean') return value;
  const ids = value?.enabledCommands;
  return Array.isArray(ids) ? ids.filter(id => typeof id === 'string') : false;
}

// Code stays as it is. The letters can be escaped for Markdown.
const ICON = /(`+)[^`][\s\S]*?\1|(\\*)\$\\?\(([a-z0-9](?:\w|\\?[-_])*(?:\\?~[a-z]+)?)\\?\)/gi;
/** Whether a place is inside of the text of a link. */
const isLinked = (text, start, end) => /\[[^\]\n]*$/.test(text.slice(Math.max(0, start - 400), start))
  && /^[^[\]\n]{0,400}\]\(/.test(text.slice(end, end + 402));

/** Icons become pictures that the renderer draws in the color of the text. */
export function withIcons(text) {
  return text.replace(ICON, (all, ticks, slashes, name, at) => {
    if (ticks) return all;
    // Markdown leaves one of two backslashes, and that one keeps the letters.
    if (slashes.length > 1) return all.slice(2);
    const icon = codicon(`$(${name.replaceAll('\\', '')})`);
    if (!icon) return '';
    const color = isLinked(text, at, at + all.length) ? '/link' : '';
    return `![](icon:${icon.iconId}/${icon.icon.codePointAt(0).toString(16)}${color})`;
  });
}

const quoted = text => text.replace(/&/g, '&amp;').replace(/"/g, '&quot;').replace(/</g, '&lt;');
// The size of a picture stands behind its address in VS Code.
const SIZED = /(`+)[^`][\s\S]*?\1|!\[([^\]\n]*)\]\(<?([^\s|>()]+)\|([^\s>()"]*)>?(?:\s+"([^"\n]*)")?\)/g;

export function withSizes(text) {
  return text.replace(SIZED, (all, ticks, alt, address, sizes, title) => {
    if (ticks) return all;
    const size = ['width', 'height'].map(side => {
      const value = new RegExp(`${side}=(\\d{1,4}(?:px)?)(?:,|$)`).exec(sizes)?.[1];
      return value ? ` ${side}="${parseInt(value)}"` : '';
    });
    return `<img src="${quoted(address)}" alt="${quoted(alt || title || '')}"${size.join('')}>`;
  });
}

/** A Markdown text of an extension, as the renderer takes it. */
export function markdownText({ value, isTrusted, supportThemeIcons, baseUri }) {
  const base = baseUri && URI.revive(baseUri);
  const text = withSizes(value);
  return {
    value: supportThemeIcons ? withIcons(text) : text,
    commands: trusted(isTrusted),
    ...base?.scheme === 'file' && { base: base.toString() },
  };
}
