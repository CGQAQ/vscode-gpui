// Extensions can join in before files are created, renamed, copied or
// deleted. The user hears about it when that takes a while.
import { FileOperation } from 'vs/platform/files/common/files.js';
import { localProgressId } from './ui-native.mjs';

const names = new Map([
  [FileOperation.CREATE, 'File Create'], [FileOperation.MOVE, 'File Rename'], [FileOperation.COPY, 'File Copy'],
  [FileOperation.DELETE, 'File Delete'], [FileOperation.WRITE, 'File Write'],
]);

export function participantProgress(send) {
  const running = new Map();
  return {
    /** Tells about `action` after a while, with a button that calls `cancel`. */
    async during(operation, timeout, cancel, action) {
      const id = localProgressId();
      const state = { type: 'progress', id, title: `Running '${names.get(operation)}' participants...`, message: '', place: 'notification' };
      let shown = false;
      const timer = setTimeout(() => {
        shown = true;
        send({ ...state, cancellable: true, done: false });
      }, Math.min(timeout / 2, 3000));
      running.set(id, cancel);
      try {
        return await action();
      } finally {
        clearTimeout(timer);
        running.delete(id);
        if (shown) send({ ...state, cancellable: false, done: true });
      }
    },
    cancelProgress(id) {
      const cancel = running.get(id);
      cancel?.();
      return !!cancel;
    },
  };
}
