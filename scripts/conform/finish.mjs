// Cases for the repository: languages once, short names, only what the app needs.
// finish.mjs OUT IN...
import { readFileSync, writeFileSync } from 'node:fs';
const [out, ...files] = process.argv.slice(2);
// If only a part of a text changes: where, how much is gone, and what is new.
const isHigh = unit => unit >= 0xd800 && unit < 0xdc00;
const change = (from, to) => {
  const most = Math.min(from.length, to.length);
  let start = 0, end = 0;
  while (start < most && from[start] === to[start]) start++;
  if (start && isHigh(from.charCodeAt(start - 1))) start--;
  while (end < most - start && from.at(-1 - end) === to.at(-1 - end)) end++;
  if (end && isHigh(from.charCodeAt(from.length - end - 1))) end--;
  return [start, from.length - start - end, to.slice(start, to.length - end)];
};
const brief = ({ text, steps }) => steps.map(({ to, at, or, ...step }) => {
  const from = step.text ?? text;
  text = to ?? from;
  const put = to !== undefined && !(from + to).includes('\r') && change(from, to);
  const isShorter = put && JSON.stringify(put).length < JSON.stringify(to).length;
  return { ...step, ...isShorter ? { put } : { to }, at, or };
});
const languages = [], known = new Map(), cases = [];
for (const file of files) for (const { language: name, rules, comments, options, tabs, ...c } of JSON.parse(readFileSync(file))) {
  // Plain text has the rules of the app.
  const language = name === 'plaintext' ? undefined : name;
  const own = { name: language, rules, comments }, key = JSON.stringify(own);
  if (language && !known.has(key)) { known.set(key, languages.length); languages.push(own); }
  const set = Object.fromEntries(Object.entries(options ?? {}).map(([k, v]) => [k.startsWith('editor.') ? k : 'editor.' + k, v]));
  cases.push({ name: c.name, ...language && { language: known.get(key) }, ...Object.keys(set).length && { options: set },
    ...(tabs[0] !== 4 || !tabs[1]) && { tabs }, text: c.text, steps: brief(c) });
}
const notice = 'From the unit tests of Code - OSS, Copyright (c) Microsoft Corporation, MIT License. See host/CODE-OSS-LICENSE.txt.';
const lines = list => '[\n' + list.map(x => JSON.stringify(x)).join(',\n') + '\n]';
writeFileSync(out, `{"notice": ${JSON.stringify(notice)},\n"languages": ${lines(languages)},\n"cases": ${lines(cases)}}\n`);
console.log(languages.length, 'languages', cases.length, 'cases');
