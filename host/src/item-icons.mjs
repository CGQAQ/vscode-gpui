// What extensions put in front of their rows and buttons: an icon with a
// name, that of a file in the icon theme, or a picture of their own. Texts can
// have icons with a name as well, written as `$(name)`.
import { codicon } from './extensions.mjs';
import { extUri } from 'vs/base/common/resources.js';
import { stripIcons } from 'vs/base/common/iconLabels.js';
import { ThemeIcon } from 'vs/base/common/themables.js';
import { URI } from 'vs/base/common/uri.js';
import { sep } from 'node:path';

/** The path below a folder of the workspace, as in the labels of VS Code. */
export function shortName(uri, folders = []) {
  for (const { uri: root, name } of folders) {
    const path = extUri.relativePath(URI.revive(root), uri);
    if (path === undefined || path.startsWith('..')) continue;
    const below = path.replaceAll('/', sep);
    return folders.length > 1 ? [name, below].filter(Boolean).join(' • ') : below;
  }
  return uri.scheme === 'file' ? uri.fsPath : uri.toString(true);
}

const place = value => {
  const uri = URI.revive(value);
  return uri.scheme === 'file' ? uri.fsPath : uri.path;
};

/**
 * `theme` is an icon with a name, `images` are the pictures for light and dark
 * themes. For the icons `file` and `folder`, and without any, the icon theme
 * knows how `resource` looks.
 */
export function picture({ theme, images, resource, folder }) {
  if (images) {
    const uris = images.map(value => URI.revive(value));
    return uris.every(uri => uri.scheme === 'file') ? { picture: uris.map(uri => uri.fsPath) } : undefined;
  }
  const kind = theme?.id;
  if (resource && (!kind || kind === 'file' || kind === 'folder')) {
    return { [(kind ? kind === 'folder' : folder) ? 'folder' : 'file']: place(resource) };
  }
  const glyph = kind && codicon('$(' + kind + ')');
  return glyph ? { glyph: { id: glyph.iconId, icon: glyph.icon, color: theme.color?.id, spin: glyph.spin } } : undefined;
}

/** The same for an `iconPath` as it leaves an extension. */
export function iconPicture(icon, resource, folder) {
  if (!icon) return;
  if (ThemeIcon.isThemeIcon(icon)) return picture({ theme: icon, resource, folder });
  return picture({ images: icon.dark ? [icon.light ?? icon.dark, icon.dark] : [icon, icon] });
}

export function statusLabel(text, name) {
  const plain = stripIcons(text);
  if (plain === text) return { text };
  // Keep the single leading glyph for SCM commands and plain-label consumers.
  const leading = /^\s*\$\(([A-Za-z0-9-]+)(?:~[A-Za-z]+)?\)/.exec(text);
  const icon = leading ? codicon('$(' + leading[1] + ')') : undefined;
  return { ...icon, text: plain.trim() || (icon ? '' : name) };
}

// Mirror renderLabelWithIcons without importing the browser DOM renderer.
const iconPattern = new RegExp('(\\\\)?\\$\\(' + ThemeIcon.iconNameExpression +
  '(?:' + ThemeIcon.iconModifierExpression + ')?\\)', 'g');
export function statusParts(text, fallback) {
  const parts = [];
  let start = 0;
  let literal = '';
  for (const match of text.matchAll(iconPattern)) {
    literal += text.slice(start, match.index);
    start = match.index + match[0].length;
    if (match[1]) {
      literal += match[0].slice(1);
      continue;
    }
    const icon = codicon(match[0]);
    if (icon) {
      if (literal) parts.push({ text: literal });
      parts.push(icon);
      literal = '';
    }
  }
  literal += text.slice(start);
  if (!parts.length && !literal.trim() && fallback) literal = fallback;
  if (literal) parts.push({ text: literal });
  return parts;
}

/**
 * A text for a row without its icons, and where they belong in it. The space
 * behind an icon is left out, so that it can be drawn.
 */
export function iconText(text) {
  if (typeof text !== 'string' || !text.includes('$(')) return { text };
  const icons = [];
  let plain = '';
  for (const { text: part, icon, iconId, spin } of statusParts(text)) {
    if (icon) {
      icons.push({ at: Buffer.byteLength(plain), icon, iconId, spin });
      continue;
    }
    const last = icons.at(-1);
    const follows = last?.at === Buffer.byteLength(plain) && /^\s/.test(part);
    if (follows) last.gap = true;
    plain += follows ? part.trimStart() : part;
  }
  return icons.length ? { text: plain, icons } : { text: plain };
}
