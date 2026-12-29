// What the output of a task says about files. The classes of Code - OSS decide
// what fits and when old problems go. Here, their expressions get a limit of
// time, and a file that is only named in part is found in the workspace.
import { createHash } from 'node:crypto';
import { stripVTControlCharacters } from 'node:util';
import { Script } from 'node:vm';
import { Emitter, Event } from 'vs/base/common/event.js';
import { URI } from 'vs/base/common/uri.js';
import { isUUID } from 'vs/base/common/uuid.js';
import { MarkerSeverity } from 'vs/platform/markers/common/markers.js';
import { FileLocationKind } from 'vs/workbench/contrib/tasks/common/problemMatcher.js';
import { StartStopProblemCollector, WatchingProblemCollector } from 'vs/workbench/contrib/tasks/common/problemCollectors.js';
import { fileUri, keyOf } from '../texts.mjs';
import { say } from '../words.mjs';
import { firstFolder, namedFolder } from '../workspace.mjs';
import { taskFolder } from './configuration.mjs';
import { allMatchers, namedMatcher, note, registerMatchers, taskIssues, taskMatchers } from './matchers.mjs';
import { problemSearch } from './problem-search.mjs';
import { running, waiting } from './states.mjs';

// Of one run or round.
const MOST = 10000, LONGEST = 4096;
const list = value => value == null ? [] : Array.isArray(value) ? value : [value];

// A short line can still trigger exponential backtracking. Only static code
// is run, with one wall-clock budget per batch, never per output line.
const evaluate = new Script('patterns.map(pattern => lines.map(line => line == null ? null : pattern.exec(line)))');

/** The expressions of some matchers, which answer for lines that were read before. */
function expressions(matchers) {
  const patterns = [], known = new Map();
  function stand(owner) {
    const { regexp } = owner, index = patterns.push(regexp) - 1;
    return { ...owner, regexp: { source: regexp.source, exec: line => (known.get(line) ?? again(line))?.[index] ?? null } };
  }
  const own = matchers.map(({ pattern, watching, ...matcher }) => ({
    ...matcher, pattern: Array.isArray(pattern) ? pattern.map(stand) : stand(pattern),
    watching: watching && { ...watching, beginsPattern: stand(watching.beginsPattern), endsPattern: stand(watching.endsPattern) },
  }));
  const longest = Math.max(...matchers.map(({ pattern }) => list(pattern).length));
  // Bound the results of one batch even with many patterns.
  const size = Math.max(1, Math.min(512, Math.floor(8192 / patterns.length)));
  /** Reads some lines. A pattern of several lines can still ask for those before them. */
  function read(lines) {
    const recent = [...known].slice(-longest);
    known.clear();
    for (const [line, found] of recent) known.set(line, found);
    // The clock runs on while other programs keep the computer busy, so
    // a batch that seems slow gets a second, longer attempt.
    const texts = [...new Set(lines)];
    for (const timeout of [25, 250]) {
      let found;
      try { found = evaluate.runInNewContext({ patterns, lines: texts.map(line => line.length > LONGEST ? null : line) }, { timeout }); }
      catch { continue; }
      for (const [index, line] of texts.entries()) {
        known.delete(line);
        known.set(line, found.map(row => row[index]));
      }
      return true;
    }
    return false;
  }
  // The collector reads the lines of a round again once a file is closed.
  function again(line) {
    const lines = result.earlier(), at = lines.indexOf(line);
    read(at < 0 ? [line] : lines.slice(at, at + size));
    return known.get(line);
  }
  const result = { matchers: own, size, read, earlier: () => [] };
  return result;
}

/** A marker with numbers that make sense, like those of the marker service. */
function toMarker(marker) {
  const { startLineNumber: line, startColumn: column, endLineNumber, endColumn } = marker;
  const startLineNumber = line > 0 ? line : 1, startColumn = column > 0 ? column : 1;
  return { ...marker, startLineNumber, startColumn, endLineNumber: endLineNumber >= startLineNumber ? endLineNumber : startLineNumber,
    endColumn: endColumn > 0 ? endColumn : startColumn };
}

