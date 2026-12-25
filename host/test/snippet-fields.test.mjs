// The cases come from snippetsRewrite.test.ts of Code - OSS.
// Copyright (c) Microsoft Corporation. Licensed under the MIT License.
import assert from 'node:assert/strict';
import { writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { test } from 'node:test';
import { project } from './helpers.mjs';
import { createSnippetFiles } from '../dist/snippet-files.mjs';

test('a name in a snippet file that no variable has is a field with this text', async t => {
  const { root } = project(t);
  const cases = [
    ['foo'],
    ['hello $1 world$0'],
    ['$foo and $foo', '${1:foo} and ${1:foo}'],
    ['$1 and $SELECTION and $foo', '$1 and ${SELECTION} and ${2:foo}'],
    ['for (var ${index} = 0; ${index} < ${array}.length; ${index}++) {\n\tvar ${element} = ${array}[${index}];\n\t$0\n}',
      'for (var ${1:index} = 0; ${1:index} < ${2:array}.length; ${1:index}++) {\n\tvar ${3:element} = ${2:array}[${1:index}];\n\t$0\n\\}'],
    ['console.log(${1|not\\, not, five, 5, 1   23|});'],
    ['This is ${bogous} because it is a ${var}', 'This is ${1:bogous} because it is a ${2:var}'],
    // These are our own.
    ['\\$foo ${foo:bar} $TM_FILENAME ${constructor}', '\\$foo ${foo:bar} ${TM_FILENAME} ${1:constructor}'],
    ['${1:${foo}} ${bar}', '${1:${3:foo}} ${2:bar}'],
  ];
  writeFileSync(join(root, 'own.code-snippets'), JSON.stringify(Object.fromEntries(
    cases.map(([body], ix) => ['s' + ix, { prefix: 'p' + ix, body }]))));
  const extension = {
    name: 'demo', identifier: { value: 'test.demo' }, extensionLocation: { scheme: 'file', fsPath: root },
    contributes: { snippets: [{ path: 'own.code-snippets' }] },
  };
  const snippets = await createSnippetFiles([extension])('plaintext');
  assert.deepEqual(snippets.map(({ body, code }) => code === undefined ? [body] : [body, code]), cases);
});
