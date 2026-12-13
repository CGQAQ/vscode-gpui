// Code - OSS exposes this only through the environmentPower proposal. Keep
// assertion IDs local to the host so an unanswered start can also be released.
const thermal = new Set(['unknown', 'nominal', 'fair', 'serious', 'critical']);
const idle = new Set(['unknown', 'active', 'idle', 'locked']);
const modes = new Set(['prevent-app-suspension', 'prevent-display-sleep']);

export function createPower({ ext, send, request, enabled }) {
  const api = ext.ExtHostPower;
  const blockers = new Set();
  let nextId = 0, closed = false;

  async function query(op, args = {}) {
    if (!enabled || closed) return;
    const reply = await request({ type: 'power', op, ...args });
    if (!closed && reply.ok) return reply.value;
  }
  function release(id) {
    send({ type: 'power', op: 'stop', id });
  }
  const service = {
    async $getSystemIdleState(threshold) {
      if (!Number.isSafeInteger(threshold) || threshold < 1 || threshold > 0x7fffffff) {
        throw new RangeError('Expected a positive idle threshold in seconds');
      }
      const state = await query('idleState', { threshold });
      return idle.has(state) ? state : 'unknown';
    },
    async $getSystemIdleTime() {
      const seconds = await query('idleTime');
      return Number.isSafeInteger(seconds) && seconds >= 0 ? seconds : 0;
    },
    async $getCurrentThermalState() {
      const state = await query('thermal');
      return thermal.has(state) ? state : 'unknown';
    },
    async $isOnBatteryPower() { return await query('battery') === true; },
    async $startPowerSaveBlocker(mode) {
      if (!modes.has(mode)) throw new TypeError('Unknown power save blocker type');
      if (!enabled || closed || blockers.size >= 128 || nextId >= 0xffffffff) return -1;
      const id = ++nextId;
      blockers.add(id);
      let started = false;
      try {
        started = await query('start', { id, mode }) === true && blockers.has(id);
        return started ? id : -1;
      } finally {
        if (!started && blockers.delete(id)) release(id);
      }
    },
    async $stopPowerSaveBlocker(id) {
      if (!blockers.delete(id)) return false;
      return await query('stop', { id }) === true;
    },
    async $isPowerSaveBlockerStarted(id) {
      return blockers.has(id) && await query('isStarted', { id }) === true && blockers.has(id);
    },
  };

  return {
    service,
    start() { if (enabled && !closed) send({ type: 'power', op: 'watch' }); },
    changed({ event, value }) {
      if (!enabled || closed) return;
      switch (event) {
        case 'suspend': return api.$onDidSuspend();
        case 'resume': return api.$onDidResume();
        case 'shutdown': return api.$onWillShutdown();
        case 'lock': return api.$onDidLockScreen();
        case 'unlock': return api.$onDidUnlockScreen();
        case 'battery': if (typeof value === 'boolean') return api.$onDidChangeOnBatteryPower(value); break;
        case 'thermal': if (thermal.has(value)) return api.$onDidChangeThermalState(value); break;
        case 'speed': if (Number.isInteger(value) && value >= 0 && value <= 100) return api.$onDidChangeSpeedLimit(value); break;
      }
    },
    shutdown() {
      closed = true;
      for (const id of blockers) release(id);
      blockers.clear();
    },
  };
}
