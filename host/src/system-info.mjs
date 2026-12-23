import os from 'node:os';

const size = bytes => (bytes / 2 ** 30).toFixed(2) + 'GB';

/** What a report says about this computer. Nothing here names its user. */
export function systemInfo(api) {
  const cpus = os.cpus();
  return {
    type: 'systemInfo', api, os: `${os.type()} ${os.arch()} ${os.release()}`,
    cpus: cpus.length ? `${cpus[0].model.trim()} (${cpus.length} x ${cpus[0].speed})` : undefined,
    // Windows has no such number.
    load: process.platform === 'win32' ? undefined : os.loadavg().map(value => Math.round(value)).join(', '),
    memory: `${size(os.totalmem())} (${size(os.freemem())} free)`,
  };
}
