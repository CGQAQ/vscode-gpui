// "npm view" asks the registry for a package. That is only allowed with the
// setting for it, also when the extension calls npm instead of asking itself.
import { execFile as run } from 'node:child_process';
import { workspace } from 'vscode';

export function execFile(file, args, options, done) {
  if (args[0] === 'view' && !workspace.getConfiguration('npm').get('fetchOnlinePackageInfo')) {
    return queueMicrotask(() => done(new Error('Requests to the registry are turned off.'), ''));
  }
  return run(file, args, options, done);
}
