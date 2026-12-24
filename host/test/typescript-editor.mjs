import { existsSync, mkdirSync, writeFileSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import { launch, project, suggestions } from './helpers.mjs';

const builtin = resolve('dist/typescript');
export const pos = (line, character) => ({ line, character });

// One server for everything answers in order. The usual second one would
// answer from the syntax alone while a project loads.
const single = { 'js/ts.tsserver.useSyntaxServer': 'never' };

export async function editor(t, setup = () => {}, settings = {}, ...extensions) {
  const p = project(t);
  mkdirSync(join(p.dir, 'state'));
  writeFileSync(join(p.dir, 'state/settings.json'), JSON.stringify({ ...single, ...settings }));
  const write = (name, text) => {
    mkdirSync(dirname(join(p.root, name)), { recursive: true });
    writeFileSync(join(p.root, name), text);
  };
  setup(write, p.root, p);
  const h = await launch(t, p, builtin, ...extensions);
  let active, version = 0, session = 0, issues = [];
  const tabs = [];
  // A saved file is open. Its text can differ from the one on the disk.
  function edit(name, text, caret = pos(0, 0), focus = true, anchor = caret) {
    const path = join(p.root, name);
    if (!existsSync(path)) write(name, '');
    const doc = {
      type: 'document', path, text, version: ++version,
      languageId: 'plaintext', active: focus, dirty: true, activePosition: caret, anchor,
    };
    if (focus) active = doc;
    h.send(doc);
    // Only files with a tab are checked for problems.
    if (!tabs.some(tab => tab.path === path)) tabs.push({ id: name, kind: 'text', path, title: name });
    h.send({ type: 'tabs', tabs, active: tabs.findIndex(tab => tab.path === active?.path) });
    return doc;
  }
  function close(doc) {
    tabs.splice(tabs.findIndex(tab => tab.path === doc.path), 1);
    h.send({ type: 'close', path: doc.path });
    h.send({ type: 'tabs', tabs, active: tabs.length - 1 });
  }
  async function ask(feature, position) {
    h.send({ type: 'language', feature, path: active.path, version: active.version, position });
    return h.next('lookup');
  }
  const { suggest, accept } = suggestions(h);
  async function signature() {
    h.send({
      type: 'signature', session: ++session, path: active.path, version: active.version,
      position: active.activePosition,
    });
    return h.next('signatures');
  }
  // Every kind of problem of a file arrives by itself.
  async function problems(matches) {
    while (!matches(issues)) issues = (await h.next('diagnostics')).items;
    return issues;
  }
  async function features(type, end = pos(1000, 0)) {
    h.send({ type, session: ++session, path: active.path, version: active.version, position: active.activePosition, start: pos(0, 0), end });
    return h.next(type);
  }
  return { ...p, h, edit, close, ask, suggest, accept, signature, write, problems, features };
}
