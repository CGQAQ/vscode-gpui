import { isAbsolute, resolve } from 'node:path';
import { stripVTControlCharacters } from 'node:util';
import { Script } from 'node:vm';
import { URI } from 'vs/base/common/uri.js';
import { namedFolder } from '../workspace.mjs';
import { taskFolder } from './configuration.mjs';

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
  ['$eslint-stylish', { source: 'eslint', stylish: true, pattern: {
    regexp: /^\s+(\d+):(\d+)\s+(warning|error)\s+(.+?)\s*$/, line: 1, column: 2, severity: 3, message: 4,
  } }],
]);
const severity = new Map([['warning', 4], ['warn', 4], ['w', 4], ['info', 2], ['i', 2],
  ['note', 2], ['message', 2], ['hint', 1], ['error', 8], ['e', 8], ['fatal error', 8]]);
const index = value => Number.isInteger(value) && value >= 0 && value < 100;
const position = value => Number.isInteger(+value) && +value > 0 && +value <= 0x7fffffff ? +value : undefined;

// Named matchers and their patterns may be contributed independently, or
// derive from other matchers. Limit inheritance to avoid cycles in manifests.
function definitions(extensions) {
  const matchers = new Map(builtins);
  const patterns = new Map();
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
      rule = { ...rule, pattern };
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

function compile(rule, workspace, cwd, layout, named) {
  if (rule.pattern == null && (rule.background || rule.watching)) return;
  const pattern = Array.isArray(rule.pattern) && rule.pattern.length === 1 ? rule.pattern[0] : rule.pattern;
  const regexp = expression(pattern, 'single-line task problem');
  const location = rule.fileLocation;
  const [mode, directory] = Array.isArray(location) ? location : [location];
  if (typeof directory === 'string' && directory.length > 4096) throw new Error('Task problem matcher path is too long');
  const root = typeof directory === 'string'
    ? resolve(workspace, directory.replace(/\$\{(cwd|workspaceFolder|workspaceRoot)(?::([^}]+))?}/g,
      (_, key, name) => key === 'cwd' ? cwd : name ? namedFolder(layout, name) : workspace))
    : named ? cwd : workspace;
  const source = [rule.source, rule.owner, 'task'].find(value => typeof value === 'string' && value).slice(0, 100);
  const files = [];
  return {
    regexp,
    marker(match, line, stream) {
      if (!match) {
        if (rule.stylish && isAbsolute(line.trim())) files[stream] = line.trim();
        return;
      }
      const field = (key, fallback) => {
        const n = pattern[key] ?? fallback;
        if (index(n)) return match[n]?.trim();
      };
      const file = rule.stylish ? files[stream] : field('file', 1);
      const message = field('message', pattern.kind === 'file' ? 2 : 4);
      if (!file || !message || file.includes('\0') || (mode === 'absolute' && !isAbsolute(file))) return;
      const path = resolve(root, file);
      if (path.length > 4096) return;
      const loc = field('location')?.split(',') ?? [];
      const whole = pattern.kind === 'file';
      const startLineNumber = whole ? 1 : position(loc[0] ?? field('line', 2));
      if (!startLineNumber) return;
      const startColumn = whole ? 1 : position(loc[1] ?? field('column', 3)) ?? 1;
      const endLineNumber = position(loc[2] ?? field('endLine')) ?? startLineNumber;
      const endColumn = position(loc[3] ?? field('endColumn')) ?? startColumn;
      if (endLineNumber < startLineNumber || (endLineNumber === startLineNumber && endColumn < startColumn)) return;
      return { path, applyTo: rule.applyTo, marker: {
        startLineNumber, startColumn, endLineNumber, endColumn, message, source,
        severity: severity.get((field('severity') || '').toLowerCase()) ?? severity.get(rule.severity) ?? 8,
      } };
    },
  };
}

// A short line can still trigger exponential backtracking. Only static code
// is run, with one wall-clock budget per batch, never per output line.
const evaluate = new Script('patterns.map(pattern => lines.map(line => pattern.exec(line)))');

