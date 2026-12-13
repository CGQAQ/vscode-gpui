import assert from 'node:assert/strict';
import { mkdirSync, writeFileSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import test from 'node:test';
import { fileUri, launch, project } from './helpers.mjs';

const agent = { name: 'words', id: 'local.words', fullName: 'Word count', description: '%about%',
  commands: [{ name: 'count', description: 'Count' }, { name: 'hidden', when: 'chat.test' }] };
const model = 'test/echo';
const key = { session: 1, id: 1 };

function fixture(p, name, contributes, activate, options) {
  const dir = join(p.dir, name);
  mkdirSync(dir);
  writeFileSync(join(dir, 'package.json'), JSON.stringify({
    name, publisher: 'local', version: '1.0.0', main: 'extension.cjs', engines: { vscode: '^1.110.0' },
    contributes, ...options,
  }));
  writeFileSync(join(dir, 'package.nls.json'), JSON.stringify({ about: 'Count words' }));
  writeFileSync(join(dir, 'extension.cjs'), "const v = require('vscode'); exports.activate = " + activate.toString());
  return dir;
}

function echo(context) {
  let version = '1';
  const changes = new v.EventEmitter();
  context.subscriptions.push(changes,
    v.commands.registerCommand('fixture.change', () => { version = '2'; changes.fire(); }),
    v.lm.registerLanguageModelChatProvider('test', {
      onDidChangeLanguageModelChatInformation: changes.event,
      provideLanguageModelChatInformation() {
        return [{ id: 'echo', name: 'Offline', version, capabilities: {}, maxInputTokens: 50 }];
      },
      provideLanguageModelChatResponse(info, messages, options, progress) {
        const input = messages.at(-1).content[0].value;
        progress.report(new v.LanguageModelTextPart(options.requestInitiator + ':' + info.id + ':' + input));
      },
    }));
}

function chat(context) {
  const opaque = {};
  opaque.self = opaque;
  const participant = v.chat.createChatParticipant('local.words', async (request, session, stream, token) => {
    if (request.prompt === 'history') {
      const turns = session.history.map(t => t instanceof v.ChatRequestTurn ? [t.prompt, t.command, t.participant] :
        [t.result.metadata?.last, t.response[0]?.value.value]);
      stream.markdown(JSON.stringify(turns));
      return;
    }
    if (request.prompt === 'wait') {
      stream.progress('Waiting');
      await new Promise(resolve => token.onCancellationRequested(() => {
        stream.markdown('stale');
        v.window.showInformationMessage('"stopped"');
        resolve();
      }));
      return;
    }
    if (request.prompt === 'fail') return { errorDetails: { message: 'Test failed' } };
    if (request.prompt === 'large') return stream.markdown('a'.repeat(270000));
    if (request.prompt === 'files') {
      stream.filetree([{ name: 'notes.md' }], v.workspace.workspaceFolders[0].uri);
      stream.reference(v.Uri.parse('https://example.org/'));
      stream.anchor(v.Uri.parse('command:untrusted'), 'unsafe');
      return;
    }
    if (request.command !== 'count') {
      stream.markdown('ordinary');
      return;
    }
    stream.progress('Counting');
    const answer = await request.model.sendRequest([v.LanguageModelChatMessage.User(request.prompt)], {}, token);
    for await (const message of answer.text) stream.markdown(message);
    stream.button({ title: 'Inspect', command: 'fixture.inspect', arguments: [opaque, request.prompt] });
    return { metadata: { last: request.prompt } };
  });
  participant.followupProvider = {
    provideFollowups(result) {
      return result.metadata ? [{ label: 'Try again', prompt: 'again' }] : [];
    },
  };
  context.subscriptions.push(participant, participant.onDidReceiveFeedback(({ kind, result }) => {
    v.window.showInformationMessage(JSON.stringify([kind === v.ChatResultFeedbackKind.Helpful, result.metadata.last]));
  }), v.commands.registerCommand('fixture.inspect', (item, prompt) =>
    v.window.showInformationMessage(JSON.stringify([item === opaque, prompt]))),
  v.commands.registerCommand('fixture.drop', () => participant.dispose()));
}

async function open(t, { provider = chat, participants = [agent], extra, options, env } = {}) {
  const p = project(t);
  p.env = env;
  const modelDir = fixture(p, 'models', {
    languageModelChatProviders: [{ vendor: 'test', displayName: 'Local' }],
    commands: [{ command: 'fixture.active', title: 'Check' }, { command: 'fixture.context', title: 'Context' }],
  }, context => {
    require('./model.cjs')(context);
    context.subscriptions.push(v.commands.registerCommand('fixture.active', () =>
      v.window.showInformationMessage(JSON.stringify(v.extensions.getExtension('local.participant').isActive))),
    v.commands.registerCommand('fixture.context', () => v.commands.executeCommand('setContext', 'chat.test', true)));
  });
  writeFileSync(join(modelDir, 'model.cjs'), "const v = require('vscode'); module.exports = " + echo.toString());
  const dir = fixture(p, 'participant', { chatParticipants: participants }, provider, options);
  const h = await launch(t, p, modelDir, dir, ...extra?.(p) ?? []);
  h.send({ type: 'chat', op: 'models' });
  assert.equal((await h.next('chatModels')).models[0].id, model);
  return {
    ...h, path: p.path,
    ask(prompt, fields) { h.send({ type: 'chat', op: 'send', model, participant: agent.id, ...key, prompt, ...fields }); },
    chat(op, fields) { h.send({ type: 'chat', op, ...key, ...fields }); },
    roster: async () => (await h.next('chatParticipants')).participants,
    chunk: () => h.next('chatProgress'), done: () => h.next('chatDone'),
  };
}

test('participant discovery, activation, typed model streams, buttons, followups and feedback', async t => {
  const h = await open(t);
  const expected = { id: agent.id, name: 'words', fullName: agent.fullName, extensionId: 'local.participant',
    description: 'Count words', commands: [{ name: 'count', description: 'Count' }] };
  assert.deepEqual(await h.roster(), [expected]);
  h.command('fixture.active');
  assert.equal(await h.message(), false);
  h.ask('hello', { command: 'count' });
  assert.deepEqual(await h.chunk(), { type: 'chatProgress', ...key, status: 'Counting' });
  assert.equal((await h.chunk()).text, 'local.participant:echo:hello');
  const button = (await h.chunk()).button;
  assert.equal(button.title, 'Inspect');
  assert.deepEqual(Object.keys(button).sort(), ['handle', 'title']);
  assert.deepEqual(await h.done(), {
    type: 'chatDone', ...key,
    followups: [{ title: 'Try again', prompt: 'again', command: 'count', participant: agent.id }],
  });
  h.chat('button', { handle: button.handle });
  assert.deepEqual(await h.message(), [true, 'hello']);
  h.chat('vote', { helpful: true });
  assert.deepEqual(await h.message(), [true, 'hello']);
  h.chat('vote', { helpful: true });
  h.chat('vote', { helpful: false });
  assert.deepEqual(await h.message(), [false, 'hello']);
  h.ask('history', { id: 2 });
  assert.deepEqual(JSON.parse((await h.chunk()).text), [
    ['hello', 'count', agent.id], ['hello', 'local.participant:echo:hello'],
  ]);
  assert.ok(!(await h.done()).error);
  h.chat('clear');
  h.chat('button', { handle: button.handle });
  h.chat('vote', { helpful: true });
  h.command('fixture.active');
  assert.equal(await h.message(), true);
  await h.stop();
});

test('manifest and command when clauses refresh the roster and gate invocation before activation', async t => {
  const h = await open(t, { participants: [
    { ...agent, when: '!chat.test' },
    { id: 'new', name: 'new', when: 'chat.test', commands: agent.commands },
    { id: 'bad', name: 'two words' },
    { id: 'bad-location', name: 'editor', locations: ['editor'] },
  ] });
  assert.deepEqual((await h.roster()).map(p => p.id), [agent.id]);
  h.ask('none', { command: 'hidden' });
  assert.match((await h.done()).error, /disabled/);
  h.command('fixture.context');
  const [entry] = await h.roster();
  assert.equal(entry.id, 'new');
  assert.deepEqual(entry.commands.map(c => c.name), ['count', 'hidden']);
  h.ask('none', { id: 2 });
  assert.match((await h.done()).error, /disabled/);
  h.command('fixture.active');
  assert.equal(await h.message(), false);
  await h.stop();
});

test('feedback, history and extension metadata stay with the same participant and session', async t => {
  const h = await open(t, { extra: p => [fixture(p, 'other', {
    chatParticipants: [{ id: 'local.other', name: 'other' }],
  }, context => {
    context.subscriptions.push(v.chat.createChatParticipant('local.other', (_, session, stream) => {
      stream.markdown('turns:' + session.history.length);
    }));
  })] });
  h.ask('ordinary');
  assert.equal((await h.chunk()).text, 'ordinary');
  assert.ok(!(await h.done()).error);
  h.ask('private?', { id: 2, participant: 'local.other' });
  assert.equal((await h.chunk()).text, 'turns:0');
  assert.ok(!(await h.done()).error);
  h.ask('history', { session: 2 });
  assert.equal((await h.chunk()).text, '[]');
  assert.ok(!(await h.done()).error);
  h.chat('clear');
  h.ask('history', { id: 3 });
  assert.equal((await h.chunk()).text, '[]');
  assert.ok(!(await h.done()).error);
  await h.stop();
});

test('cancellation reaches the participant and drops late chunks, while other sessions stay independent', async t => {
  const h = await open(t);
  h.ask('wait');
  assert.equal((await h.chunk()).status, 'Waiting');
  h.chat('cancel', { id: 42 });
  h.ask('blocked', { id: 2 });
  assert.match((await h.done()).error, /in progress/);
  h.ask('ordinary', { session: 2 });
  assert.equal((await h.chunk()).text, 'ordinary');
  assert.equal((await h.done()).session, 2);
  h.chat('cancel');
  assert.deepEqual(await h.done(), { type: 'chatDone', ...key, cancelled: true });
  assert.equal(await h.message(), 'stopped');
  h.ask('history', { id: 3 });
  assert.equal((await h.chunk()).text, '[]');
  assert.ok(!(await h.done()).error);
  await h.stop();
});

test('participant disposal cancels a pending response and invalidates its earlier controls', async t => {
  const h = await open(t);
  h.ask('first', { command: 'count' });
  await h.chunk();
  await h.chunk();
  const { handle } = (await h.chunk()).button;
  await h.done();
  h.ask('wait', { id: 2 });
  assert.equal((await h.chunk()).status, 'Waiting');
  h.command('fixture.drop');
  assert.equal((await h.done()).cancelled, true);
  assert.equal(await h.message(), 'stopped');
  h.chat('button', { handle });
  h.ask('another', { id: 3 });
  assert.match((await h.done()).error, /no longer available/);
  h.command('fixture.active');
  assert.equal(await h.message(), true);
  await h.stop();
});

test('missing models, provider errors and oversized output produce errors without history', async t => {
  const h = await open(t);
  h.ask('unavailable', { model: 'missing' });
  assert.match((await h.done()).error, /language model/);
  h.ask('fail', { id: 2 });
  assert.equal((await h.done()).error, 'Test failed');
  h.ask('large', { id: 3 });
  assert.match((await h.done()).error, /size limit/);
  h.ask('history', { id: 4 });
  assert.equal((await h.chunk()).text, '[]');
  assert.ok(!(await h.done()).error);
  await h.stop();
});

test('unrelated registrations cannot handle another extension’s participant id', async t => {
  const h = await open(t, { provider: () => {}, extra: p => [
    fixture(p, 'other', {}, context => {
      context.subscriptions.push(v.chat.createChatParticipant('local.words', (_, __, stream) => stream.markdown('wrong')));
    }, { activationEvents: ['onChatParticipant:local.words'] }),
  ] });
  h.ask('check');
  assert.match((await h.done()).error, /no longer available/);
  await h.stop();
});

test('file tree, clickable HTTPS reference and non-clickable command anchor', async t => {
  const h = await open(t);
  h.ask('files');
  assert.match((await h.chunk()).text, /notes\.md/);
  assert.match((await h.chunk()).button.title, /example\.org/);
  assert.deepEqual(await h.chunk(), { type: 'chatProgress', ...key, status: 'unsafe' });
  assert.ok(!(await h.done()).error);
  await h.stop();
});

function withTool(context) {
  let previous;
  const invoke = async (word, token) => {
    try {
      const result = await v.lm.invokeTool('demo_echo', { input: { word }, toolInvocationToken: token });
      return result.content[0].value;
    } catch (error) { return error.message; }
  };
  context.subscriptions.push(v.chat.createChatParticipant('local.words', async (request, _, stream) => {
    const token = request.toolInvocationToken;
    if (request.prompt === 'previous') {
      stream.markdown(await invoke('stale', previous));
    } else {
      previous = token;
      stream.markdown(await invoke(request.prompt, token));
    }
  }));
}

const echoTool = { name: 'demo_echo', displayName: 'Echo', modelDescription: 'Echo text',
  toolReferenceName: 'echo', canBeReferencedInPrompt: true };
const picked = { id: echoTool.name, extensionId: 'local.tool' };

function toolExtension(p) {
  return [fixture(p, 'tool', { languageModelTools: [echoTool] }, context => {
    context.subscriptions.push(v.lm.registerTool('demo_echo', {
      prepareInvocation(options) {
        if (options.input.word === 'confirm') return {
          confirmationMessages: { title: 'Echo?', message: 'Approve just once' },
        };
      },
      async invoke(options, token) {
        if (options.input.word === 'wait') {
          await v.window.showInformationMessage('"started"');
          await new Promise(() => token.onCancellationRequested(() => v.window.showInformationMessage('"tool stopped"')));
        }
        const actual = options.toolInvocationToken;
        const answer = [options.input.word, !!actual.requestId, actual.sessionResource instanceof v.Uri, options.model.id];
        return new v.LanguageModelToolResult([new v.LanguageModelTextPart(JSON.stringify(answer))]);
      },
    }));
  }, { enabledApiProposals: ['chatParticipantAdditions'] })];
}

function referenceReader(context) {
  context.subscriptions.push(v.chat.createChatParticipant('local.words', async (request, session, stream) => {
    if (request.command === 'count') {
      const result = await v.lm.invokeTool(request.toolReferences[0].name, {
        input: { word: request.prompt }, toolInvocationToken: request.toolInvocationToken,
      });
      stream.markdown(result.content[0].value);
      return;
    }
    stream.markdown(JSON.stringify({
      prompt: request.prompt, files: request.references.map(ref => ref.name), tools: request.toolReferences,
      history: session.history.filter(turn => turn instanceof v.ChatRequestTurn).map(turn => turn.toolReferences),
      active: v.extensions.getExtension('local.tool').isActive,
    }));
  }));
}

test('typed UTF-16 tool references and files stay separate in chat and history until explicit invocation', async t => {
  const h = await open(t, { provider: referenceReader, extra: toolExtension });
  const prompt = '🔧 #echo,\u0085#echo!';
  const first = { ...picked, range: [3, 8] };
  const last = { ...picked, range: [10, 15] };
  h.ask(prompt, { attachments: [{ path: h.path }], toolReferences: [first, last, first, picked, picked] });
  const tools = [{ name: 'demo_echo', range: first.range }, { name: 'demo_echo', range: last.range }, { name: 'demo_echo' }];
  assert.deepEqual(JSON.parse((await h.chunk()).text), {
    prompt, files: ['test.js'], tools, history: [], active: false,
  });
  assert.ok(!(await h.done()).error);
  h.ask('#echo', { id: 2 });
  assert.deepEqual(JSON.parse((await h.chunk()).text), {
    prompt: '#echo', files: [], tools: [], history: [tools], active: false,
  });
  assert.ok(!(await h.done()).error);
  h.ask('confirm', { id: 3, command: 'count', toolReferences: [picked] });
  const modal = await h.next('modalMessage');
  assert.match(modal.detail, /local\.tool · demo_echo/);
  h.result(modal, 1);
  assert.deepEqual(JSON.parse((await h.chunk()).text), ['confirm', true, true, 'echo']);
  assert.ok(!(await h.done()).error);
  await h.stop();
});

test('malformed, forged and oversized tool references are rejected before participant activation', async t => {
  const h = await open(t, { provider: referenceReader, extra: toolExtension });
  let id = 0;
  for (const toolReferences of [
    null, {}, [null], [picked, {}], [{ id: picked.id }], [{ ...picked, extensionId: 'other.vendor' }],
    [{ ...picked, id: 'unknown' }], Array(17).fill(picked),
    ...[null, [], {}, [0], [0, 5, 6], [-1, 4], ['0', 5], [0, '5'], [0.5, 5.5], [0, 4], [1, 6],
      [6, 11], [14, 19], [20, 25], [21, 26]].map(range => [{ ...picked, range }]),
  ]) {
    h.ask('#echo #echo- x#echo #Echo', { id: ++id, toolReferences });
    assert.match((await h.done()).error, /tool/);
  }
  h.command('fixture.active');
  assert.equal(await h.message(), false);
  const ranges = Array.from({ length: 16 }, (_, i) => [i * 6, i * 6 + 5]);
  h.ask(Array(16).fill('#echo').join(' '), { id: ++id, toolReferences: ranges.map(range => ({ ...picked, range })) });
  assert.deepEqual(JSON.parse((await h.chunk()).text).tools.map(ref => ref.range), ranges);
  assert.ok(!(await h.done()).error);
  await h.stop();
});

test('a colliding short name requires an explicit picker selection', async t => {
  const h = await open(t, { provider: referenceReader, extra: p => [...toolExtension(p),
    fixture(p, 'other', { languageModelTools: [{ ...echoTool, name: 'other_echo' }] }, () => {}),
  ] });
  assert.equal((await h.next('chatTools')).tools.length, 2);
  h.ask('#echo', { toolReferences: [{ ...picked, range: [0, 5] }] });
  assert.match((await h.done()).error, /Ambiguous/);
  h.ask('picked', { id: 2, toolReferences: [picked] });
  assert.deepEqual(JSON.parse((await h.chunk()).text).tools, [{ name: 'demo_echo' }]);
  assert.ok(!(await h.done()).error);
  await h.stop();
});

test('tool eligibility is checked again after lazy participant activation', async t => {
  const h = await open(t, {
    provider: async context => {
      await v.commands.executeCommand('setContext', 'chat.test', true);
      context.subscriptions.push(v.chat.createChatParticipant('local.words', (_, __, stream) => stream.markdown('stale')));
    },
    extra: p => [fixture(p, 'tool', { languageModelTools: [{ ...echoTool, when: '!chat.test' }] }, () => {})],
  });
  assert.equal((await h.next('chatTools')).tools[0].id, picked.id);
  h.ask('skip', { toolReferences: [picked] });
  assert.deepEqual((await h.next('chatTools')).tools, []);
  assert.match((await h.done()).error, /no longer available/);
  h.ask('skip', { id: 2, toolReferences: [picked] });
  assert.match((await h.done()).error, /no longer available/);
  await h.stop();
});

test('chat tokens deliver tool context, preserve native permission prompts and expire on completion', async t => {
  const h = await open(t, { provider: withTool, extra: toolExtension });
  h.ask('confirm');
  const modal = await h.next('modalMessage');
  assert.match(modal.detail, /local.participant/);
  h.result(modal, 1);
  assert.deepEqual(JSON.parse((await h.chunk()).text), ['confirm', true, true, 'echo']);
  assert.ok(!(await h.done()).error);
  h.ask('previous', { id: 2 });
  assert.match((await h.chunk()).text, /Unknown chat session/);
  assert.ok(!(await h.done()).error);
  await h.stop();
});

test('ending a chat cancels a tool even when its caller supplied no cancellation token', async t => {
  const h = await open(t, { provider: withTool, extra: toolExtension });
  h.ask('wait');
  assert.equal(await h.message(), 'started');
  h.chat('clear');
  assert.equal((await h.done()).cancelled, true);
  assert.equal(await h.message(), 'tool stopped');
  await h.stop();
});

test('an updated model cancels pending work and starts fresh participant history', async t => {
  const h = await open(t);
  h.ask('first');
  assert.equal((await h.chunk()).text, 'ordinary');
  assert.ok(!(await h.done()).error);
  h.ask('wait', { id: 2 });
  await h.chunk();
  h.command('fixture.change');
  assert.match((await h.done()).error, /model or account changed/);
  assert.equal(await h.message(), 'stopped');
  assert.equal((await h.next('chatModels')).models[0].version, '2');
  h.ask('must not be sent', { id: 3 });
  assert.match((await h.done()).error, /model or account changed/);
  h.ask('history', { id: 4, session: 2 });
  assert.equal((await h.chunk()).text, '[]');
  assert.ok(!(await h.done()).error);
  await h.stop();
});

test('history retains the latest twenty completed turns and never replays duplicate requests', async t => {
  const h = await open(t, { provider: context => {
    context.subscriptions.push(v.chat.createChatParticipant('local.words', (request, history, stream) => {
      stream.markdown(JSON.stringify([request.prompt, history.history.length, history.history[0]?.prompt]));
    }));
  } });
  for (let id = 1; id <= 22; id++) {
    h.ask(String(id), { id });
    const turn = JSON.parse((await h.chunk()).text);
    if (id === 22) assert.deepEqual(turn, ['22', 40, '2']);
    assert.equal((await h.done()).id, id);
    h.ask('duplicate', { id });
  }
  await h.stop();
});

test('the offline participant example computes a reply and a follow-up from its own history', async t => {
  const base = resolve('../examples/offline-chat');
  const h = await launch(t, project(t), join(base, 'provider'), join(base, 'participant'));
  h.send({ type: 'chat', op: 'models' });
  const [{ id: model }] = (await h.next('chatModels')).models;
  const [{ id: participant, name }] = (await h.next('chatParticipants')).participants;
  assert.equal(name, 'stats');
  const event = { type: 'chat', op: 'send', model, participant, ...key };
  h.send({ ...event, command: 'count', prompt: 'red green red' });
  const chunk = () => h.next('chatProgress');
  assert.equal((await chunk()).status, 'Counting text locally');
  const reply = (await chunk()).text + (await chunk()).text;
  assert.equal(reply, '3 words · 13 characters · 1 line');
  const { handle, title } = (await chunk()).button;
  assert.equal(title, 'Show count');
  const [followup] = (await h.next('chatDone')).followups;
  h.send({ type: 'chat', ...key, op: 'button', handle });
  assert.equal((await h.next('message')).text, reply);
  h.send({ type: 'chat', ...key, op: 'vote', helpful: true });
  assert.equal((await h.next('message')).text, 'You marked /count helpful.');
  assert.equal(followup.command, 'top');
  h.send({ ...event, id: 2, ...followup });
  assert.equal((await chunk()).text, 'red × 2 · green × 1');
  assert.ok(!(await h.next('chatDone')).error);
  await h.stop();
});

function references(context) {
  context.subscriptions.push(v.chat.createChatParticipant('local.words', async (request, session, stream) => {
    const describe = ref => {
      const selected = ref.value instanceof v.Location;
      const uri = selected ? ref.value.uri : ref.value;
      return { name: ref.name, id: ref.id, file: uri instanceof v.Uri && uri.fsPath,
        selection: selected ? [ref.value.range.start, ref.value.range.end] : null };
    };
    const history = session.history.filter(turn => turn instanceof v.ChatRequestTurn);
    const [ref] = request.references;
    let text;
    if (ref?.value instanceof v.Location) {
      const doc = await v.workspace.openTextDocument(ref.value.uri);
      text = doc.getText(ref.value.range);
    }
    stream.markdown(JSON.stringify({
      prompt: request.prompt, current: request.references.map(describe), text,
      history: history.map(turn => turn.references.map(describe)),
    }));
  }));
}

test('file and selection references preserve URI identity, live UTF-16 ranges and typed participant history', async t => {
  const h = await open(t, { provider: references });
  const path = h.path;
  const anchor = { line: 0, character: 3 };
  const end = { line: 1, character: 2 };
  h.send({ type: 'document', path, languageId: 'javascript', version: 1, dirty: true, active: true,
    text: '🔧 live\né test', anchor, activePosition: end });
  const file = { name: 'test.js', id: fileUri(path), file: path, selection: null };
  const selection = { ...file, id: file.id + '[1,4 -> 2,3]', selection: [anchor, end] };
  h.ask('file', { attachments: [{ path }] });
  assert.deepEqual(JSON.parse((await h.chunk()).text), { prompt: 'file', current: [file], history: [] });
  assert.ok(!(await h.done()).error);
  const closed = join(dirname(path), 'more text.md');
  writeFileSync(closed, 'Outside the prompt');
  const other = { name: 'more text.md', id: fileUri(closed), file: closed, selection: null };
  const last = { line: 1, character: 6 };
  const second = { ...file, id: file.id + '[2,3 -> 2,7]', selection: [end, last] };
  const expected = [selection, other, file, second];
  h.ask('selection', { id: 2, attachments: [
    { path, version: 1, range: { start: end, end: anchor } }, { path: closed }, { path },
    { path, range: { start: anchor, end } }, { path, range: { start: end, end: last } }, { path: closed },
  ] });
  assert.deepEqual(JSON.parse((await h.chunk()).text), {
    prompt: 'selection', current: expected, text: 'live\né ', history: [[file]],
  });
  assert.ok(!(await h.done()).error);
  h.ask('now', { id: 3 });
  assert.deepEqual(JSON.parse((await h.chunk()).text), { prompt: 'now', current: [], history: [[file], expected] });
  assert.ok(!(await h.done()).error);
  h.chat('clear');
  h.ask('new', { id: 4 });
  assert.deepEqual(JSON.parse((await h.chunk()).text), { prompt: 'new', current: [], history: [] });
  assert.ok(!(await h.done()).error);
  await h.stop();
});

test('unresolvable or malformed attachments fail before activating a participant', async t => {
  const h = await open(t);
  const path = h.path;
  const range = { start: { line: 0, character: 0 }, end: { line: 0, character: 2 } };
  h.ask('closed selection', { attachments: [{ path, range }] });
  assert.match((await h.done()).error, /chat selection/);
  h.send({ type: 'document', path, languageId: 'javascript', version: 1, dirty: true, active: true, text: '🔧' });
  let id = 1;
  for (const attachments of [
    null, {}, false, [null], Array(17).fill({ path }),
    [{ path: 'test.js' }], [{ path: 'https://example.org/' }], [{ path: path + '\0' }],
    [{ path: '//remote.example/path' }], [{ path, range: {} }], [{ path: dirname(path) }],
    [{ path, range, version: 2 }], [{ path }, { path: path + '.missing' }],
    ...[-1, 0, 1, 3, 0.25, 2 ** 31, '2'].map(character =>
      [{ path, range: { ...range, end: { line: 0, character } } }]),
    [{ path, range: { ...range, end: { line: 1, character: 0 } } }],
  ]) {
    h.ask('skip', { id: ++id, attachments });
    assert.match((await h.done()).error, /chat attachment|chat selection/);
  }
  h.command('fixture.active');
  assert.equal(await h.message(), false);
  h.ask('valid', { id: ++id, attachments: Array(16).fill({ path, range }) });
  assert.equal((await h.chunk()).text, 'ordinary');
  assert.ok(!(await h.done()).error);
  await h.stop();
});
