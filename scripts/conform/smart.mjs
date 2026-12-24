// The places of smartSelect.test.ts as inputs: grow the selection there, then shrink it. smart.mjs OUT
import { writeFileSync } from 'node:fs';
const places = [
  ['function a(bar, foo){\n\tif (bar) {\n\t\treturn (bar + (2 * foo))\n\t}\n}', 2, 19], ['aaa\n\tbbb\n', 1, 2],
  ['function a(bar, foo){\n\tif (bar) {\n\n\t}\n}', 2, 0], ['function a(bar, foo){\n\tif (bar) {\n \n\t}\n}', 2, 0],
  [' [ ]\n { } \n( ) ', 1, 2], [' [] \n { } \n  ( ) ', 0, 2], ['  [] \n { } \nselectthis( ) ', 2, 10],
  ...['(|)', '[[[](|)]]', '[a[](|)a]', 'fofof|fofo', '[[[]()]]|', '|[[[]()]]', '[|[[]()]]', '[[[]()]|]', 'aaa(aaa)bbb(b|b)ccc(ccc)', '(aaa(aaa)bbb(b|b)ccc(ccc))',
    'for(a of b){\n  foo(|);\n}', 'for(a of b)\n{\n  foo(|);\n}', 'f|ooBar', 'f|oo_Ba', 'f|oo-Ba', 'Abs|tractSmartSelect', 'AbstractSma|rtSelect', 'Abstrac-Sma|rt-elect',
    'Abstrac_Sma|rt_elect', 'Abstrac_Sma|rt-elect', 'Abstrac_Sma|rtSelect', 'Hel|lo_World', 'Hello_Wo|rld', 'Hello|_World', 'Hello_|World', 'Hello|-World', 'Hello-|World', 'Hello|World']
    .map(text => { const at = text.indexOf('|'), before = text.slice(0, at).split('\n'); return [text.replace('|', ''), before.length - 1, before.at(-1).length]; }),
];
const list = places.flatMap(([text, line, column], n) => [{}, ...n < 2 ? [{ 'editor.smartSelect.selectLeadingAndTrailingWhitespace': false }] : [], ...text.length < 24 && n > 18 ? [{ 'editor.smartSelect.selectSubwords': false }] : []].map(options => ({
  name: 'smartSelect: ' + JSON.stringify(text) + ' at ' + line + ',' + column, language: 'smart', options, text,
  rules: { brackets: [['(', ')'], ['{', '}'], ['[', ']']] }, tabs: { size: 4, indent: 4, spaces: true },
  steps: [...Array(9).fill('expand'), ...Array(9).fill('shrink')].map((id, n) => ({ ...!n && { from: [[line, column, line, column]] }, run: 'editor.action.smartSelect.' + id })),
})));
writeFileSync(process.argv[2], JSON.stringify(list));
