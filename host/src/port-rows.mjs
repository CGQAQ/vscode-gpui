// `ports/item/…`: what extensions add to a row of the Ports view. A command
// gets the row as VS Code describes it.
import { URI } from 'vs/base/common/uri.js';
import { say } from './words.mjs';

// A resolver can forward ports that belong to its computer.
const isCloseable = item => item.tunnel?.closeable !== false;
const about = item => ({
  tunnelType: 'Forwarded', remoteHost: item.remote.host, remotePort: item.remote.port,
  source: item.tunnel?.source ?? (item.requester ? { source: 2 /* TunnelSource.Extension */, description: item.requester }
    : { source: 0 /* TunnelSource.User */, description: say('User Forwarded') }),
  hasRunningProcess: !!item.tunnel?.hasRunningProcess, runningProcess: item.tunnel?.runningProcess, pid: item.tunnel?.pid, protocol: item.dto.protocol, localUri: URI.parse(item.dto.protocol + '://' + item.dto.localAddress),
  localAddress: item.dto.localAddress, localPort: Number(item.dto.localAddress.split(':').pop()),
  closeable: isCloseable(item), name: item.label, _privacy: 'private',
});
const view = '~remote.forwardedPorts';
const scope = item => item ? {
  view, tunnelType: 'Forwarded', tunnelCloseable: isCloseable(item), portChangable: true, tunnelPrivacy: 'private', tunnelProtocol: item.dto.protocol,
} : { view, tunnelType: 'Add', tunnelCloseable: false, portChangable: false };

export function portRows(places, find) {
  const add = name => places.add(name, ({ key }) => {
    const item = key && find(key);
    // The last row has no port.
    return item || !key ? { values: scope(item), args: item ? [about(item)] : [] } : undefined;
  });
  add('ports/item/context').fix([{}]);
  const inline = ['ports/item/port/inline', 'ports/item/origin/inline'].map(add);
  return {
    /** The numbers of the menus for the buttons in the columns Port and Origin. */
    numbers(item) {
      const numbers = inline.map(place => place.number(scope(item)));
      return numbers.some(number => number != null) ? numbers : undefined;
    },
    flush() { for (const place of inline) place.flush(); },
  };
}
