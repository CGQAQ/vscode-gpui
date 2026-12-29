// The app itself as a program of the debugger, with a window for an extension
// that somebody works on. The debugger tells the window over its standard input
// what to do, and hears over its standard output where the extensions run.
import { randomUUID } from 'node:crypto';

export const WINDOW_TYPES = ['extensionHost', 'pwa-extensionHost'];
export const isWindow = ({ type }) => WINDOW_TYPES.includes(type);

/** The window has the settings and the extensions of this one. */
const SHARED = ['CODE_GPUI_DATA_DIR', 'CODE_GPUI_EXTENSIONS_DIR', 'CODE_GPUI_NO_INTERNET'];
export const sharedEnvironment = () => Object.fromEntries(SHARED.flatMap(name => process.env[name] ? [[name, process.env[name]]] : []));

/** The arguments of the user with those that the debugger needs. Any free port will do. */
export function windowArguments(args, { noDebug }) {
  const own = /^--(debugId|inspect(-brk)?-extensions)(=|$)/;
  return [`--debugId=${randomUUID()}`, ...noDebug ? [] : ['--inspect-brk-extensions=0'], ...args.filter(arg => !own.test(arg))];
}

/** Where the extensions of the window run, if this line says it. */
export const addressIn = line => /^Debugger listening on (ws:\/\/\S+)/.exec(line)?.[1];

/** Whether the window can stay for another start of a configuration. */
export const isSameWindow = (old, config) => ['args', 'runtimeArgs', 'runtimeExecutable', 'env', 'envFile', 'cwd', 'noDebug', 'debugWebviews']
  .every(key => JSON.stringify(old[key]) === JSON.stringify(config[key]));
