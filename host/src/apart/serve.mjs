// An extension host beside the first one. It has the extensions that shall not
// disturb the others: the ones for the web, or the ones that the user moves here.
import { isCancellationError } from 'vs/base/common/errors.js';
import { Emitter } from 'vs/base/common/event.js';
import { URI } from 'vs/base/common/uri.js';
import { MainContext } from 'vs/workbench/api/common/extHost.protocol.js';
import { ExtensionHostMain } from 'vs/workbench/api/common/extensionHostMain.js';
import { AsyncLocalStorage } from 'node:async_hooks';
import { once } from 'node:events';
import { existsSync } from 'node:fs';
import { realpath } from 'node:fs/promises';
import { guardExit, inspected, silence } from '../development.mjs';
import { quietProxies } from '../network.mjs';
import { catchErrors } from '../extension-runtime.mjs';
import { indexModelVendors } from '../model-vendors.mjs';
import { identity } from '../machine-id.mjs';
import { hideNavigator } from '../navigator.mjs';
import { createProfiler } from '../profiler.mjs';
import { askBackups } from './backups.mjs';
import { createChannel } from './channel.mjs';
import { role } from './role.mjs';
import { followRules } from './shared.mjs';

export async function serve() {
  const stderr = process.stderr.write.bind(process.stderr);
  const exit = process.exit.bind(process);
  const log = text => stderr(String(text) + '\n');
  const saves = new AsyncLocalStorage();
  const channel = createChannel(process, { token: () => saves.getStore(), run: (save, action) => saves.run(save, action) });
  const { post } = channel;
  const received = new Emitter(), backups = askBackups(post);
  quietProxies();
  // Without the first host nobody needs this one.
  process.on('disconnect', () => exit());
  process.on('unhandledRejection', error => { if (!isCancellationError(error)) log(error?.stack || error); });

  // More may arrive before the extensions can take it.
  const early = [];
  let receive = items => early.push(items);
  process.on('message', items => receive(items));
  while (!early.length) await once(process, 'message');
  const { init: text, place, navigator } = early.shift();
  const init = JSON.parse(text);
  init.telemetryInfo = identity(init.telemetryInfo.dataDir, init.telemetryInfo.sessionId);
  role.web = place.web;
  if (!navigator) hideNavigator(log);
  indexModelVendors(init.extensions.allExtensions);
  const mine = new Set(init.extensions.myExtensions.map(({ value }) => value));
  silence(process.stdout);
  silence(process.stderr);
  guardExit(process, init.environment.extensionTestsLocationURI);
  const main = new ExtensionHostMain({ onMessage: received.event, send: packet => channel.packet(packet) }, init, {
    pid: process.pid,
    exit(code) {
      // Everything before this message has arrived when the callback runs.
      if (!process.connected) exit(code);
      channel.flush();
      process.send([], () => exit(code));
    },
    fsExists: async path => existsSync(path), fsRealpath: realpath,
  }, null);
  const rules = followRules(post, () => main._rpcProtocol.getProxy(MainContext.MainThreadMessageService));
  const handle = message => {
    if (message.type === 'terminate') main.terminate(message.reason);
    backups(message);
    rules(message);
  };
  // As in VS Code, an extension can react to one message before the next one comes.
  receive = items => { for (const item of items) setImmediate(() => channel.receive([item], received, handle)); };
  early.forEach(receive);
  process.on('uncaughtException', error => { if (error?.code !== 'EPIPE') log(error?.stack || error); });
  catchErrors(process, stack => post({ type: 'quiet', stack }));
  // Whoever looks at a line stops all others here.
  if (!inspected) createProfiler({
    extensions: init.extensions.allExtensions.filter(({ identifier }) => mine.has(identifier.value)), log,
    folder: URI.revive(init.logsLocation).fsPath, stuck: (id, took) => post({ type: 'stuck', id, took }),
    // The page of the workbench shows the profile of the first host.
    send(message) { if (message.type === 'hostStuck') post({ type: 'workbench', message }); },
  }).watch({ always: true, grace: 0 });
  return new Promise(() => {});
}
