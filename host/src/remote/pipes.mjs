// Some extensions carry the bytes to the other computer themselves. The process
// that speaks with its server reaches them through a pipe of this computer.
import { randomUUID } from 'node:crypto';
import { mkdtempSync, rmSync } from 'node:fs';
import { createServer } from 'node:net';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { VSBuffer } from 'vs/base/common/buffer.js';

function place() {
  if (process.platform === 'win32') return `\\\\.\\pipe\\code-gpui-${randomUUID()}`;
  // Nobody else can look into this folder.
  const dir = mkdtempSync(join(tmpdir(), 'code-gpui-'));
  process.once('exit', () => rmSync(dir, { recursive: true, force: true }));
  return join(dir, 'link');
}

/** `sockets` are those of the extension, as VS Code numbers them. */
export function createPipes({ sockets, log }) {
  const open = new Map(), early = new Map(), gone = new Set();
  let factory, listening;

  async function carry(socket) {
    socket.pause();
    socket.on('error', () => socket.destroy());
    let id;
    try {
      id = await sockets().$openRemoteSocket(factory);
    } catch (error) {
      log(`The extension could not open a connection. ${error?.message ?? error}`);
      return void socket.destroy();
    }
    const end = () => {
      gone.add(id);
      if (open.delete(id)) sockets().$remoteSocketEnd(id);
    };
    open.set(id, socket);
    socket.on('data', async bytes => {
      socket.pause();
      sockets().$remoteSocketWrite(id, VSBuffer.wrap(bytes));
      // A slow connection holds the process back.
      await Promise.resolve(sockets().$remoteSocketDrain(id)).catch(() => {});
      socket.resume();
    });
    socket.once('close', end);
    for (const act of early.get(id) ?? []) act(socket);
    early.delete(id);
    if (socket.destroyed) end();
    else socket.resume();
  }

  // The first bytes can come before anybody knows the number of the socket.
  function on(id, act) {
    const socket = open.get(id);
    if (socket) act(socket);
    else if (listening && !gone.has(id)) early.set(id, [...early.get(id) ?? [], act]);
    return listening !== undefined;
  }

  return {
    /** The name of a pipe that leads to what this factory opens. */
    serve(id) {
      // It is a new one each time, with the number of the attempt. VS Code
      // forgets the connections of the last one and tells nobody.
      for (const socket of open.values()) socket.destroy();
      factory = id;
      return listening ??= new Promise((resolve, reject) => {
        const path = place(), server = createServer(carry);
        server.once('error', reject).listen(path, () => resolve(path)).unref();
      });
    },
    data: (id, bytes) => on(id, socket => socket.write(bytes)),
    end: id => on(id, socket => { open.delete(id); gone.add(id); socket.end(); }),
  };
}
