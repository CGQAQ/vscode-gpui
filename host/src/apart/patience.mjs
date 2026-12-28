import { inspected } from '../development.mjs';

// How long others wait for a host that starts, or stands still.
const START = 30000, STILL = 10000;

/** Nobody waits for ever. Before the first word of a host it may still be about to start. */
export function createPatience(rpc, { name, log }) {
  let heard = false, still = Promise.withResolvers(), timer;
  rpc.onDidChangeResponsiveState(state => {
    clearTimeout(timer);
    if (inspected) return;
    if (state) timer = setTimeout(still.resolve, heard ? STILL : START).unref();
    else still = Promise.withResolvers();
    if (heard) log(name + (state ? ' is unresponsive.' : ' is responsive.'));
  });
  return {
    heard() { heard = true; },
    /** Whether the host has said anything yet. */
    begun: () => heard,
    /** Waits for an answer, but not for a host that stands still or has ended. */
    wait: call => Promise.race([call, still.promise]),
    end() {
      clearTimeout(timer);
      still.resolve();
    },
  };
}