export function createProblemMatchers({ workspace, extensions, diagnostics, isOpen, warn, computer, files: all }) {
  const files = {
    stat: async uri => ({ isFile: await all.isFile(uri) }),
    // Search is done here, with one index for all problems.
    getProvider() {},
  };
  const uriProvider = computer.far || computer.provided ? path => computer.uri(path) : undefined;
  const resolve = (...parts) => computer.paths.resolve(...parts);
  const reportStatus = extensions.some(e => e.enabledApiProposals?.includes('taskProblemMatcherStatus'));
  const closed = new Emitter();
  registerMatchers(extensions, warn);

  /** Where the names in the output begin. */
  function locate(matcher, root, cwd, fill) {
    const substitute = value => fill(value.replaceAll('${cwd}', () => cwd)
      .replace(/\$\{(?:workspaceFolder|workspaceRoot)(?::([^}]+))?}/g, (_, name) => name ? namedFolder(workspace, name, computer.path) : root));
    const { filePrefix, fileLocation } = matcher;
    if (fileLocation !== FileLocationKind.Search) return { ...matcher, uriProvider, filePrefix: filePrefix && resolve(root, substitute(filePrefix)) };
    return { ...matcher, uriProvider, search: problemSearch(filePrefix, root, workspace, substitute, warn, computer, all), root };
  }

  function make(task, cwd, fill = value => value) {
    const root = computer.path(taskFolder(task, workspace)?.uri ?? firstFolder(workspace));
    const matchers = [];
    for (const [index, item] of (task[taskMatchers] ?? task.problemMatchers ?? []).entries()) {
      try {
        const matcher = locate(typeof item === 'string' ? namedMatcher(item) : item, root, cwd, fill);
        // The parser invents an owner each time. The next run has to find the problems of this one.
        if (isUUID(matcher.owner)) matcher.owner = createHash('sha256').update([root, task.name, index].join('\n')).digest('hex');
        matchers.push(matcher);
      } catch (error) { warn(error); }
    }
    const monitors = task.isBackground ? matchers.flatMap(matcher => matcher.watching ?? []) : [];
    if (task.isBackground && matchers.length && !monitors.length) {
      warn(new Error(say`Task ${task.name} is a background task but uses a problem matcher without a background pattern`));
    }
    return {
      watching: !!monitors.length, active: monitors.some(monitor => monitor.activeOnStart),
      looks: matchers.length > 0,
      start(watch, cancelled, notify, tell) {
        if (matchers.length) return collect(matchers, task.isBackground, watch, cancelled, reportStatus ? notify : undefined, tell);
      },
    };
  }

  function collect(matchers, isBackground, watch, cancelled, notify, tell) {
    const texts = expressions(matchers);
    // Old problems of a file stay until there are new ones or the task ends.
    const changes = new Map(), place = (owner, uri) => owner + '\n' + uri;
    const store = {
      onMarkerChanged: diagnostics.onDidChange,
      read: ({ owner, resource }) => [...diagnostics.read(owner, resource).filter(marker => !changes.has(place(marker.owner, marker.resource))),
        ...[...changes.values()].filter(change => (owner ?? change[0]) === change[0] && (!resource || resource.toString() === change[1].toString()))
          .flatMap(([owner, resource, markers]) => markers.map(marker => ({ ...marker, owner, resource })))],
      changeOne: (owner, resource, markers) => changes.set(place(owner, resource), [owner, resource, markers.map(toMarker)]),
      // What was found in this round is no old problem.
      remove(owner, resources) {
        for (const uri of resources) if (!collector.markers.get(owner)?.has(uri.toString())) this.changeOne(owner, uri, []);
      },
    };
    function publish() {
      const owners = new Map();
      for (const [owner, resource, markers] of changes.values()) owners.set(owner, [...owners.get(owner) ?? [], [resource, markers]]);
      changes.clear();
      for (const [owner, entries] of owners) diagnostics.$changeMany(owner, entries);
    }
    const models = { onModelAdded: Event.None, onModelRemoved: closed.event, getModels: () => [] };
    const Collector = isBackground ? WatchingProblemCollector : StartStopProblemCollector;
    const collector = isBackground ? new Collector(texts.matchers, store, models, files) : new Collector(texts.matchers, store, models, undefined, files);
    const record = collector.recordMarker;
    collector.recordMarker = (marker, ...rest) => {
      if (marker.severity >= MarkerSeverity.Error) wrong++;
      if (collector.numberOfMatches <= MOST) record.call(collector, marker, ...rest);
    };
    if (isBackground) texts.earlier = () => collector.lines;
    collector.openModels = new Proxy({}, { get: (_, uri) => isOpen(keyOf(URI.parse(uri))) });
    let disabled = false, rounds = 0, settle, wrong = 0;
    const errors = () => collector.maxMarkerSeverity >= MarkerSeverity.Error ? Math.max(1, wrong) : 0;
    const seen = () => ({ found: collector.numberOfMatches, worst: collector.maxMarkerSeverity ?? 0 });

    // Keep streams, watch boundaries and pre-launch gates in order while
    // directories are read.
    const searches = new Map();
    for (const matcher of Object.values(collector.matchers).flat()) {
      const { search, root } = matcher.matcher;
      if (!search) continue;
      matcher.getResource = async file => computer.uri(await search.find(file, searches, () => disabled || cancelled()) ?? resolve(root, file));
    }
    collector.onDidStateChange(({ kind }) => {
      const wasIdle = !rounds;
      rounds = Math.max(0, rounds + (kind === 'backgroundProcessingBegins' ? 1 : -1));
      if (rounds && wasIdle) {
        for (const { search } of matchers) search?.reset();
        wrong = 0;
        notify?.();
        if (isBackground) {
          watch?.busy();
          tell?.(running);
        }
      } else if (!rounds && !wasIdle) {
        // The collector takes the old problems away after it has said this.
        const result = seen(), failed = errors();
        settle = () => {
          publish();
          notify?.(!!failed);
          tell?.(waiting(result), result.found, failed);
          watch?.ready(failed);
        };
      }
    });
    function settled() {
      const last = settle;
      settle = undefined;
      last?.();
    }
    collector.aboutToStart?.();
    // The collector itself reads the lines of a round again after a file was closed.
    let later;
    const readLine = collector.processLineInternal.bind(collector);
    collector.processLineInternal = async (...args) => {
      await readLine(...args);
      settled();
      later ??= setTimeout(() => {
        later = undefined;
        collector.reportMarkers();
        publish();
      }, 100);
    };

    let timer, work = Promise.resolve(), lines = [], waits = 0;
    // Complete lines follow arrival order, including diagnostics on stderr
    // before a readiness marker on stdout. Partial lines stay stream-local.
    const pending = ['', ''], endedCR = [false, false];
    function disable(message) {
      disabled = true;
      warn(new Error(message));
      watch?.failure(message);
    }
    async function read(batch) {
      for (let at = 0; at < batch.length && !disabled; at += texts.size) {
        const some = batch.slice(at, at + texts.size);
        if (!texts.read(some)) return disable('Task problem matcher exceeded its time budget and was disabled for this run');
        for (const line of some) {
          await readLine(line);
          settled();
        }
        searches.clear();
      }
    }
    function flush() {
      clearTimeout(timer);
      timer = undefined;
      const batch = lines, size = batch.reduce((sum, line) => sum + 64 + line.length, 0);
      if (disabled || !batch.length) return;
      lines = [];
      waits += size;
      if (waits > 64 * 1024 * 1024) return disable('Too much output for the problem matchers of a task');
      work = work.then(async () => {
        waits -= size;
        if (disabled) return;
        await read(batch);
        // The file at hand does not wait for the next one.
        collector.reportMarkers();
        publish();
      }).catch(error => disable(error.message));
    }
    return {
      worst: () => seen().worst,
      count: () => seen().found,
      append(chunk, stream) {
        if (disabled) return;
        if (endedCR[stream] && chunk.startsWith('\n')) chunk = chunk.slice(1);
        endedCR[stream] = chunk.endsWith('\r');
        const parts = (pending[stream] + chunk).split(/\r\n?|\n/);
        pending[stream] = parts.pop().slice(0, LONGEST + 1);
        for (const line of parts) lines.push(stripVTControlCharacters(line.slice(0, LONGEST + 1)));
        if (parts.length) timer ??= setTimeout(flush, 100);
      },
      async finish() {
        clearTimeout(later);
        for (const line of pending) if (line) lines.push(stripVTControlCharacters(line));
        flush();
        await work;
        const failed = errors();
        await collector.done();
        settled();
        publish();
        if (!isBackground) notify?.(!!failed);
        collector.dispose();
        return failed || Number(disabled && matchers.some(matcher => matcher.search));
      },
    };
  }

  make.showIssues = task => {
    const issues = new Set(task[taskIssues]);
    for (const issue of issues) warn(note(issue));
    if (issues.size) warn(new Error(say`There are issues with task "${task.name}". See the output for more details.`));
  };
  make.named = allMatchers;
  /** A task can have more to say about a file once it is closed. */
  make.closed = path => closed.fire({ uri: fileUri(path) });
  /** Those of extensions that came later. */
  make.add = list => registerMatchers(list, warn, []);
  return make;
}
