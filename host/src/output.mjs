import { OutputChannelUpdateMode } from 'vs/workbench/services/output/common/output.js';
import { LogLevel } from 'vs/platform/log/common/log.js';

export const outputCommands = new Map([
  ['workbench.action.showOutputChannels', 'pick'],
  ['workbench.action.output.toggleOutput', 'toggle'],
  ['workbench.output.action.clearOutput', 'clearActive'],
]);

// Regular output channels register through MainThreadOutputService. Log
// channels register only through the logger and already have an upstream id.
export function createOutput({ ext, send, log }) {
  const byResource = new Map();
  const byId = new Map();
  let next = 0;
  const notify = (op, fields) => send({ type: 'outputChannel', op, ...fields });

  function dispose(id) {
    const channel = byId.get(id);
    if (!channel) return;
    byResource.delete(channel.resource.path);
    byId.delete(id);
    notify('dispose', { id });
  }

  function register(label, resource, extension, language, logger) {
    const id = logger?.id ?? 'output:' + ++next;
    dispose(id);
    const item = { id, resource, logger: !!logger, offset: 0 };
    byResource.set(resource.path, item);
    byId.set(id, item);
    notify('register', { id, label, extension, language, level: logger && (logger.logLevel ?? LogLevel.Info) });
    return id;
  }

  return {
    events: {
      visibleOutput({ id }) {
        return ext.ExtHostOutputService.$setVisibleChannel(byId.has(id) ? id : null);
      },
      async outputLevel({ id, level }) {
        const channel = byId.get(id);
        if (!channel?.logger || !Number.isInteger(level) || level < LogLevel.Off || level > LogLevel.Error) return;
        await ext.ExtHostLogLevelServiceShape.$setLogLevel(level, channel.resource);
        if (byId.get(id) === channel) notify('level', { id, level });
      },
    },
    services: {
      MainThreadOutputService: {
        $register: (label, resource, language, extension) => register(label, resource, extension, language),
        $dispose: dispose,
        $reveal: (id, preserveFocus) => notify('show', { id, preserveFocus }),
        $close: id => notify('hide', { id }),
        $update(id, mode, till) {
          // Replace is sent *after* logging the replacement. The byte offset
          // is in the raw stream, excluding timestamps and severity labels.
          if (mode === OutputChannelUpdateMode.Clear || mode === OutputChannelUpdateMode.Replace) {
            notify('truncate', { id, till });
          }
        },
      },
      MainThreadLogger: {
        $createLogger(resource, options) {
          if (options?.extensionId && options.name && options.id) {
            register(options.name, resource, options.extensionId, 'log', options);
          }
        },
        $registerLogger() {}, $flush() {}, $setVisibility() {},
        $deregisterLogger(resource) { dispose(byResource.get(resource.path)?.id); },
        $log(resource, entries) {
          const channel = byResource.get(resource.path);
          for (const [level, text] of entries) {
            if (!channel) {
              if (level >= LogLevel.Warning) log(text);
              continue;
            }
            const offset = channel.offset;
            channel.offset += Buffer.byteLength(text);
            const value = channel.logger
              ? new Date().toISOString() + ' [' + LogLevel[level].toLowerCase() + '] ' + text + '\n'
              : text;
            if (value) send({ type: 'channelAppend', id: channel.id, offset, text: value });
          }
        },
      },
    },
  };
}