export function createProblemMatchers({ workspace, extensions, diagnostics, isOpen, warn }) {
  const owners = new Map();
  const definition = definitions(extensions);
  return (task, cwd) => {
    const folder = taskFolder(task, workspace);
    const root = (folder ?? workspace.folders[0]).uri.fsPath;
    const key = JSON.stringify([folder?.index ?? task.source.scope, task.source.extensionId ?? task.source.label, task.name]);
    const rules = [], monitors = [];
    const configured = task.configuredMatchers ?? task.problemMatchers ?? [];
    // Validate all background gates before requesting any approvals. An
    // invalid gate must never silently allow an unready dependency to pass.
    for (const config of configured.slice(0, 8)) {
      try {
        const rule = definition(config);
        const matcher = compile(rule, root, cwd, workspace, typeof config === 'string' || config?.base);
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
      start(watch) {
        // Only an approved rerun may replace this task's previous findings.
        if (owners.has(key)) {
          diagnostics.$clear(owners.get(key));
          owners.delete(key);
        }
        if (rules.length || monitors.length) return collect(key, rules, monitors, watch);
      },
    };
  };

  function collect(key, rules, monitors, watch) {
    const patterns = [...rules.map(r => r.regexp), ...monitors.flatMap(m => [m.begin, m.end])];
    const owner = Symbol();
    const markers = new Map();
    let count = 0, timer, disabled = false, errors = false;
    // Complete lines follow arrival order, including diagnostics on stderr
    // before a readiness marker on stdout. Partial lines stay stream-local.
    const pending = ['', ''];
    const batch = [];
    function disable(message) {
      disabled = true;
      warn(new Error(message));
      watch?.failure(message);
    }
    function enqueue(line, stream) {
      if (!line || line.length > 4096) return;
      if (batch.length >= 512) {
        // Never discard a watcher boundary among a large batch of log lines.
        if (watch) flush();
        else batch.shift();
      }
      batch.push({ text: stripVTControlCharacters(line), stream });
    }
    function flush(final = false) {
      clearTimeout(timer);
      timer = undefined;
      if (disabled || (!watch && count >= 256)) return;
      if (final) pending.forEach(enqueue);
      if (!batch.length || disabled) return;
      let matches;
      try {
        const lines = batch.map(line => line.text);
        matches = evaluate.runInNewContext({ patterns, lines }, { timeout: 25 });
      } catch {
        disable('Task problem matcher exceeded its time budget and was disabled for this run');
        return;
      }
      const changed = new Set();
      for (const [j, { text, stream }] of batch.entries()) {
        const idle = monitors.length && !monitors.some(m => m.active);
        for (const [i, monitor] of monitors.entries()) {
          if (matches[rules.length + 2 * i][j]) monitor.active = true;
        }
        if (idle && monitors.some(m => m.active)) {
          // A fresh build replaces this task's findings only.
          if (markers.size) diagnostics.$clear(owner);
          markers.clear();
          changed.clear();
          errors = false;
          count = 0;
        }
        for (const [i, rule] of rules.entries()) {
          const item = rule.marker(matches[i][j], text, stream);
          if (!item) continue;
          const { path, applyTo, marker } = item;
          if ((applyTo === 'openDocuments' && !isOpen(path)) || (applyTo === 'closedDocuments' && isOpen(path))) continue;
          if (marker.severity === 8) errors = true;
          if (count >= 256) continue;
          if (!markers.has(path)) markers.set(path, []);
          markers.get(path).push(marker);
          changed.add(path);
          count++;
        }
        let ended = false;
        for (const [i, monitor] of monitors.entries()) {
          if (monitor.active && matches[rules.length + 2 * i + 1][j]) {
            monitor.active = false;
            ended = true;
          }
        }
        if (ended && !monitors.some(m => m.active)) watch.ready(errors);
      }
      batch.length = 0;
      if (!changed.size) return;
      owners.set(key, owner);
      diagnostics.$changeMany(owner, [...changed].map(path => [URI.file(path), markers.get(path)]));
    }
    return {
      append(chunk, stream) {
        if (disabled || (!watch && count >= 256)) return;
        const parts = (pending[stream] + chunk).split(/\r\n?|\n/);
        pending[stream] = parts.pop().slice(0, 4097);
        for (const line of parts) {
          enqueue(line, stream);
          if (disabled) return;
        }
        timer ??= setTimeout(flush, 100);
      },
      finish() {
        flush(true);
        return errors;
      },
    };
  }
}
