exports.activate = function activate(context) {
  const { env, window, commands } = require('vscode');
  const power = env.power;
  const seen = [], blockers = new Map();
  const report = value => window.showInformationMessage(JSON.stringify(value));
  const register = (id, fn) => context.subscriptions.push(commands.registerCommand('demo.' + id, fn));
  for (const name of ['onDidSuspend', 'onDidResume', 'onDidChangeOnBatteryPower',
    'onDidChangeThermalState', 'onDidChangeSpeedLimit', 'onWillShutdown', 'onDidLockScreen', 'onDidUnlockScreen']) {
    context.subscriptions.push(power[name](value => seen.push([name, value])));
  }
  register('state', async () => report(await Promise.all([
    power.getSystemIdleState(10), power.getSystemIdleTime(), power.isOnBatteryPower(), power.getCurrentThermalState(),
  ])));
  register('start', async mode => {
    const blocker = await power.startPowerSaveBlocker(mode);
    context.subscriptions.push(blocker);
    blockers.set(blocker.id, blocker);
    report([blocker.id, blocker.isStarted]);
  });
  register('stop', id => {
    const blocker = blockers.get(id);
    blocker.dispose();
    blocker.dispose();
    report(blocker.isStarted);
  });
  register('events', () => report(seen));
};
