import { FileAccess, Schemas } from 'vs/base/common/network.js';
import { URI } from 'vs/base/common/uri.js';

const duration = value => Number.isFinite(value) && value >= 0 ? Math.round(value) : undefined;
const ms = value => value === undefined ? 'Unavailable' : value + ' ms';
const label = value => String(value ?? '').replace(/[\r\n\t]/g, ' ').slice(0, 512);

// Keep diagnostics local to this extension host. Activation errors can arrive
// before "will" for a failed dependency. A successful $activate reply alone
// means only that the identifier was recognized.
export function createExtensionRuntime({ extensions, ext, request, send, report }) {
  const registry = new Map(extensions.map(e => [e.identifier.value.toLowerCase(), e]));
  const running = new Map();
  let marks = [];
  let attributed;

  function publish({ extension, status, event, total, errors }) {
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

  function fail(id, error, activation) {
    const item = entry(id);
    if (activation) item.status = 'Activation failed';
    else item.errors++;
    item.lastError = label(error.message);
    publish(item);
    const failure = new Error(id.value + ': ' + error.message);
    // Code - OSS forwards a listener exception to both the extension
    // runtime and MainThreadErrors in the same turn. Keep the attributed
    // notification and suppress only its immediately matching duplicate.
    if (!activation && error.stack) {
      failure.stack = error.stack;
      attributed = error;
      setImmediate(() => { if (attributed === error) attributed = undefined; });
    }
    report(failure);
  }

  async function pick(placeholder, items) {
    if (!items.length) {
      send({ type: 'message', level: 'info', text: 'No extensions have activated yet.' });
      return;
    }
    const { ok, value } = await request({
      type: 'pick', title: placeholder, placeholder: 'Filter by name or detail',
      items: items.map((item, handle) => ({ ...item, handle })),
      options: { active: 0, matchDescription: true, matchDetail: true, keepOrder: true },
    });
    return ok && Number.isSafeInteger(value) ? value : undefined;
  }

  async function showRuntime() {
    const list = [...running.values()].sort((a, b) =>
      (b.total ?? -1) - (a.total ?? -1) || a.extension.identifier.value.localeCompare(b.extension.identifier.value));
    const index = await pick('Running Extensions', list.map(item => ({
      label: label(item.extension.displayName || item.extension.name),
      description: item.extension.identifier.value,
      detail: [item.status, item.total === undefined ? undefined : ms(item.total), item.event,
        item.errors && item.errors + (item.errors === 1 ? ' runtime error' : ' runtime errors')].filter(Boolean).join(' · '),
    })));
    const item = list[index];
    if (!item) return;
    const rows = [
      ['Status', item.status], ['Version', item.extension.version],
      ['Activation event', item.event], ['Requested by', item.requester],
      ['Startup', item.startup == null ? undefined : item.startup ? 'Yes' : 'No'],
      ['Code loading', ms(item.load)], ['Activate call', ms(item.call)], ['Promise resolution', ms(item.resolve)],
      ['Runtime errors', String(item.errors)], ['Last error', item.lastError],
    ];
    await pick(item.extension.identifier.value, rows.filter(([, value]) => value)
      .map(([label, description]) => ({ label, description })));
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
    startup,
    unexpected(error) {
      const previous = attributed;
      attributed = undefined;
      if (previous && previous.stack === error?.stack && previous.message === error?.message) return;
      report(error);
    },
    commands: new Map([
      ['workbench.action.showRuntimeExtensions', showRuntime],
    ]),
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
      $onExtensionActivationError: (id, error) => fail(id, error, true),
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
