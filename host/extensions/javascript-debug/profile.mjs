// Performance profiles of a thread: how long each function runs, which ones
// take memory, or all that is in the memory. The files are those of Chrome's
// developer tools, with the places in the sources beside those in the program.
import { createWriteStream } from 'node:fs';
import { writeFile } from 'node:fs/promises';
import { join } from 'node:path';
import { finished } from 'node:stream/promises';

export const KINDS = { cpu: 'cpuprofile', heap: 'heapprofile', snapshot: 'heapsnapshot' };

/** A name for a new file. */
export function fileName(kind, date = new Date()) {
  const two = number => String(number).padStart(2, '0');
  const parts = [date.getFullYear(), date.getMonth() + 1, date.getDate(), date.getHours(), date.getMinutes(), date.getSeconds()];
  return `profile-${parts.map(two).join('-')}.${KINDS[kind]}`;
}

export class Profile {
  #timer; #ended;

  /** `points` are the numbers of the breakpoints that end it, and `duration` is in seconds. */
  constructor(target, { kind = 'cpu', file, points, duration }) {
    if (!Object.hasOwn(KINDS, kind)) throw new Error(`There are no profiles of the kind "${kind}".`);
    const { debug } = target;
    Object.assign(this, { target, debug, kind, points: new Set(points), duration });
    this.file = file ?? join(debug.config.__workspace ?? debug.config.cwd ?? '.', fileName(kind));
  }

  async start() {
    const { target, debug, kind, points, duration } = this, { channel } = target;
    if (kind === 'snapshot') return this.#ended = this.#snapshot();
    // Nothing stops the program meanwhile but what ends the profile.
    await debug.breakpoints.only(target, points);
    try {
      if (kind === 'cpu') {
        await channel.call('Profiler.enable');
        await channel.call('Profiler.start');
      } else {
        await channel.call('HeapProfiler.enable');
        await channel.call('HeapProfiler.startSampling');
      }
    } catch (error) {
      await debug.breakpoints.only(target);
      throw error;
    }
    if (duration) this.#timer = setTimeout(() => void this.stop(), duration * 1000);
    debug.event('profileStarted', { threadId: target.id, kind, file: this.file });
  }

  async #snapshot() {
    const { target: { channel, id }, debug } = this, out = createWriteStream(this.file);
    const written = finished(out);
    written.catch(() => {});
    debug.event('profileStarted', { threadId: id, kind: this.kind, file: this.file });
    const write = ({ chunk }) => out.write(chunk);
    channel.on('HeapProfiler.addHeapSnapshotChunk', write);
    try {
      await channel.call('HeapProfiler.enable');
      await channel.call('HeapProfiler.takeHeapSnapshot', { reportProgress: false });
      out.end();
      await written;
      this.#done();
    } catch (error) {
      out.destroy();
      this.#done(error);
      throw error;
    } finally {
      channel.off('HeapProfiler.addHeapSnapshotChunk', write);
      void channel.tell('HeapProfiler.disable');
    }
    return this.file;
  }

  /** Whether one of these breakpoints ends it. */
  endsAt(points) { return points.some(({ id }) => this.points.has(id)); }

  /** Writes the file. It is the same promise for everybody who asks. */
  stop() { return this.#ended ??= this.#stop(); }

  async #stop() {
    const { target, kind, file } = this, { channel, debug } = target;
    clearTimeout(this.#timer);
    try {
      const { profile } = await channel.call(kind === 'cpu' ? 'Profiler.stop' : 'HeapProfiler.stopSampling');
      void channel.tell(kind === 'cpu' ? 'Profiler.disable' : 'HeapProfiler.disable');
      await writeFile(file, JSON.stringify(await this.#place(profile)));
      this.#done();
    } catch (error) {
      this.#done(error);
      throw error;
    } finally {
      if (!channel.ended) await debug.breakpoints.only(target);
    }
    return file;
  }

  #done(error) {
    const { target, kind, file } = this;
    if (target.profile === this) target.profile = undefined;
    this.debug.event('profileEnded', { threadId: target.id, kind, file, ...error && { error: error.message } });
  }

  /** Adds the places in the files that the program was made of. */
  async #place(profile) {
    const { target } = this, { sources } = this.debug;
    const nodes = profile.nodes ?? [], places = new Map(), locations = [];
    for (const rest = profile.head ? [profile.head] : []; rest.length;) {
      const node = rest.pop();
      nodes.push(node);
      rest.push(...node.children);
    }
    for (const node of nodes) {
      const { callFrame } = node, key = [callFrame.functionName, callFrame.scriptId, callFrame.lineNumber, callFrame.columnNumber].join(':');
      if (!places.has(key)) {
        places.set(key, locations.length);
        const at = callFrame.lineNumber >= 0 ? await target.locate(callFrame).catch(() => {}) : undefined;
        locations.push({ callFrame, locations: at && !at.made ? [{ lineNumber: at.line, columnNumber: at.column, source: sources.describe(at.source) }] : [] });
      }
      node.locationId = places.get(key);
    }
    return { ...profile, $vscode: { rootPath: this.debug.config.__workspace, locations } };
  }
}
