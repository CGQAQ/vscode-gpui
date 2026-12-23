// The front matter of a file, read with the YAML parser of Code - OSS.
import { parse as nodes } from 'vs/base/common/yaml.js';

const words = new Map([['', null], ['~', null], ['null', null], ['Null', null], ['NULL', null],
  ['true', true], ['True', true], ['TRUE', true], ['false', false], ['False', false], ['FALSE', false],
  ['.inf', Infinity], ['-.inf', -Infinity], ['.nan', NaN]]);

function scalar({ value, format }) {
  if (format !== 'none') return value;
  if (words.has(value)) return words.get(value);
  if (/^[-+]?(?:\d+|(?:\.\d+|\d+(?:\.\d*)?)(?:e[-+]?\d+)?)$/i.test(value) || /^0(?:x[\da-f]+|o[0-7]+)$/i.test(value)) {
    return Number(value);
  }
  return value;
}

function convert(node) {
  if (node.type === 'scalar') return scalar(node);
  if (node.type === 'sequence') return node.items.map(convert);
  const result = Object.create(null);
  for (const { key, value } of node.properties) result[key.value] = convert(value);
  return result;
}

export function parse(text) {
  const errors = [];
  const node = nodes(text, errors);
  // A key without a value is fine: its value is null.
  const error = errors.find(({ code }) => code !== 'missing-value');
  if (error) {
    const { message, startOffset } = error;
    const before = text.slice(0, startOffset).split('\n');
    throw new Error(`${message} (${before.length}:${before.at(-1).length + 1})`);
  }
  return node && convert(node);
}

// Text that would read as something else, or as part of the syntax, is quoted.
function inline(value) {
  if (typeof value !== 'string') return String(value);
  const plain = value === value.trim() && !/^[-?:,[\]{}#&*!|>'"%@`]|: |:$| #|[\n\r\t]/.test(value);
  return plain && scalar({ value, format: 'none' }) === value ? value : JSON.stringify(value);
}

function lines(value) {
  if (value === null || typeof value !== 'object') return [inline(value)];
  if (Array.isArray(value)) {
    return value.length ? value.flatMap(item => lines(item).map((line, i) => (i ? '  ' : '- ') + line)) : ['[]'];
  }
  const entries = Object.entries(value);
  return entries.length ? entries.flatMap(([key, item]) => {
    const rest = lines(item);
    const nested = item !== null && typeof item === 'object' && Object.keys(item).length;
    return nested ? [inline(key) + ':', ...rest.map(line => '  ' + line)] : [inline(key) + ': ' + rest[0]];
  }) : ['{}'];
}

export const stringify = value => lines(value).join('\n') + '\n';
