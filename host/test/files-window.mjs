import assert from 'node:assert/strict';
import { renameSync, rmSync } from 'node:fs';
import { resolve } from 'node:path';
import { launch, project } from './helpers.mjs';

// What the window does with files and tabs. `asked` has its questions.
export async function fixture(t) {
  const p = project(t), asked = [], saved = [], tabs = new Map(), steps = [];
  let h, saving;
  const answers = { confirm: 1, review: 1 };
  const show = () => h.send({ type: 'tabs', active: tabs.size ? 0 : -1, tabs: [...tabs.values()].map(tab => ({ kind: 'virtual', id: 'virtual:' + tab.uri, uri: tab.uri, title: tab.title })) });
  function handle(event) {
    const reply = (value = null, ok = true, to = event) => { h.result(to, value, ok); return true; };
    switch (event.type) {
      case 'madeFile':
        steps.push([event.copied ? 'copied' : 'made', event.group]);
        return true;
      case 'moveFile':
        steps.push(['moved', event.group]);
        renameSync(event.path, event.newPath);
        return reply();
      case 'discardFile':
        steps.push(['deleted', event.group]);
        asked.push((event.trash ? 'bin ' : 'for good ') + event.path.slice(p.dir.length + 1).replaceAll('\\', '/'));
        rmSync(event.path, { recursive: true });
        return reply();
      case 'pick':
        asked.push(event.title + ': ' + event.placeholder);
        return reply(event.title === 'Review File Changes' ? answers.review : answers.confirm);
      case 'refactorPreview':
        asked.push('Refactor Preview: ' + event.edits.map(item => item.label));
        return reply(event.edits.map(item => item.index));
      case 'virtualDocument':
        if (!event.requestId) return true;
        tabs.set(event.uri, { ...event, background: event.background });
        show();
        return reply();
      case 'virtualMove': {
        const tab = tabs.get(event.uri);
        assert.deepEqual([tab.model, tab.version], [event.model, event.version]);
        tabs.delete(event.uri);
        if (event.to) tabs.set(event.to.uri, { ...tab, ...event.to, version: 1 });
        show();
        return reply();
      }
      case 'virtualSaveRequest':
        saving = event;
        h.send({ type: 'virtualWrite', uri: event.uri, model: event.model, version: event.version, session: 1, reason: 'manual' });
        return true;
      case 'virtualPrepared':
        return reply(null, tabs.get(event.uri).version === event.version);
      case 'virtualWritten':
        if (!event.error) tabs.get(event.uri).dirty = false;
        return reply(event.error ?? null, !event.error, saving);
      case 'virtualEncoding':
        return reply();
      case 'saveAsRequest':
        saved.push(event.target);
        return reply({ path: event.target.path ?? p.path });
      case 'edit': {
        const tab = tabs.get(event.path);
        if (!tab || tab.version !== event.version) return false;
        Object.assign(tab, { text: event.text, version: tab.version + 1, dirty: true });
        h.send({ type: 'virtualChanged', uri: event.path, model: tab.model, version: tab.version, text: tab.text, dirty: true });
        return reply();
      }
      case 'workspaceEdit':
        for (const change of event.virtualChanges ?? []) {
          const tab = tabs.get(change.uri);
          tab.version++;
          Object.assign(tab, { text: change.text, dirty: !change.reload });
          h.send({ type: 'virtualChanged', uri: change.uri, model: tab.model, version: tab.version, text: change.text,
            crlf: change.crlf, dirty: tab.dirty, reload: change.reload });
        }
        return reply();
    }
  }
  h = await launch(t, { ...p, handle }, resolve('test/files-fixture'));
  const run = async (body, ...args) => {
    h.send({ type: 'command', id: 'test.files', args: [`return (${body})()`, ...args] });
    return h.message();
  };
  return { h, p, run, asked, saved, tabs, answers, steps };
}
