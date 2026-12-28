// Extensions that somebody works on, as the window names them: their folders,
// the module with their tests, and whether a debugger has started the window.
import { format } from 'node:util';
import { URI } from 'vs/base/common/uri.js';

const { paths = [], tests, debugged = false } = JSON.parse(process.env.CODE_GPUI_DEVELOPMENT ?? '{}');
delete process.env.CODE_GPUI_DEVELOPMENT;

export const isDeveloped = root => paths.includes(root);

/** Somebody may look at a line for as long as they like, so nothing may give up. */
export const inspected = process.execArgv.some(option => option.startsWith('--inspect'));

/** What extensions learn of it, for `ExtensionContext.extensionMode` and the like. */
export const environment = {
  isExtensionDevelopmentDebug: debugged,
  extensionDevelopmentLocationURI: paths.length ? paths.map(path => URI.file(path)) : undefined,
  extensionTestsLocationURI: tests ? URI.file(tests) : undefined,
};

/** A debugger only sees what the console of Node.js gets, too. */
export const consoleForward = { includeStack: false, logNative: inspected };

/** What an extension has written to its console, as Node.js would print it. */
export function printed(values) {
  try {
    return format(...JSON.parse(values));
  } catch {
    // It was too large, or it can't be written down.
    return values;
  }
}

/** The forwarder of VS Code sends whole lines of a stream to the workbench, so nothing is left to write. */
export function silence(stream) {
  stream.write = (_, encoding, done = encoding) => {
    if (typeof done === 'function') process.nextTick(done);
    return true;
  };
}

/** Extensions can't end all others. Some tests do that on purpose. */
export function guardExit(target, tested = tests) {
  const refuse = name => () => console.warn(new Error(`An extension called process.${name}() and this was prevented.`).stack);
  if (!tested) target.exit = refuse('exit');
  target.crash = refuse('crash');
}

/** Runs the tests of an extension, and answers 0 if all is well. The error is in the log already. */
export const testing = tests && (service => service.$extensionTestsExecute().catch(() => 1));
