// `terminal/context` and `terminal/title/context`: a command gets the terminal
// under the pointer, and all chosen ones.
import { MarshalledId } from 'vs/base/common/marshallingIds.js';

/** `number` gives the number by which extensions know a terminal of the window. */
export function terminalRows(places, number) {
  const name = id => ({ $mid: MarshalledId.TerminalContext, instanceId: id });
  for (const place of ['terminal/context', 'terminal/title/context']) {
    places.add(place, ({ terminals = [], known }) => {
      const ids = terminals.map(number).filter(id => id !== undefined);
      return ids.length ? { values: known ?? {}, args: [name(ids[0]), ids.map(name)] } : undefined;
    }).fix([{}]);
  }
}
