import { isAbsolute, resolve } from 'node:path';
import { stripVTControlCharacters } from 'node:util';
import { Script } from 'node:vm';
import { URI } from 'vs/base/common/uri.js';
import { firstFolder, namedFolder } from '../workspace.mjs';
import { taskFolder } from './configuration.mjs';
import { problemSearch } from './problem-search.mjs';
import { running, waiting } from './states.mjs';

const typescript = {
  source: 'ts',
  pattern: { regexp: /^(.+?)[(:](\d+)[,:](\d+)(?:\):|\s+-)\s+(error|warning|message)\s+TS\d+:\s*(.+)$/,
    severity: 4, message: 5 },
};
const builtins = new Map([
  ['$tsc', typescript],
  ['$tsc-watch', { ...typescript, background: {
    activeOnStart: true,
    beginsPattern: /(?:Starting compilation in watch mode|File change detected\. Starting incremental compilation)/,
    endsPattern: /(?:Found \d+ errors?|Compilation complete)\. Watching for file changes\./,
  } }],
  ['$gcc', { source: 'gcc', pattern: {
    regexp: /^(.+?):(\d+):(\d+):\s*(fatal error|error|warning|note):\s*(.+)$/, severity: 4, message: 5,
  } }],
  ['$eslint-compact', { source: 'eslint', pattern: {
    regexp: /^(.+?): line (\d+), col (\d+), (Warning|Error) - (.+)$/, severity: 4, message: 5,
  } }],
  ['$eslint-stylish', { source: 'eslint', fileLocation: 'absolute', pattern: [
    { regexp: /^\s*((?:[a-zA-Z]:[\\/]|[\\/]).+?)\s*$/, file: 1 },
    { regexp: /^\s+(\d+):(\d+)\s+(warning|error)\s+(.+?)\s*$/, line: 1, column: 2, severity: 3, message: 4, loop: true },
  ] }],
]);
const severity = new Map([['warning', 4], ['warn', 4], ['w', 4], ['info', 2], ['i', 2],
  ['note', 2], ['message', 2], ['hint', 1], ['error', 8], ['e', 8], ['fatal error', 8]]);
const index = value => Number.isInteger(value) && value >= 0 && value < 100;
const position = value => Number.isInteger(+value) && +value > 0 && +value <= 0x7fffffff ? +value : undefined;

// Named matchers and their patterns may be contributed independently, or
// derive from other matchers. Limit inheritance to avoid cycles in manifests.
function definitions(extensions) {
  const matchers = new Map(), patterns = new Map();
  for (const { contributes } of extensions) {
    for (const [kind, registry] of [['problemMatchers', matchers], ['problemPatterns', patterns]]) {
      const entries = contributes?.[kind];
      if (!Array.isArray(entries)) continue;
      for (const entry of entries) {
        if (typeof entry?.name !== 'string' || !entry.name) continue;
        const id = '$' + entry.name;
        if (!registry.has(id)) registry.set(id, entry);
      }
    }
  }
  // The extension for a tool knows more about it than these.
  for (const [id, rule] of builtins) {
    if (!matchers.has(id)) matchers.set(id, rule);
    if (!patterns.has(id)) patterns.set(id, rule.pattern);
  }
  return config => {
    let rule = typeof config === 'string' ? { base: config } : config;
    for (let depth = 0; rule?.base; depth++) {
      const { base, ...overrides } = rule;
      const parent = matchers.get(base);
      if (!parent) throw new Error('Unknown problem matcher ' + String(base).slice(0, 100));
      if (depth >= 16) throw new Error('Problem matcher inheritance exceeds 16 levels');
      rule = { ...parent, ...overrides };
    }
    if (typeof rule?.pattern === 'string') {
      const pattern = patterns.get(rule.pattern);
      if (!pattern) throw new Error('Unknown task problem pattern ' + rule.pattern.slice(0, 100));
      rule = { ...rule, pattern: pattern.patterns ?? pattern };
    }
    return rule;
  };
}

function expression(value, label) {
  const pattern = value?.regexp ?? value;
  if (pattern instanceof RegExp) return pattern;
  if (typeof pattern !== 'string' || !pattern || pattern.length > 512) {
    throw new Error('Expected a ' + label + ' pattern of at most 512 characters');
  }
  return new RegExp(pattern);
}

