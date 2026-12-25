// Conditions of menus as lists of terms, so that two of them can be compared
// however they are written. `a && (b || !c)` is [[a, b], [a, !c]].
import { tokens } from './when.mjs';

// What is the same for everybody who uses this app.
const always = `emptyWorkspaceSupport enterMultiRootWorkspaceSupport openFolderWorkspaceSupport terminalProcessSupported
  shellExecutionSupported processExecutionSupported customExecutionSupported hasLocalServer hasGallery`;
const never = `isSessionsWindow inChat isWeb isIOS isMobile layoutMode isInEmbeddedEditor editorSimpleInput isDevelopment hasWebFileSystemAccess
  hasRemoteServer hasWebServer agentSessionsDesktopLayout chatPartVisible editorAreaHiddenByChat activeEditorCannotClose isAuxiliaryWindowFocusedContext
  config.workbench.browser.enableRemoteProxy chatEdits.hasEditorModifications chatEdits.isRequestInProgress inSessionsWindow`;
export const constants = new Map([
  ...always.split(/\s+/).map(name => [name, true]), ...never.split(/\s+/).map(name => [name, false]),
  ["workbenchMode == 'agents'", false], ["resourceScheme == 'vscode-remote'", false],
]);

const opposite = { '==': '!=', '!=': '==' };

/** What holds where this term does not. */
function turned(term) {
  const [name, sign, ...value] = term.split(' ');
  if (opposite[sign]) return [name, opposite[sign], ...value].join(' ');
  if (sign) return term.startsWith('!(') ? term.slice(2, -1) : `!(${term})`;
  return name.startsWith('!') ? name.slice(1) : '!' + name;
}

/** The terms of a condition without those that are always the same. */
export function terms(when, known = constants) {
  if (!when) return [[]];
  const all = tokens(when);
  const next = () => all.shift();
  const any = () => { let list = both(); while (all[0] === '||') { next(); list = [...list, ...both()]; } return list; };
  const both = () => {
    let list = one();
    while (all[0] === '&&') { next(); const other = one(); list = list.flatMap(a => other.map(b => [...a, ...b])); }
    return list;
  };
  const one = () => {
    if (all[0] === '(') { next(); const list = any(); next(); return list; }
    const no = all[0] === '!' && !!next();
    // `!(a && b)` is `!a || !b`.
    if (no && all[0] === '(') {
      next();
      const list = any();
      next();
      return list.reduce((found, both) => found.flatMap(a => both.map(term => [...a, turned(term)])), [[]]);
    }
    const name = next();
    if (name === 'true' || name === 'false') return (name === 'true') !== no ? [[]] : [];
    if (/^(==|!=|=~|>=|<=|[<>])$/.test(all[0])) {
      const sign = next(), value = next(), text = `${name} ${sign} ${/^['/\d]/.test(value) ? value : `'${value}'`}`;
      const other = opposite[sign] && `${name} ${opposite[sign]} ${text.slice(name.length + 4)}`;
      if (known.has(text)) return known.get(text) ? [[]] : [];
      if (known.has(other)) return known.get(other) ? [] : [[]];
      return [[text]];
    }
    if (known.has(name)) return known.get(name) !== no ? [[]] : [];
    return [[no ? '!' + name : name]];
  };
  const found = any().map(list => [...new Set(list)]).filter(list => !list.some(term => list.includes('!' + term)));
  // `a || a && b` is `a`.
  return found.filter((list, at) => !found.some((other, i) => i !== at && other.every(term => list.includes(term)) && (other.length < list.length || i < at)));
}

/** The same text for two conditions that ask for the same. */
export const same = (when, known) => terms(when, known).map(list => list.toSorted().join(' && ')).sort().join(' || ');

/** The shortest way to write them. */
export function written(list) {
  if (!list.length) return 'false';
  const common = list[0].filter(term => list.every(other => other.includes(term)));
  const rest = list.map(other => other.filter(term => !common.includes(term)).join(' && '));
  if (rest.length === 1) return common.join(' && ');
  if (rest.some(text => !text)) return common.join(' && ');
  return [...common, common.length ? `(${rest.join(' || ')})` : rest.join(' || ')].join(' && ');
}
