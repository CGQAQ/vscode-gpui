import { isCancellationError, isSigPipeError, onUnexpectedError } from 'vs/base/common/errors.js';
import { FileAccess, Schemas } from 'vs/base/common/network.js';
import { URI } from 'vs/base/common/uri.js';
import { say } from './words.mjs';

const duration = value => Number.isFinite(value) && value >= 0 ? Math.round(value) : undefined;
const label = value => String(value ?? '').replace(/[\r\n\t]/g, ' ').slice(0, 512);

/** Errors that no extension catches count for the extension. `quiet` hears of rejected promises. */
export function catchErrors(target, quiet) {
  target.on('uncaughtException', error => { if (!isSigPipeError(error)) onUnexpectedError(error); });
  const open = new Set();
  target.on('rejectionHandled', promise => open.delete(promise));
  target.on('unhandledRejection', (error, promise) => {
    open.add(promise);
    setTimeout(() => {
      if (!open.delete(promise) || isCancellationError(error)) return;
      const stack = error?.stack;
      if (!stack) return;
      quiet(stack);
      onUnexpectedError(error);
    }, 1000).unref();
  });
}

// Keep diagnostics local to this extension host. Activation errors can arrive
// before "will" for a failed dependency. A successful $activate reply alone
// means only that the identifier was recognized.
export function createExtensionRuntime({ extensions, ext, send, report, hosts, idle = [], ask }) {
  const registry = new Map(extensions.map(e => [e.identifier.value.toLowerCase(), e]));
  const running = new Map();
  let marks = [];
  let attributed;
  let watched = false, update;
  // Rejected promises are only counted: extensions often leave them behind.
  const quiet = new Set();

  /** Extensions that came later. */
  function add(list) {
    for (const extension of list) registry.set(extension.identifier.value.toLowerCase(), extension);
  }

  /** All about the extensions that started, for the page that lists them. */
  function list() {
    send({
      type: 'runtimeInfo',
      extensions: Array.from(running.values(), ({ extension, reported, ...item }) => ({
        ...item, id: extension.identifier.value, version: extension.version, builtin: extension.isBuiltin,
        name: label(extension.displayName || extension.name), host: hosts?.place(extension.identifier.value)?.host,
      })),
    });
  }

  function changed() {
    if (!watched || update) return;
    update = setTimeout(() => {
      update = undefined;
      list();
    }, 200);
    update.unref();
  }

  function publish({ extension, status, event, total, errors }) {
    changed();
    if (!extension.isBuiltin) send({ type: 'extensionRuntime', id: extension.identifier.value,
      status, event, total, errors });
  }

  function entry(id) {
    const key = id.value.toLowerCase();
    if (!running.has(key)) {
      const extension = registry.get(key);
      if (!extension) throw new Error('Unknown extension ' + id.value);
      running.set(key, { extension, status: 'Inactive', errors: 0 });
    }
    return running.get(key);
  }

  function fail(id, error, activation, missing) {
    const item = entry(id);
    if (activation) item.status = 'Activation failed';
    else item.errors++;
    const text = label(error.message);
    const again = item.lastError === text && Date.now() - item.reported < 5000;
    item.lastError = text;
    publish(item);
    // Code - OSS forwards a listener exception to both the extension
    // runtime and MainThreadErrors in the same turn. Keep the attributed
    // notification and suppress only its immediately matching duplicate.
    if (!activation && error.stack) {
      attributed = error;
      setImmediate(() => { if (attributed === error) attributed = undefined; });
    }
    // A timer can fail many times a second.
    if (!activation && (again || quiet.has(error.stack))) return;
    item.reported = Date.now();
    // The window knows more about the other extension, and can offer help.
    if (missing) return send({ type: 'missingExtension', id: id.value, needs: label(missing) });
    const failure = new Error(id.value + ': ' + error.message);
    if (!activation && error.stack) failure.stack = error.stack;
    report(failure);
  }

  /** For Startup Performance: when the host did what, and what extensions took. */
  function startup() {
    send({
      type: 'startupInfo', marks,
      extensions: Array.from(running.values(), ({ extension, startup, load, call, resolve, event, requester }) =>
        ({ id: extension.identifier.value, startup: startup === true, load, call, resolve, event, requester })),
    });
  }

  return {
    add, startup,
    info() {
      watched = true;
      list();
    },
    stuck(id, took) {
      const item = running.get(id.toLowerCase());
      if (item) item.stuck = took;
      changed();
    },
    /** Tells which extensions have no host at all. */
    announce() {
      for (const extension of idle) publish({ extension, errors: 0, status: 'Does not run, because extensions.webWorker is off' });
    },
    /** Another host is gone, with the extensions that it ran. */
    async ended({ name, extensions, code }, restart) {
      const lost = extensions.map(({ identifier }) => running.get(identifier.value.toLowerCase())).filter(Boolean);
      for (const item of lost) {
        item.status = 'Ended with its extension host';
        publish(item);
      }
      const which = lost.length ? ' These extensions were running: ' + lost.map(({ extension }) => extension.identifier.value).join(', ') + '.' : '';
      const choice = await ask(3, `${name} terminated unexpectedly${code ? ' with code ' + code : ''}.${which}`, {},
        [{ handle: 0, title: say('Restart Extension Host') }]);
      if (choice === 0) restart();
    },
    quiet(stack) {
      quiet.add(stack);
      setTimeout(() => quiet.delete(stack), 100).unref();
    },
    unexpected(error) {
      if (quiet.has(error?.stack)) return;
      const previous = attributed;
      attributed = undefined;
      if (previous && previous.stack === error?.stack && previous.message === error?.message) return;
      report(error);
    },
    service: {
      $getExtension: id => registry.get(id.toLowerCase()),
      async $activateExtension(id, reason) {
        const extension = registry.get(id.value.toLowerCase());
        if (!extension || !await ext.ExtHostExtensionService.$activate(extension.identifier, reason)) {
          throw new Error('Unknown extension ' + id.value);
        }
      },
      $onWillActivateExtension(id) {
        const item = entry(id);
        item.status = 'Activating';
        publish(item);
      },
      $onDidActivateExtension(id, loading, calling, resolving, reason) {
        const times = [loading, calling, resolving].map(duration);
        const item = entry(id);
        Object.assign(item, {
          status: 'Active', load: times[0], call: times[1], resolve: times[2],
          total: times.every(Number.isFinite) ? times.reduce((a, b) => a + b, 0) : undefined,
          event: label(reason.activationEvent), requester: label(reason.extensionId?.value), startup: reason.startup,
        });
        publish(item);
      },
      $onExtensionActivationError: (id, error, missing) => fail(id, error, true, missing?.dependency),
      $onExtensionRuntimeError: (id, error) => fail(id, error, false),
      $setPerformanceMarks(snapshot) {
        marks = snapshot.filter(m => m?.name && Number.isFinite(m.startTime)).slice(0, 4096)
          .map(m => ({ name: label(m.name), startTime: m.startTime })).sort((a, b) => a.startTime - b.startTime);
      },
      $asBrowserUri(value) {
        const uri = URI.revive(value);
        // No remote authority is configured for the local desktop host.
        return uri.scheme === Schemas.vscodeRemote ? uri : FileAccess.uriToBrowserUri(uri);
      },
    },
  };
}
