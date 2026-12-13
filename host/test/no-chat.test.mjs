import assert from 'node:assert/strict';
import { mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import test from 'node:test';
import { launch, project } from './helpers.mjs';

function extension(p, name, contributes, activate) {
  const dir = join(p.dir, name);
  mkdirSync(dir);
  writeFileSync(join(dir, 'package.json'), JSON.stringify({
    publisher: 'local', name, version: '1.0.0', engines: { vscode: '^1.110.0' },
    main: 'extension.cjs', contributes,
  }));
  writeFileSync(join(dir, 'extension.cjs'), "const v = require('vscode'); exports.activate = " + activate.toString());
  return dir;
}

async function start(t) {
  const p = project(t);
  const participant = extension(p, 'participant', {
    chatParticipants: [{ id: 'local.words', name: 'words', description: 'Count words' }],
  }, () => { throw new Error('A participant-only contribution should stay inactive'); });
  const probe = extension(p, 'probe', {
    commands: [{ command: 'test.capabilities', title: 'Check capabilities' }],
    languageModelTools: [{ name: 'demo_echo', displayName: 'Echo', modelDescription: 'Echo text',
      toolReferenceName: 'echo', canBeReferencedInPrompt: true, when: 'demo.ready' }],
  }, context => {
    context.subscriptions.push(v.commands.registerCommand('test.capabilities', async () => {
      await v.commands.executeCommand('setContext', 'demo.ready', true);
      const commands = await v.commands.getCommands(true);
      await v.window.showInformationMessage(JSON.stringify({
        chat: 'chat' in v, interactive: 'interactive' in v,
        participant: v.extensions.getExtension('local.participant').isActive,
        models: typeof v.lm.selectChatModels, providers: typeof v.lm.registerLanguageModelChatProvider,
        tools: typeof v.lm.invokeTool,
        commands: commands.filter(id => id.startsWith('workbench.action.chat.') || id === 'workbench.view.chat'),
      }));
    }));
  });
  return launch(t, p, participant, probe);
}

test('extensions can detect the absence of built-in Chat while model and tool APIs remain available', async t => {
  const h = await start(t);
  const menus = await h.next('menus');
  assert.ok(menus.palette['test.capabilities']);
  const ids = [...h.ready.builtinCommands.map(command => command.id), ...Object.keys(menus.palette)];
  assert.deepEqual(ids.filter(id => id.startsWith('workbench.action.chat.') || id === 'workbench.view.chat'), []);
  h.command('test.capabilities');
  assert.deepEqual(await h.message(), {
    chat: false, interactive: false, participant: false,
    models: 'function', providers: 'function', tools: 'function', commands: [],
  });
  // The command response bounds the check without a timer. Include startup,
  // extension discovery and context changes that used to update the picker.
  assert.deepEqual(h.pendingTypes().filter(type => type.startsWith('chat')), []);
  await h.stop();
});

test('a retired chat request cannot wake a participant extension', async t => {
  const h = await start(t);
  h.send({ type: 'chat', op: 'send', session: 1, id: 1, participant: 'local.words', prompt: 'hello' });
  assert.equal((await h.next('error')).text, 'Unknown workbench event chat');
  h.command('test.capabilities');
  assert.equal((await h.message()).participant, false);
  assert.deepEqual(h.pendingTypes().filter(type => type.startsWith('chat')), []);
  await h.stop(/Error: Unknown workbench event chat/);
});
