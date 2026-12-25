// Only launched with the test-only RPC preload. These are the individual
// calls that the pinned local host normally batches, bypasses or sends remotely.
exports.activate = function (context) {
  const vscode = require('vscode');
  const { power, testing, auth, tunnels, bytes } = globalThis.protocolFixture;
  const operations = {
    async blocker() {
      const id = await power.$startPowerSaveBlocker('prevent-app-suspension');
      const active = await power.$isPowerSaveBlockerStarted(id);
      await power.$stopPowerSaveBlocker(id);
      return [active, await power.$isPowerSaveBlockerStarted(id)];
    },
    async account() {
      const changed = new vscode.EventEmitter();
      const removed = [];
      const registration = vscode.authentication.registerAuthenticationProvider('local-test', 'Local test', {
        onDidChangeSessions: changed.event,
        getSessions() {
          return removed.length ? [] : [{ id: 'fixture-id', account: { id: '1', label: 'Sample' },
            scopes: [], accessToken: 'fixture' }];
        },
        createSession() { throw Error('Unexpected sign-in'); },
        removeSession(id) { removed.push(id); },
      });
      try {
        // The API queues provider registration before returning the disposable.
        await new Promise(resolve => setImmediate(resolve));
        const count = async () => (await vscode.authentication.getAccounts('local-test')).length;
        const before = await count();
        await auth.$removeSession('local-test', 'fixture-id');
        return [before, removed, await count()];
      } finally {
        registration.dispose();
        changed.dispose();
      }
    },
    async run() {
      const controllerId = 'protocol-suite', id = 'protocol-run', task = 'fixture-task';
      const testId = controllerId + '\0sample';
      const item = (extId, label) => ({ extId, label, tags: [], busy: false, range: null });
      await testing.$registerTestController(controllerId, 'Suite', 0);
      // The first number says that a test is new, the second that it has no more tests to look for.
      await testing.$publishDiff(controllerId, [item(controllerId, 'Suite'), item(testId, 'Sample')]
        .map(item => ({ op: 0, item: { controllerId, expand: 0, item } })));
      await testing.$startedExtensionTestRun({ controllerId, id, include: [controllerId],
        exclude: [], continuous: false, persist: true });
      await testing.$startedTestRunTask(id, { id: task, name: 'Task', running: true, ctrlId: controllerId });
      await testing.$addTestsToRun(controllerId, id, [item(controllerId, 'Suite'), item(testId, 'Sample')]);
      await testing.$appendOutputToRun(id, task, bytes('Output from test\n'), undefined, testId);
      await testing.$appendTestMessagesInRun(id, task, testId, [
        { type: 0, message: 'Mismatch', expected: 'abc', actual: 'def' },
      ]);
      await testing.$updateTestStateInRun(id, task, testId, 4, 42);
      await testing.$finishedTestRunTask(id, task);
      await testing.$finishedExtensionTestRun(id);
      return 'finished';
    },
    async ports(source) {
      const owner = context.extension.id;
      const before = await tunnels.$hasTunnelProvider();
      await tunnels.$setTunnelProvider({ owner, privacyOptions: [{ id: 'private' }] }, true);
      const registered = await tunnels.$hasTunnelProvider();
      await tunnels.$setTunnelProvider(undefined, false);
      await tunnels.$setRemoteTunnelService(555);
      await tunnels.$setCandidateFilter();
      await tunnels.$setCandidatePortSource(source);
      await tunnels.$onFoundNewCandidates([
        { host: '127.0.0.1', port: 3100, pid: 555 },
        { host: 'localhost', port: 8200, pid: 666 },
        { host: 'example.invalid', port: 4444, pid: 777 },
      ]);
      return [before, registered, await tunnels.$hasTunnelProvider()];
    },
  };
  context.subscriptions.push(vscode.commands.registerCommand('fixture.protocol', async (op, arg) =>
    vscode.window.showInformationMessage(JSON.stringify(await operations[op](arg)))));
};
