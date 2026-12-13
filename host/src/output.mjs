import { OutputChannelUpdateMode } from 'vs/workbench/services/output/common/output.js';
import { LogLevel } from 'vs/platform/log/common/log.js';
import { URI } from 'vs/base/common/uri.js';

export const outputCommands = new Map([
  ['workbench.action.showOutputChannels', 'pick'],
  ['workbench.action.output.toggleOutput', 'toggle'],
  ['workbench.output.action.clearOutput', 'clearActive'],
]);

// Regular output channels register through MainThreadOutputService. Log
// channels register only through the logger and already have an upstream id.
export function createOutput({ ext, send, flushOutput, log }) {
  const byResource = new Map();
  const byId = new Map();
  let next = 0;
  const notify = (op, fields) => send({ type: 'outputChannel', op, ...fields });
  const key = resource => URI.revive(resource).toString();
  const find = resource => byResource.get(key(resource));

  function dispose(id) {
    const channel = byId.get(id);
    if (!channel) return;
    byResource.delete(key(channel.resource));
    byId.delete(id);
    notify('dispose', { id });
  }

  function visibility(channel, visible) {
    if (!channel?.logger || channel.hidden === !visible) return;
    channel.hidden = !visible;
    notify('visibility', { id: channel.id, visible });
  }

  function register(label, resource, extension, language, logger) {
    const existing = find(resource);
    if (existing) {
      if (logger) visibility(existing, !logger.hidden);
      return existing.id;
    }
    let id = logger?.id;
    if (id && byId.has(id)) throw new Error('Duplicate log channel ID ' + id);
    if (!id) {
      do { id = 'output:' + ++next; } while (byId.has(id));
    }
    const level = logger && (logger.logLevel === 'always' ? LogLevel.Trace : logger.logLevel ?? LogLevel.Info);
    const item = { id, resource, logger: !!logger, hidden: !!logger?.hidden, level, offset: 0 };
    byResource.set(key(resource), item);
    byId.set(id, item);
    notify('register', { id, label, extension, language, level, hidden: item.hidden || undefined });
    return id;
  }

  function registerLog(resource, options) {
    register(options.name || options.id, resource, options.extensionId ?? '', 'log', options);
  }

  return {
    events: {
      visibleOutput({ id }) {
        const channel = byId.get(id);
        return ext.ExtHostOutputService.$setVisibleChannel(channel && !channel.hidden ? id : null);
      },
      async outputLevel({ id, level }) {
        const channel = byId.get(id);
        if (!channel?.logger || channel.hidden || !Number.isInteger(level) || level < LogLevel.Off || level > LogLevel.Error) return;
        await ext.ExtHostLogLevelServiceShape.$setLogLevel(level, channel.resource);
        if (byId.get(id) === channel) {
          channel.level = level;
          notify('level', { id, level });
        }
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
          // Ordinary Output channels first create a private raw transport.
          // Their visible registration comes from MainThreadOutputService.
          if (options?.extensionId && options.id) registerLog(resource, options);
        },
        $registerLogger(options) { registerLog(options.resource, options); },
        $setVisibility(resource, visible) { visibility(find(resource), visible); },
        $flush(resource) {
          const channel = find(resource);
          if (!channel) return;
          // Overlapping flushes at the same position share one drain.
          if (channel.drain && channel.flushing === channel.offset) return channel.drain;
          channel.flushing = channel.offset;
          const drain = flushOutput().finally(() => {
            if (channel.drain === drain) channel.drain = undefined;
          });
          channel.drain = drain;
          return drain;
        },
        $deregisterLogger(resource) { dispose(find(resource)?.id); },
        $log(resource, entries) {
          const channel = find(resource);
          for (const [level, text] of entries) {
            if (!channel) {
              if (level >= LogLevel.Warning) log(text);
              continue;
            }
            if (channel.logger && (channel.level === LogLevel.Off || level < channel.level)) continue;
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
