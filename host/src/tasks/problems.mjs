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

function compile(config, workspace, cwd, layout) {
  const name = typeof config === 'string' ? config : config?.base;
  const base = builtins.get(name);
  if (name && !base) throw new Error('Unknown problem matcher ' + String(name).slice(0, 100));
  const rule = typeof config === 'string' ? base : { ...base, ...config };
  const pattern = Array.isArray(rule?.pattern) && rule.pattern.length === 1 ? rule.pattern[0] : rule?.pattern;
  const expression = pattern?.regexp;
  if (!(expression instanceof RegExp) && !(typeof expression === 'string' && expression.length <= 512)) {
    throw new Error('Expected a single-line task problem pattern of at most 512 characters');
  }
  const regexp = new RegExp(expression);
  const location = rule.fileLocation;
  const [mode, directory] = Array.isArray(location) ? location : [location];
  if (typeof directory === 'string' && directory.length > 4096) throw new Error('Task problem matcher path is too long');
  const root = typeof directory === 'string'
    ? resolve(workspace, directory.replace(/\$\{(cwd|workspaceFolder|workspaceRoot)(?::([^}]+))?}/g,
      (_, key, name) => key === 'cwd' ? cwd : name ? namedFolder(layout, name) : workspace))
    : base ? cwd : workspace;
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

export function createProblemMatchers({ workspace, diagnostics, isOpen, warn }) {
  const owners = new Map();
  return (task, cwd) => {
    // An approved rerun replaces just this task's findings, even when its
    // matcher has been removed. Keep other tasks and extension owners intact.
    const folder = taskFolder(task, workspace);
    const root = (folder ?? workspace.folders[0]).uri.fsPath;
    const key = JSON.stringify([folder?.index ?? task.source.scope, task.source.extensionId ?? task.source.label, task.name]);
    if (owners.has(key)) {
      diagnostics.$clear(owners.get(key));
      owners.delete(key);
    }
    const rules = [];
    const configured = task.configuredMatchers ?? task.problemMatchers;
    if (!Array.isArray(configured)) return;
    for (const config of configured.slice(0, 8)) {
      try { rules.push(compile(config, root, cwd, workspace)); }
      catch (error) { warn(error); }
    }
    if (!rules.length) return;
    const owner = Symbol();
    const markers = new Map();
    let count = 0, timer, disabled = false;
    // Match stdout and stderr independently so split writes cannot splice
    // unrelated lines. The native output buffer truncates separately.
    const pending = ['', ''];
    function flush(final = false) {
      clearTimeout(timer);
      timer = undefined;
      if (disabled || count >= 256) return;
      const lines = [], streams = [];
      for (const [stream, text] of pending.entries()) {
        const parts = text.split(/\r\n?|\n/);
        pending[stream] = final ? '' : parts.pop();
        for (const line of parts.slice(-256)) {
          if (!line || line.length > 4096) continue;
          lines.push(stripVTControlCharacters(line));
          streams.push(stream);
        }
      }
      if (!lines.length) return;
      let matches;
      try {
        matches = evaluate.runInNewContext({ patterns: rules.map(r => r.regexp), lines }, { timeout: 25 });
      } catch {
        disabled = true;
        warn(new Error('Task problem matcher exceeded its time budget and was disabled for this run'));
        return;
      }
      const changed = new Set();
      for (const [i, rule] of rules.entries()) {
        for (let j = 0; j < lines.length && count < 256; j++) {
          const item = rule.marker(matches[i][j], lines[j], streams[j]);
          if (!item) continue;
          const { path, applyTo, marker } = item;
          if ((applyTo === 'openDocuments' && !isOpen(path)) || (applyTo === 'closedDocuments' && isOpen(path))) continue;
          if (!markers.has(path)) markers.set(path, []);
          markers.get(path).push(marker);
          changed.add(path);
          count++;
        }
      }
      if (!changed.size) return;
      owners.set(key, owner);
      diagnostics.$changeMany(owner, [...changed].map(path => [URI.file(path), markers.get(path)]));
    }
    return {
      append(chunk, stream) {
        if (disabled || count >= 256) return;
        pending[stream] += chunk;
        if (pending[stream].length > 65536) {
          const tail = pending[stream].slice(-65536);
          const next = tail.search(/[\r\n]/);
          pending[stream] = next < 0 ? '' : tail.slice(next + 1);
        }
        timer ??= setTimeout(flush, 100);
      },
      finish() {
        flush(true);
        return [...markers.values()].some(entries => entries.some(marker => marker.severity === 8));
      },
    };
  };
}
