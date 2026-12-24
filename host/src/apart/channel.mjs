// Two extension hosts talk with the packets of VS Code and a few messages of
// their own. All that one turn sends arrives together: a page has its content.
import { VSBuffer } from 'vs/base/common/buffer.js';

/** `chain` knows the save that a call belongs to. What the call leads to belongs to it as well. */
export function createChannel(target, chain) {
  let turn = [], held = false;
  const flush = () => {
    if (held || !turn.length) return;
    const items = turn;
    turn = [];
    if (target.connected) target.send(items, () => {});
  };
  return {
    post(item) { if (turn.push(item) === 1) setImmediate(flush); },
    packet({ buffer }) {
      const token = chain.token();
      this.post(token === undefined ? buffer : [token, buffer]);
    },
    /** Keeps everything back until the other side is ready. */
    hold(on) {
      held = on;
      flush();
    },
    flush,
    receive(items, packets, message) {
      for (const item of items) {
        if (item instanceof Uint8Array) packets.fire(VSBuffer.wrap(item));
        else if (Array.isArray(item)) chain.run(item[0], () => packets.fire(VSBuffer.wrap(item[1])));
        else message(item);
      }
    },
  };
}