const fields = ['file', 'line', 'column', 'endLine', 'endColumn', 'location', 'severity', 'message'];

function sequence(pattern) {
  const parts = Array.isArray(pattern) ? pattern : [pattern];
  if (!parts.length || parts.length > 16) throw new Error('Expected 1–16 lines in a task problem pattern');
  const last = parts.length - 1;
  const regexps = parts.map((part, i) => {
    if (i < last && part?.loop === true) throw new Error('Only the last task problem pattern can loop');
    if (i && part?.kind) throw new Error('Only the first task problem pattern can specify kind');
    return expression(part, 'task problem');
  });
  const whole = parts[0].kind === 'file';
  const captures = parts.map(part => {
    // Only single-line patterns have implicit group numbers.
    const groups = last ? part : { file: 1, line: 2, column: 3, message: whole ? 2 : 4, ...part };
    return fields.filter(key => index(groups[key])).map(key => [key, groups[key]]);
  });
  if (last) {
    const keys = new Set(captures.flat().map(([key]) => key));
    if (!keys.has('file') || !keys.has('message') || (!whole && !keys.has('line') && !keys.has('location'))) {
      throw new Error('Multiline task problem patterns require file, message and a location or kind "file"');
    }
  }
  const streams = [[], []];
  return {
    whole, regexps,
    reset() { streams[0] = []; streams[1] = []; },
    match(matches, offset, row, stream) {
      // Track overlapping prefixes so a mismatching sequence can still
      // contain the start of the next one. Retain only captured fields.
      const previous = streams[stream];
      const next = [];
      streams[stream] = next;
      for (let i = last; i >= 0; i--) {
        const match = matches[offset + i][row];
        if (!match || (i && !previous[i])) continue;
        const data = { ...previous[i] };
        for (const [key, group] of captures[i]) {
          const value = match[group]?.trim();
          if (value == null) continue;
          if (key === 'message' && data.message) data.message += '\n' + value;
          else data[key] ??= value;
        }
        if (i === last) {
          // Loop over the final line with the original header. Captures
          // from one finding must never bleed into the next.
          if (i && parts[i].loop === true) next[i] = previous[i];
          return data;
        }
        next[i + 1] = data;
      }
    },
  };
}

function compile(rule, workspace, cwd, layout, named, warn) {
  if (rule.pattern == null && (rule.background || rule.watching)) return;
  const pattern = sequence(rule.pattern);
  const location = rule.fileLocation;
  const [mode, directory] = Array.isArray(location) ? location : [location];
  if (typeof directory === 'string' && directory.length > 4096) throw new Error('Task problem matcher path is too long');
  const substitute = value => value.replace(/\$\{(cwd|workspaceFolder|workspaceRoot)(?::([^}]+))?}/g,
    (_, key, name) => key === 'cwd' ? cwd : name ? namedFolder(layout, name) : workspace);
  const search = typeof mode === 'string' && mode.toLowerCase() === 'search'
    ? problemSearch(directory, workspace, layout, substitute, warn) : undefined;
  const root = typeof directory === 'string' ? resolve(workspace, substitute(directory)) : named && !search ? cwd : workspace;
  const source = [rule.source, rule.owner, 'task'].find(value => typeof value === 'string' && value).slice(0, 100);
  return {
    ...pattern, search,
    marker(data) {
      const { file, message } = data;
      if (!file || !message || file.includes('\0') || (mode === 'absolute' && !isAbsolute(file))) return;
      const path = resolve(root, file);
      if (path.length > 4096) return;
      const loc = data.location?.split(',') ?? [];
      const whole = pattern.whole;
      const startLineNumber = whole ? 1 : position(loc[0] ?? data.line);
      if (!startLineNumber) return;
      const startColumn = whole ? 1 : position(loc[1] ?? data.column) ?? 1;
      const endLineNumber = position(loc[2] ?? data.endLine) ?? startLineNumber;
      const endColumn = position(loc[3] ?? data.endColumn) ?? startColumn;
      if (endLineNumber < startLineNumber || (endLineNumber === startLineNumber && endColumn < startColumn)) return;
      return { path, applyTo: rule.applyTo, marker: {
        startLineNumber, startColumn, endLineNumber, endColumn, message, source,
        severity: severity.get((data.severity || '').toLowerCase()) ?? severity.get(rule.severity) ?? 8,
      } };
    },
  };
}

