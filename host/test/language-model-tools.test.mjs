import assert from 'node:assert/strict';
import { mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import test from 'node:test';
import { launch, project } from './helpers.mjs';

function fixture(p, name, contributes, activate, options = {}) {
  const dir = join(p.dir, name);
  mkdirSync(dir);
  writeFileSync(join(dir, 'package.json'), JSON.stringify({
    name, publisher: 'local', version: '1.0.0', engines: { vscode: '^1.110.0' },
    main: 'extension.cjs', contributes, ...options,
  }));
  writeFileSync(join(dir, 'extension.cjs'), "const v = require('vscode'); exports.activate = " + activate.toString());
  return dir;
}

const echo = {
  name: 'demo_echo', displayName: 'Echo', modelDescription: 'Echo a word', tags: ['demo'],
  toolReferenceName: 'repeat', canBeReferencedInPrompt: true, when: 'demo.ready',
  inputSchema: { type: 'object', required: ['word'], properties: { word: { type: 'string' } } },
};

function provider(context) {
  let calls = 0;
  const registration = v.lm.registerTool('demo_echo', {
    prepareInvocation({ input }) {
      if (input.word === 'approve') return {
        confirmationMessages: { title: 'Confirm echo', message: new v.MarkdownString('Send this word?') },
        invocationMessage: 'Echoing',
      };
      if (input.word === 'invalid') throw new Error('Bad word');
    },
    async invoke({ input, tokenizationOptions }, token, progress) {
      calls++;
      if (input.word === 'error') throw new Error('Echo failed');
      if (input.word === 'wait') {
        progress?.report({ message: 'Waiting', increment: 25 });
        await new Promise(() => token.onCancellationRequested(() => v.window.showInformationMessage('"cancelled"')));
      }
      const suffix = tokenizationOptions ? '/' + await tokenizationOptions.countTokens(input.word, token)
        + '/' + tokenizationOptions.tokenBudget : '';
      return new v.LanguageModelToolResult([
        new v.LanguageModelTextPart(input.word + suffix),
        new v.LanguageModelDataPart(new Uint8Array([0, 255, 4]), 'application/octet-stream'),
      ]);
    },
  });
  context.subscriptions.push(registration,
    v.commands.registerCommand('fixture.calls', () => calls),
    v.commands.registerCommand('fixture.unregister', () => registration.dispose()));
}

async function run(t, action, { tools = [echo], implementation = provider, settings, options, client } = {}) {
  const p = project(t);
  if (settings) {
    mkdirSync(join(p.root, '.vscode'));
    writeFileSync(join(p.root, '.vscode', 'settings.json'), JSON.stringify(settings));
  }
  const dir = fixture(p, 'consumer', { commands: [{ command: 'client.run', title: 'Use tool' }] }, context => {
    const run = require('./run.cjs');
    context.subscriptions.push(v.commands.registerCommand('client.run', async () => {
      const value = await run(v);
      return v.window.showInformationMessage(JSON.stringify(value));
    }));
  }, client);
  writeFileSync(join(dir, 'run.cjs'), 'module.exports = ' + action.toString());
  const h = await launch(t, p, dir, fixture(p, 'tools', { languageModelTools: tools }, implementation, options));
  h.command('client.run');
  return h;
}

test('tool discovery, reference context, lazy activation, token counting and binary result', async t => {
  const h = await run(t, async v => {
    const active = () => v.extensions.getExtension('local.tools').isActive;
    const before = active();
    const [tool] = v.lm.tools;
    await v.commands.executeCommand('setContext', 'demo.ready', true);
    const reference = v.lm.tools[0].fullReferenceName;
    await v.commands.executeCommand('setContext', 'demo.ready', false);
    const hidden = v.lm.tools[0].fullReferenceName;
    const result = await v.lm.invokeTool(tool.name, {
      input: { word: 'hi' }, tokenizationOptions: { tokenBudget: 31, countTokens: async word => word.length },
    });
    const [word, bytes] = result.content;
    return [before, tool, reference, hidden, active(), word.value, bytes.mimeType, [...bytes.data]];
  });
  assert.deepEqual(await h.message(), [
    false, { name: echo.name, description: echo.modelDescription, tags: echo.tags, inputSchema: echo.inputSchema },
    'local.tools/repeat', null, true, 'hi/2/31', 'application/octet-stream', [0, 255, 4],
  ]);
  await h.stop();
});

test('an unissued tool invocation token is rejected before activating the provider', async t => {
  const h = await run(t, async v => {
    // Pass upstream's structural check so the host must reject the context.
    const toolInvocationToken = { sessionResource: v.Uri.parse('test:/session'), requestId: '1' };
    try {
      await v.lm.invokeTool('demo_echo', { input: { word: 'hi' }, toolInvocationToken });
      return 'unexpected success';
    } catch (error) {
      return [error.message, v.extensions.getExtension('local.tools').isActive];
    }
  });
  assert.deepEqual(await h.message(), ['Invalid tool invocation token', false]);
  await h.stop();
});

test('invalid input fails before activation, provider errors surface and disposal keeps manifest metadata', async t => {
  const h = await run(t, async v => {
    const invoke = async (word, name = 'demo_echo') => {
      try { await v.lm.invokeTool(name, { input: { word } }); }
      catch (e) { return e.message; }
    };
    const invalid = await invoke(42);
    const active = v.extensions.getExtension('local.tools').isActive;
    const failed = [await invoke('invalid'), await invoke('error')];
    await v.commands.executeCommand('fixture.unregister');
    return [invalid, active, failed, v.lm.tools.length, await invoke('hello'), await invoke('hello', 'unknown')];
  });
  const [invalid, active, failed, count, disposed, unknown] = await h.message();
  assert.match(invalid, /Invalid tool input/);
  assert.equal(active, false);
  assert.deepEqual(failed, ['Bad word', 'Echo failed']);
  assert.equal(count, 1);
  assert.match(disposed, /implementation registered/);
  assert.match(unknown, /not contributed/);
  await h.stop();
});

test('a tool cannot keep another extension’s token counter after the invocation ends', async t => {
  const h = await run(t, async v => {
    const inputs = [];
    const result = await v.lm.invokeTool('demo_echo', {
      input: { word: 'hello' },
      tokenizationOptions: { tokenBudget: 12, countTokens: async word => { inputs.push(word); return word.length; } },
    });
    return [result.content[0].value, await v.commands.executeCommand('fixture.reuse'), inputs];
  }, { implementation: context => {
    let count;
    context.subscriptions.push(v.lm.registerTool('demo_echo', {
      async invoke({ input, tokenizationOptions }) {
        count = tokenizationOptions.countTokens;
        return new v.LanguageModelToolResult([new v.LanguageModelTextPart(String(await count(input.word)))]);
      },
    }), v.commands.registerCommand('fixture.reuse', async () => {
      try { return await count('late'); } catch (error) { return error.name; }
    }));
  } });
  assert.deepEqual(await h.message(), ['5', 'Canceled', ['hello']]);
  await h.stop();
});

test('ending a tool invocation cancels its outstanding count without dropping the result', async t => {
  const h = await run(t, async v => {
    const result = await v.lm.invokeTool('demo_echo', {
      input: { word: 'hello' },
      tokenizationOptions: { tokenBudget: 12, countTokens: (input, token) => {
        v.commands.executeCommand('fixture.started');
        return new Promise(() => token.onCancellationRequested(() => v.window.showInformationMessage('"stopped"')));
      } },
    });
    return result.content[0].value;
  }, { implementation: context => {
    let start;
    const started = new Promise(resolve => { start = resolve; });
    context.subscriptions.push(v.commands.registerCommand('fixture.started', () => start()),
      v.lm.registerTool('demo_echo', {
        async invoke({ input, tokenizationOptions }) {
          tokenizationOptions.countTokens(input.word).catch(error => v.window.showInformationMessage(JSON.stringify(error.name)));
          await started;
          return new v.LanguageModelToolResult([new v.LanguageModelTextPart('done')]);
        },
      }));
  } });
  assert.deepEqual([await h.message(), await h.message(), await h.message()].sort(), ['Canceled', 'done', 'stopped']);
  await h.stop();
});

test('a modal confirmation is required for each invocation, including after dismissing one', async t => {
  const h = await run(t, async v => {
    const results = [];
    for (let i = 0; i < 2; i++) {
      try {
        const result = await v.lm.invokeTool('demo_echo', { input: { word: 'approve' } });
        results.push(result.content[0].value);
      } catch (e) { results.push(e.name); }
    }
    return [...results, await v.commands.executeCommand('fixture.calls')];
  });
  const modal = await h.next('modalMessage');
  assert.equal(modal.level, 'warn');
  assert.equal(modal.text, 'Confirm echo');
  assert.match(modal.detail, /^Requested by local\.consumer\n/);
  assert.match(modal.detail, /local\.tools · demo_echo\n\nSend this word\?/);
  assert.deepEqual(modal.buttons.map(b => [b.label, b.isCloseAffordance]), [['Cancel', true], ['Allow Once', false]]);
  h.result(modal, undefined, false);
  h.result(await h.next('modalMessage'), 1);
  assert.deepEqual(await h.message(), ['Canceled', 'approve', 1]);
  await h.stop();
});

test('disposal while awaiting approval cancels the pending invocation', async t => {
  const h = await run(t, async v => {
    try { await v.lm.invokeTool('demo_echo', { input: { word: 'approve' } }); }
    catch (e) { return [e.name, await v.commands.executeCommand('fixture.calls')]; }
  });
  const modal = await h.next('modalMessage');
  h.command('fixture.unregister');
  assert.deepEqual(await h.message(), ['Canceled', 0]);
  h.result(modal, 1);
  await h.stop();
});

test('proposed progress reports precede completion and cancellation reaches the active tool', async t => {
  const h = await run(t, async v => {
    const cancel = new v.CancellationTokenSource();
    const registration = v.commands.registerCommand('client.cancel', () => cancel.cancel());
    try { await v.lm.invokeTool('demo_echo', { input: { word: 'wait' } }, cancel.token); }
    catch (e) { return e.name; }
    finally { registration.dispose(); cancel.dispose(); }
  }, { options: { enabledApiProposals: ['toolProgress'] } });
  const { id, title } = await h.next('progress');
  assert.equal(title, 'Echo');
  const step = await h.next('progress');
  assert.deepEqual([step.id, step.message, step.percent, step.done], [id, 'Waiting', 25, false]);
  h.command('client.cancel');
  assert.deepEqual([await h.message(), await h.message()].sort(), ['Canceled', 'cancelled']);
  assert.equal((await h.next('progress')).done, true);
  await h.stop();
});

test('tool settings block discovery and direct calls without activating the provider', async t => {
  const h = await run(t, async v => {
    try { await v.lm.invokeTool('demo_echo', { input: { word: 'hello' } }); }
    catch (e) { return [v.lm.tools.length, e.message, v.extensions.getExtension('local.tools').isActive]; }
  }, { settings: { 'chat.extensionTools.enabled': false } });
  assert.deepEqual(await h.message(), [0, 'Extension tools are disabled', false]);
  await h.stop();
});

test('undeclared implementations and invalid or reserved names and tags stay out of the registry', async t => {
  const h = await run(t, async v => {
    let denied;
    try { v.lm.registerTool('demo_echo', {}); }
    catch (e) { denied = e.message; }
    const result = await v.lm.invokeTool('demo_echo', { input: { word: 'works' } });
    return [v.lm.tools.map(tool => tool.name), denied, result.content[0].value];
  }, { tools: [echo, { ...echo, name: 'bad.name' }, { ...echo, name: 'vscode_test' },
    { ...echo, name: 'private', tags: ['copilot_private'] }, { ...echo, name: 'missing', toolReferenceName: '' }] });
  assert.deepEqual(await h.message(), [['demo_echo'], 'Tool not contributed: demo_echo', 'works']);
  await h.stop();
});

test('pre-cancelled calls neither activate nor execute a tool', async t => {
  const h = await run(t, async v => {
    const cancel = new v.CancellationTokenSource();
    cancel.cancel();
    try { await v.lm.invokeTool('demo_echo', { input: { word: 'skip' } }, cancel.token); }
    catch (e) { return [e.name, v.extensions.getExtension('local.tools').isActive]; }
    finally { cancel.dispose(); }
  });
  assert.deepEqual(await h.message(), ['Canceled', false]);
  await h.stop();
});

test('proposed dynamic tools publish immediately, reject replacements and disappear on disposal', async t => {
  const h = await run(t, async v => {
    const definition = { name: 'dynamic', displayName: 'Example', description: 'Returns a word',
      userDescription: 'Example', toolReferenceName: 'word' };
    const registration = v.lm.registerToolDefinition(definition, {
      invoke() { return new v.LanguageModelToolResult([new v.LanguageModelTextPart('hello')]); },
    });
    let duplicate;
    try { v.lm.registerToolDefinition(definition, {}); }
    catch (e) { duplicate = e.message; }
    const result = await v.lm.invokeTool('dynamic', { input: {} });
    const [tool] = v.lm.tools;
    registration.dispose();
    let disposed;
    try { await v.lm.invokeTool('dynamic', { input: {} }); }
    catch (e) { disposed = e.message; }
    return [duplicate, result.content[0].value, tool.fullReferenceName, disposed, v.lm.tools.length];
  }, { tools: [], client: { enabledApiProposals: ['languageModelToolSupportsModel'] } });
  assert.deepEqual(await h.message(), ['Tool already registered: dynamic', 'hello', 'local.consumer/word',
    'Tool dynamic was not contributed', 0]);
  await h.stop();
});

test('cancelling an open confirmation and approving the stale dialog does not run the tool', async t => {
  const h = await run(t, async v => {
    const cancel = new v.CancellationTokenSource();
    const registration = v.commands.registerCommand('client.cancel', () => cancel.cancel());
    try { await v.lm.invokeTool('demo_echo', { input: { word: 'approve' } }, cancel.token); }
    catch (e) {
      await v.window.showInformationMessage(JSON.stringify(e.name));
      const result = await v.lm.invokeTool('demo_echo', { input: { word: 'approve' } });
      return [result.content[0].value, await v.commands.executeCommand('fixture.calls')];
    } finally { registration.dispose(); cancel.dispose(); }
  });
  const stale = await h.next('modalMessage');
  h.command('client.cancel');
  assert.equal(await h.message(), 'Canceled');
  h.result(stale, 1);
  h.result(await h.next('modalMessage'), 1);
  assert.deepEqual(await h.message(), ['approve', 1]);
  await h.stop();
});

test('startup extensions discover tools before a user command and settings changes revoke active providers', async t => {
  const p = project(t);
  const dir = fixture(p, 'consumer', {}, async () => {
    const before = v.lm.tools.map(item => item.name);
    const result = await v.lm.invokeTool('demo_echo', { input: { word: 'ok' } });
    await v.workspace.getConfiguration('chat.agent').update('enabled', false, v.ConfigurationTarget.Workspace);
    let blocked;
    try { await v.lm.invokeTool('demo_echo', { input: { word: 'blocked' } }); }
    catch (e) { blocked = e.message; }
    await v.window.showInformationMessage(JSON.stringify([before, result.content[0].value, v.lm.tools.length, blocked]));
  }, { activationEvents: ['*'] });
  const h = await launch(t, p, dir, fixture(p, 'tools', { languageModelTools: [echo] }, provider));
  assert.deepEqual(await h.message(), [['demo_echo'], 'ok', 0, 'Extension tools are disabled']);
  await h.stop();
});

test('simultaneous tool calls keep token counting callbacks and budgets isolated', async t => {
  const h = await run(t, async v => Promise.all([4, 9].map(async n => {
    const result = await v.lm.invokeTool('demo_echo', {
      input: { word: 'word' }, tokenizationOptions: { tokenBudget: n,
        countTokens: async word => { await new Promise(resolve => setTimeout(resolve, 10 - n)); return n * word.length; } },
    });
    return result.content[0].value;
  })));
  assert.deepEqual(await h.message(), ['word/16/4', 'word/36/9']);
  await h.stop();
});

test('unresolved schema references fail without running the tool', async t => {
  const h = await run(t, async v => {
    try { await v.lm.invokeTool('demo_echo', { input: { word: 'hello' } }); }
    catch (e) { return [e.message, v.extensions.getExtension('local.tools').isActive]; }
  }, { tools: [{ ...echo, inputSchema: { $ref: 'gpui://unavailable/schema' } }] });
  const [message, active] = await h.message();
  assert.match(message, /Invalid tool input/);
  assert.equal(active, false);
  await h.stop();
});
