import assert from 'node:assert/strict';
import { resolve } from 'node:path';
import ts from 'typescript';
import { source } from '../code-oss.mjs';

export const path = 'src/vs/workbench/api/common/extHost.protocol.ts';

// Context keys, wire names and interface names can differ. Resolve each
// createProxyIdentifier<T> through TypeScript, including inherited methods.
export function contract() {
  const file = resolve(source, path);
  const program = ts.createProgram([file], {
    target: ts.ScriptTarget.ESNext, module: ts.ModuleKind.ESNext,
    moduleResolution: ts.ModuleResolutionKind.Bundler, noEmit: true, types: [],
  });
  const checker = program.getTypeChecker();
  const actors = {};
  for (const statement of program.getSourceFile(file).statements) {
    if (!ts.isVariableStatement(statement)) continue;
    for (const declaration of statement.declarationList.declarations) {
      const side = declaration.name.text;
      if (!['MainContext', 'ExtHostContext'].includes(side)) continue;
      for (const entry of declaration.initializer.properties) {
        const name = entry.name.text;
        const [shape] = entry.initializer.typeArguments;
        const type = checker.getTypeFromTypeNode(shape);
        assert.ok(type.isClassOrInterface(), 'Unresolved protocol shape ' + shape.getText());
        const methods = checker.getPropertiesOfType(type).filter(m => m.name.startsWith('$')
          && checker.getTypeOfSymbolAtLocation(m, shape).getCallSignatures().length);
        actors[name] = { side, methods: methods.map(m => m.name).sort() };
      }
    }
  }
  return actors;
}

// Only flag obvious cases for review. A nonempty body is not evidence
// that it implements every contract detail.
export function review(text) {
  const parse = src => ts.createSourceFile('handler.js', 'const f = ' + src, ts.ScriptTarget.ESNext, true, ts.ScriptKind.JS);
  const value = file => file.statements[0].declarationList.declarations[0].initializer;
  const file = parse(text);
  let fn = value(file);
  if (file.parseDiagnostics.length || !(ts.isArrowFunction(fn) || ts.isFunctionExpression(fn))) {
    const obj = parse('{' + text + '}');
    if (obj.parseDiagnostics.length) return 'unparsed';
    fn = value(obj).properties[0];
  }
  let expr = fn.body;
  if (!expr) return 'unparsed';
  if (ts.isBlock(expr)) {
    const statements = expr.statements;
    if (!statements.length) return 'empty';
    if (statements.length !== 1 || !ts.isReturnStatement(statements[0])) return;
    expr = statements[0].expression;
    if (!expr) return 'empty';
  }
  while (ts.isParenthesizedExpression(expr)) expr = expr.expression;
  if (ts.isLiteralExpression(expr) || [ts.SyntaxKind.TrueKeyword, ts.SyntaxKind.FalseKeyword,
    ts.SyntaxKind.NullKeyword].includes(expr.kind) || (ts.isVoidExpression(expr) && ts.isNumericLiteral(expr.expression))
    || (ts.isArrayLiteralExpression(expr) && !expr.elements.length)
    || (ts.isObjectLiteralExpression(expr) && !expr.properties.length)) return 'constant';
  if (ts.isIdentifier(expr) && fn.parameters.length === 1 && fn.parameters[0].name.text === expr.text) return 'identity';
}
