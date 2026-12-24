import { OutputChannelUpdateMode } from 'vs/workbench/services/output/common/output.js';
import { LogLevel } from 'vs/platform/log/common/log.js';
import { URI } from 'vs/base/common/uri.js';

export const outputCommands = new Map([
  ['workbench.action.showOutputChannels', 'pick'],
  ['workbench.action.output.toggleOutput', 'toggle'],
  ['workbench.output.action.clearOutput', 'clearActive'],
]);

/** Each channel has a command that shows it. */
export const showsChannel = id => id.startsWith('workbench.action.output.show.');

// The time as VS Code writes it into its logs.
function now() {
  const date = new Date();
  const two = value => String(value).padStart(2, '0');
  return date.getFullYear() + '-' + two(date.getMonth() + 1) + '-' + two(date.getDate()) + ' '
    + [date.getHours(), date.getMinutes(), date.getSeconds()].map(two).join(':') + '.' + String(date.getMilliseconds()).padStart(3, '0');
}

// Regular output channels register through MainThreadOutputService. Log
// channels register only through the logger and already have an upstream id.
// Loggers without a level of their own have the one of `base`.
export function createOutput({ ext, send, flushOutput, log, base = LogLevel.Info }) {
  const byResource = new Map();
  const byId = new Map();
  // How many channels each extension made.
  const made = new Map();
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

  function setLevel(channel, level) {
    channel.level = level;
    notify('level', { id: channel.id, level });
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
      const count = (made.get(extension) ?? 0) + 1;
      made.set(extension, count);
      id = `extension-output-${extension}-#${count}-${label}`;
    }
    const level = logger && (logger.logLevel === 'always' ? LogLevel.Trace : logger.logLevel ?? base);
    const own = logger?.logLevel !== undefined;
    const item = { id, resource, logger: !!logger, hidden: !!logger?.hidden, level, own, offset: 0 };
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
      // Without a channel this is about all loggers that have no own level.
      async outputLevel({ id, level }) {
        if (!Number.isInteger(level) || level < LogLevel.Off || level > LogLevel.Error) return;
        if (id === undefined) {
          base = level;
          await ext.ExtHostLogLevelServiceShape.$setLogLevel(level);
          for (const channel of byId.values()) if (channel.logger && !channel.own) setLevel(channel, level);
          return;
        }
        const channel = byId.get(id);
        if (!channel?.logger || channel.hidden) return;
        await ext.ExtHostLogLevelServiceShape.$setLogLevel(level, channel.resource);
        if (byId.get(id) === channel) {
          channel.own = level !== base;
          setLevel(channel, level);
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
              ? now() + ' [' + LogLevel[level].toLowerCase() + '] ' + text + '\n'
              : text;
            if (value) send({ type: 'channelAppend', id: channel.id, offset, text: value });
          }
        },
      },
    },
  };
}