// A short line can still trigger exponential backtracking. Only static code
// is run, with one wall-clock budget per batch, never per output line.
const evaluate = new Script('patterns.map(pattern => lines.map(line => line == null ? null : pattern.exec(line)))');

export function createProblemMatchers({ workspace, extensions, diagnostics, isOpen, warn }) {
  const completed = new Map();
  const definition = definitions(extensions);
  const reportStatus = extensions.some(e => e.enabledApiProposals?.includes('taskProblemMatcherStatus'));
  return (task, cwd) => {
    const folder = taskFolder(task, workspace);
    const root = (folder?.uri ?? firstFolder(workspace)).fsPath;
    const key = JSON.stringify([folder?.index ?? task.source.scope, task.source.extensionId ?? task.source.label, task.name]);
    const rules = [], monitors = [];
    const configured = task.configuredMatchers ?? task.problemMatchers ?? [];
    // Validate all background gates before requesting any approvals. An
    // invalid gate must never silently allow an unready dependency to pass.
    for (const config of configured.slice(0, 8)) {
      try {
        const rule = definition(config);
        const matcher = compile(rule, root, cwd, workspace, typeof config === 'string' || config?.base, warn);
        if (matcher) rules.push(matcher);
        const watcher = rule.background ?? rule.watching;
        if (task.isBackground && watcher) monitors.push({
          begin: expression(watcher.beginsPattern, 'background beginsPattern'),
          end: expression(watcher.endsPattern, 'background endsPattern'),
          active: watcher.activeOnStart === true,
        });
      } catch (error) {
        if (task.isBackground) throw error;
        warn(error);
      }
    }
    return {
      watching: !!monitors.length,
      looks: rules.length + monitors.length > 0,
      start(watch, cancelled, notify, tell) {
        // Replace earlier completed runs only. Another live instance can
        // still append diagnostics and reset its own watcher independently.
        for (const owner of completed.get(key) ?? []) diagnostics.$clear(owner);
        completed.delete(key);
        if (rules.length || monitors.length) return collect(key, rules, monitors, watch, cancelled, reportStatus ? notify : undefined, tell);
      },
    };
  };

  function collect(key, rules, monitors, watch, cancelled, notify, tell) {
    const patterns = rules.flatMap(rule => rule.regexps);
    const monitorStart = patterns.length;
    const multiline = monitorStart > rules.length;
    patterns.push(...monitors.flatMap(m => [m.begin, m.end]));
    // Bound the regex result matrix even with multiple 16-line matchers.
    const limit = Math.min(512, Math.floor(8192 / patterns.length));
    const owner = Symbol();
    const markers = new Map();
    let count = 0, timer, disabled = false, errors = false;
    // Of this cycle, also those that are too many to keep.
    const seen = { found: 0, worst: 0 };
    // A foreground matcher has one processing cycle. For background tasks
    // each transition between idle and active starts a separate cycle.
    if (!monitors.length || monitors.some(m => m.active)) notify?.();
    // Complete lines follow arrival order, including diagnostics on stderr
    // before a readiness marker on stdout. Partial lines stay stream-local.
    const pending = ['', ''];
    const endedCR = [false, false];
    const batch = [];
    const searching = rules.some(rule => rule.search);
    const stopSearch = () => disabled || cancelled();
    let work = Promise.resolve(), queued = 0;
    function disable(message) {
      disabled = true;
      warn(new Error(message));
      watch?.failure(message);
    }
    function enqueue(line, stream) {
      if (!multiline && (!line || line.length > 4096)) return;
      if (batch.length >= limit) {
        // Never drop a watcher boundary or split a multiline sequence.
        if (watch || multiline) flush();
        else batch.shift();
      }
      // Oversized lines break a sequence without running any regexp.
      batch.push({ text: line.length <= 4096 ? stripVTControlCharacters(line) : null, stream });
    }
    function flush(final = false) {
      clearTimeout(timer);
      timer = undefined;
      if (disabled || (!watch && count >= 256)) return;
      if (final) pending.forEach((line, stream) => { if (line) enqueue(line, stream); });
      if (!batch.length || disabled) return;
      const lines = batch.splice(0);
      if (!searching) {
        // Without file lookup, process the batch synchronously as it arrives.
        processLines(lines).catch(error => disable(error.message));
        return;
      }
      // Keep streams, watch boundaries and pre-launch gates in order while
      // asynchronous directory reads are pending. Bound queued text as well.
      const size = lines.reduce((sum, line) => sum + 64 + (line.text?.length ?? 0), 0);
      queued += size;
      if (queued > 4 * 1024 * 1024) {
        disable('Too much output while locating task problem files');
        return;
      }
      work = work.then(() => {
        queued -= size;
        if (!disabled) return processLines(lines);
      }).catch(error => disable(error.message));
    }
    async function processLines(batch) {
      let matches;
      const lines = batch.map(line => line.text);
      // The clock runs on while other programs keep the computer busy, so
      // a batch that seems slow gets a second, longer attempt.
      for (const timeout of [25, 250]) {
        try {
          matches = evaluate.runInNewContext({ patterns, lines }, { timeout });
          break;
        } catch {}
      }
      if (!matches) {
        disable('Task problem matcher exceeded its time budget and was disabled for this run');
        return;
      }
      const changed = new Set();
      const snapshots = searching ? new Map() : undefined;
      for (const [j, { stream }] of batch.entries()) {
        if (!watch && count >= 256) break;
        const idle = monitors.length && !monitors.some(m => m.active);
        for (const [i, monitor] of monitors.entries()) {
          if (matches[monitorStart + 2 * i][j]) monitor.active = true;
        }
        if (idle && monitors.some(m => m.active)) {
          notify?.();
          tell?.(running);
          Object.assign(seen, { found: 0, worst: 0 });
          // A fresh build replaces this task's findings only.
          if (markers.size) diagnostics.$clear(owner);
          for (const rule of rules) {
            rule.reset();
            rule.search?.reset();
          }
          markers.clear();
          changed.clear();
          errors = false;
          count = 0;
        }
        let offset = 0;
        for (const rule of rules) {
          const data = rule.match(matches, offset, j, stream);
          offset += rule.regexps.length;
          const item = data && rule.marker(data);
          if (!item) continue;
          const { applyTo, marker } = item;
          const path = rule.search ? (await rule.search.find(data.file, snapshots, stopSearch) ?? item.path) : item.path;
          if (disabled) return;
          if ((applyTo === 'openDocuments' && !isOpen(path)) || (applyTo === 'closedDocuments' && isOpen(path))) continue;
          if (marker.severity === 8) errors = true;
          seen.found++;
          seen.worst = Math.max(seen.worst, marker.severity);
          if (count >= 256) continue;
          if (!markers.has(path)) markers.set(path, []);
          markers.get(path).push(marker);
          changed.add(path);
          count++;
        }
        let ended = false;
        for (const [i, monitor] of monitors.entries()) {
          if (monitor.active && matches[monitorStart + 2 * i + 1][j]) {
            monitor.active = false;
            ended = true;
          }
        }
        if (ended && !monitors.some(m => m.active)) {
          notify?.(errors);
          tell?.(waiting(seen), count, errors);
          watch.ready(errors);
        }
      }
      if (!changed.size) return;
      diagnostics.$changeMany(owner, [...changed].map(path => [URI.file(path), markers.get(path)]));
    }
    return {
      worst: () => seen.worst,
      count: () => count,
      append(chunk, stream) {
        if (disabled || (!watch && count >= 256)) return;
        if (endedCR[stream] && chunk.startsWith('\n')) chunk = chunk.slice(1);
        endedCR[stream] = chunk.endsWith('\r');
        const parts = (pending[stream] + chunk).split(/\r\n?|\n/);
        pending[stream] = parts.pop().slice(0, 4097);
        for (const line of parts) {
          enqueue(line, stream);
          if (disabled || (!watch && count >= 256)) return;
        }
        timer ??= setTimeout(flush, 100);
      },
      async finish() {
        flush(true);
        await work;
        if (!monitors.length || monitors.some(m => m.active)) notify?.(errors);
        if (markers.size) {
          if (!completed.has(key)) completed.set(key, []);
          completed.get(key).push(owner);
        }
        return errors || (searching && disabled);
      },
    };
  }
}
