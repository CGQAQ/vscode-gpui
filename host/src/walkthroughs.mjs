import { realpathSync } from 'node:fs';
import { join, relative, sep } from 'node:path';
import { CancellationToken } from 'vs/base/common/cancellation.js';
import { marked } from './text-marks.mjs';
import { statusParts } from './item-icons.mjs';
import { welcomeLines } from './views-welcome.mjs';

const many = value => Array.isArray(value) ? value : [];

/** Code texts keep their characters, all others can have icons. */
const nodes = text => marked(text).map(({ text, look }) => ({ parts: look === 'code' ? [{ text }] : statusParts(text), look }));

/** One entry per line, and a button for a line that is nothing but a link. */
export function descriptionLines(text) {
  return welcomeLines(typeof text === 'string' ? text : '', nodes);
}

/** A file of the extension, or nothing if it lies elsewhere. */
function fileOf(root, path) {
  if (typeof path !== 'string' || !path || /^[a-z]+:/i.test(path)) return;
  try {
    const file = realpathSync(join(root, path));
    const below = relative(realpathSync(root), file);
    return below && below !== '..' && !below.startsWith('..' + sep) ? file : undefined;
  } catch { /* The step shows its other text. */ }
}

/** One picture, or one for each kind of theme. */
function pictures(root, value) {
  if (typeof value === 'string') value = { dark: value, light: value, hc: value, hcLight: value };
  const of = name => fileOf(root, value?.[name]);
  const set = { dark: of('dark'), light: of('light'), hc: of('hc'), hcLight: of('hcLight') ?? of('light') };
  return Object.values(set).some(Boolean) ? set : undefined;
}

function mediaOf(root, media = {}, label) {
  const alt = label(media.altText);
  if (media.image) return { type: 'image', files: pictures(root, media.image), alt };
  if (media.markdown) return { type: 'markdown', files: pictures(root, media.markdown), root };
  if (media.svg) return { type: 'svg', files: pictures(root, media.svg), alt };
  if (media.video) return { type: 'video', files: pictures(root, media.video), poster: pictures(root, media.poster), alt };
}

/** What completes a step. Without events of its own, its buttons and links do. */
function completion(step, id, lines) {
  let events = many(step.completionEvents).filter(event => typeof event === 'string');
  if (!events.length) {
    events = lines.filter(({ nodes }) => nodes.length === 1).flatMap(({ nodes: [{ href = '' }] }) =>
      href.startsWith('command:') ? ['onCommand:' + href.slice(8).split('?')[0]] : /^https?:/.test(href) ? ['onLink:' + href] : []);
  }
  if (!events.length) events = ['stepSelected'];
  const found = { events: [], contexts: [] };
  for (const event of events) {
    const [, type, argument] = /^([^:]*):?(.*)$/s.exec(event);
    if (['onLink', 'onView', 'onSettingChanged'].includes(type)) found.events.push(event);
    else if (type === 'onContext') argument && found.contexts.push(argument);
    else if (['onStepSelected', 'stepSelected'].includes(type)) found.events.push('stepSelected:' + id);
    else if (type === 'onCommand') found.events.push('onCommand:' + argument.replace(/^toSide:/, ''));
    else if (['onExtensionInstalled', 'extensionInstalled'].includes(type)) found.events.push('extensionInstalled:' + argument.toLowerCase());
  }
  return found;
}

/** The walkthroughs in the manifest of an extension. */
export function walkthroughs(entries, { id: owner, root, icon, source, label }) {
  return many(entries).flatMap(entry => {
    if (typeof entry?.id !== 'string' || !Array.isArray(entry.steps)) return [];
    const id = owner + '#' + entry.id;
    return [{
      id, title: label(entry.title) ?? '', description: descriptionLines(label(entry.description)), source,
      icon: fileOf(root, entry.icon ?? icon), when: entry.when, featuredFor: many(entry.featuredFor),
      steps: entry.steps.filter(step => typeof step?.id === 'string').map(step => {
        const lines = descriptionLines(label(step.description));
        return { id: id + '#' + step.id, title: label(step.title) ?? '', lines, when: step.when,
          media: mediaOf(root, step.media, label), ...completion(step, id + '#' + step.id, lines) };
      }),
    }];
  });
}

/** The walkthroughs that fit the workspace, and which of their conditions are met. */
export function createWalkthroughs({ entries, enabled, exists, folders, send, activate }) {
  const watched = new Set();
  const happened = event => { if (watched.has(event)) send({ type: 'walkthroughProgress', event }); };
  let views = new Set();
  const featured = new Set();
  let published;
  function refresh() {
    for (const { steps } of entries) for (const { events } of steps) for (const event of events) watched.add(event);
    const items = entries.filter(({ when }) => enabled(when)).map(({ when: _, featuredFor, steps, ...entry }) => ({
      ...entry, featured: featured.has(entry.id),
      steps: steps.filter(({ when }) => enabled(when))
        .map(({ when: _, contexts, ...step }) => ({ ...step, met: contexts.some(context => enabled(context)) })),
    })).filter(({ steps }) => steps.length);
    const next = JSON.stringify(items);
    if (published === next) return;
    published = next;
    send({ type: 'walkthroughs', items });
  }
  return {
    refresh,
    async start() {
      refresh();
      for (const { id, featuredFor } of entries) {
        if (featuredFor.length && folders.length && await exists(folders.map(folder => folder.uri), featuredFor, CancellationToken.None)) {
          featured.add(id);
        }
      }
      if (featured.size) refresh();
    },
    ran: id => happened('onCommand:' + id),
    /** The views of extensions that are on the screen. */
    seen(ids) {
      const old = views;
      views = new Set(ids);
      for (const id of views) if (!old.has(id)) happened('onView:' + id);
    },
    opened: ({ id }) => activate('onWalkthrough:' + id.replace(/^[^#]+#/, '')),
  };
}
