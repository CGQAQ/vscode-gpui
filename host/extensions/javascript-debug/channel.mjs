// The way to the inspector of a running program. It speaks the protocol of
// Chrome's developer tools: numbered calls in one direction, answers and events
// in the other.
import { randomBytes } from 'node:crypto';
import { EventEmitter } from 'node:events';
import { connect as dial } from 'node:net';

// Sources of programs arrive in one message.
const LONGEST = 512 * 1024 * 1024;

/** A WebSocket without encryption, which is all that inspectors have. */
class Socket extends EventEmitter {
  #stream; #left; #more = []; #need = 0; #parts = []; #ended = false;

  constructor(stream, head) {
    super();
    this.#stream = stream;
    this.#left = head;
    stream.setNoDelay(true);
    stream.on('data', data => {
      // A long message comes in many pieces. They are put together once.
      this.#more.push(data);
      this.#need -= data.length;
      if (this.#need > 0) return;
      this.#left = Buffer.concat([this.#left, ...this.#more]);
      this.#more = [];
      this.#read();
    });
    stream.resume();
    stream.on('error', () => this.close());
    stream.on('close', () => this.close());
    setImmediate(() => this.#read());
  }

  #read() {
    for (;;) {
      const data = this.#left;
      if (this.#ended || data.length < 2) return;
      let at = 2, length = data[1] & 127;
      if (length === 126) {
        if (data.length < 4) return;
        length = data.readUInt16BE(2);
        at = 4;
      } else if (length === 127) {
        if (data.length < 10) return;
        length = Number(data.readBigUInt64BE(2));
        at = 10;
      }
      if (length > LONGEST) return this.close();
      if (data.length < at + length) {
        this.#need = at + length - data.length;
        return;
      }
      const kind = data[0] & 15, body = data.subarray(at, at + length);
      this.#left = data.subarray(at + length);
      if (kind === 8) return this.close();
      if (kind === 9) this.#write(10, body);
      if (kind > 2) continue;
      this.#parts.push(body);
      if (!(data[0] & 128)) continue;
      const text = Buffer.concat(this.#parts).toString();
      this.#parts = [];
      this.emit('message', text);
    }
  }

  #write(kind, body) {
    const { length } = body, mask = randomBytes(4);
    const head = Buffer.alloc(length < 126 ? 2 : length < 65536 ? 4 : 10);
    head[0] = 128 | kind;
    head[1] = 128 | (length < 126 ? length : length < 65536 ? 126 : 127);
    if (head.length === 4) head.writeUInt16BE(length, 2);
    if (head.length === 10) head.writeBigUInt64BE(BigInt(length), 2);
    const hidden = Buffer.allocUnsafe(length);
    for (let i = 0; i < length; i++) hidden[i] = body[i] ^ mask[i & 3];
    this.#stream.write(Buffer.concat([head, mask, hidden]));
  }

  send(text) {
    if (!this.#ended) this.#write(1, Buffer.from(text));
  }

  close() {
    if (this.#ended) return;
    this.#ended = true;
    this.#stream.destroy();
    this.emit('close');
  }
}

/**
 * Asks an inspector for something. The module for HTTP would take the way
 * through a proxy that the user has for the internet.
 */
function ask({ hostname, port, pathname, search }, headers, timeout) {
  return new Promise((resolve, reject) => {
    const stream = dial({ host: hostname.replace(/^\[|\]$/g, ''), port: Number(port) || 80 });
    let head = Buffer.alloc(0);
    const read = data => {
      head = Buffer.concat([head, data]);
      const end = head.indexOf('\r\n\r\n');
      if (end < 0) return;
      stream.off('data', read);
      stream.pause();
      stream.setTimeout(0);
      const [first, ...lines] = head.toString('latin1', 0, end).split('\r\n');
      const names = new Map(lines.map(line => [line.slice(0, line.indexOf(':')).toLowerCase(), line.slice(line.indexOf(':') + 1).trim()]));
      resolve({ stream, status: Number(first.split(' ')[1]), length: Number(names.get('content-length')), rest: head.subarray(end + 4) });
    };
    stream.on('data', read);
    stream.on('error', reject);
    stream.on('close', () => reject(new Error('The inspector has closed the connection.')));
    stream.setTimeout(timeout, () => stream.destroy(new Error('The inspector did not answer.')));
    const all = { Host: hostname + (port && ':' + port), ...headers };
    stream.write([`GET ${pathname}${search} HTTP/1.1`, ...Object.entries(all).map(row => row.join(': ')), '', ''].join('\r\n'));
  });
}

async function openSocket(address, timeout) {
  const { stream, status, rest } = await ask(new URL(address), {
    Connection: 'Upgrade', Upgrade: 'websocket', 'Sec-WebSocket-Version': 13, 'Sec-WebSocket-Key': randomBytes(16).toString('base64'),
  }, timeout);
  if (status === 101) return new Socket(stream, rest);
  stream.destroy();
  throw new Error(`The inspector answered with ${status}.`);
}

/** Calls to one thread of a program. Its events have the names of the protocol. */
export class Channel extends EventEmitter {
  #send; #last = 0; #waiting = new Map(); #more;
  ended = false;

  /** `more` belongs to every message, such as the name of a thread that shares its connection. */
  constructor(send, more) {
    super();
    this.setMaxListeners(0);
    this.#send = send;
    this.#more = more;
  }

  call(method, params = {}) {
    if (this.ended) return Promise.reject(new Error('The program has ended.'));
    const id = ++this.#last;
    return new Promise((resolve, reject) => {
      this.#waiting.set(id, { resolve, reject });
      this.#send(JSON.stringify({ id, method, params, ...this.#more }));
    });
  }

  /** A call whose answer nobody needs. Old programs don't know every call. */
  tell(method, params) {
    return this.call(method, params).catch(() => undefined);
  }

  receive(message) {
    const { id, method, params, result, error } = typeof message === 'string' ? JSON.parse(message) : message;
    if (id === undefined) return this.emit(method, params ?? {});
    const waiting = this.#waiting.get(id);
    this.#waiting.delete(id);
    if (error) waiting?.reject(new Error(error.data ? `${error.message}: ${error.data}` : error.message));
    else waiting?.resolve(result);
  }

  end() {
    if (this.ended) return;
    this.ended = true;
    for (const { reject } of this.#waiting.values()) reject(new Error('The program has ended.'));
    this.#waiting.clear();
    this.emit('end');
  }
}

/** The connection to a browser. All its pages and workers share it. */
export class Shared {
  #send; #threads = new Map();

  constructor(send) {
    this.#send = send;
    /** The browser itself. */
    this.root = new Channel(send);
    this.root.on('end', () => { for (const thread of [...this.#threads.values()]) thread.end(); });
  }

  /** A thread that the browser has told of. */
  thread(sessionId) {
    const thread = new Channel(this.#send, { sessionId });
    this.#threads.set(sessionId, thread);
    thread.on('end', () => this.#threads.delete(sessionId));
    return thread;
  }

  find(sessionId) { return this.#threads.get(sessionId); }

  receive(text) {
    const message = typeof text === 'string' ? JSON.parse(text) : text;
    (message.sessionId ? this.#threads.get(message.sessionId) : this.root)?.receive(message);
  }

  end() { this.root.end(); }
}

/** Connects to the address of an inspector, `ws://…`. */
export async function connect(address, timeout = 10000) {
  const socket = await openSocket(address, timeout);
  const channel = new Channel(text => socket.send(text));
  socket.on('message', text => channel.receive(text));
  socket.on('close', () => channel.end());
  channel.close = () => socket.close();
  return channel;
}

async function json(url, timeout, host) {
  const { stream, length, rest } = await ask(new URL(url), { Connection: 'close', ...host && { Host: host } }, timeout);
  const parts = [rest];
  let size = rest.length;
  stream.setTimeout(timeout, () => stream.destroy());
  try {
    if (!(size >= length)) {
      for await (const data of stream) {
        parts.push(data);
        size += data.length;
        if (size >= length) break;
      }
    }
    return JSON.parse(Buffer.concat(parts).toString());
  } finally {
    stream.destroy();
  }
}

/** Connects to a browser that listens at a port. */
export async function connectBrowser(host, port, { timeout = 2000, header } = {}) {
  const place = host.includes(':') ? `[${host}]` : host;
  const { webSocketDebuggerUrl } = await json(`http://${place}:${port}/json/version`, timeout, header);
  if (!webSocketDebuggerUrl) throw new Error('No browser is there.');
  // Behind a forwarded port, the browser names an address of its own.
  const url = new URL(webSocketDebuggerUrl);
  url.hostname = place;
  url.port = String(port);
  const socket = await openSocket(url.href, timeout), shared = new Shared(text => socket.send(text));
  socket.on('message', text => shared.receive(text));
  socket.on('close', () => shared.end());
  shared.close = () => socket.close();
  return shared;
}

/** The addresses of all programs that an inspector at a port knows. */
export async function listen(host, port, { timeout = 2000, header } = {}) {
  const place = host.includes(':') ? `[${host}]` : host;
  const list = await json(`http://${place}:${port}/json/list`, timeout, header);
  return list.filter(row => row.webSocketDebuggerUrl).map(row => {
    // Behind a forwarded port, the program names an address of its own.
    const url = new URL(row.webSocketDebuggerUrl);
    url.hostname = place;
    url.port = String(port);
    return { ...row, address: url.href };
  });
}
