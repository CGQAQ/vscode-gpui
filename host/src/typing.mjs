// Code OSS lets an extension register these over the built-in commands. Typed
// text then goes to the extension, which can still call the default: version.
export const overridable = new Set([
  'type', 'replacePreviousChar', 'compositionType', 'compositionStart', 'compositionEnd', 'paste', 'cut',
]);

export function createTyping({ extensions, commands, activate, execute, contributed, send }) {
  // An extension may wait for the first key before it starts.
  const wanted = list => list.flatMap(extension => extension.activationEvents ?? [])
    .filter(event => event.startsWith('onCommand:')).map(event => event.slice('onCommand:'.length))
    .filter(id => overridable.has(id));
  const waiting = new Set(wanted(extensions));
  let published = '', changed;
  let queue = Promise.resolve();

  function publish() {
    const ids = [...overridable].filter(id => commands.has(id) || waiting.has(id));
    if (published === (published = ids.join())) return;
    send({ type: 'typingOverrides', ids });
  }

  // Keys must arrive in order, but as in Code OSS a slow extension does not
  // hold back the next key. Its work goes into `running`.
  async function start(id, args, running) {
    if (!overridable.has(id)) throw new Error('Unknown typing command ' + id);
    if (waiting.has(id)) {
      await activate('onCommand:' + id);
      waiting.delete(id);
      publish();
    }
    if (!commands.has(id)) return execute(id, args);
    const done = contributed(id, args);
    done.catch(() => {});
    running.push(done);
  }

  return {
    /** Extensions that came later. */
    add(list) {
      for (const id of wanted(list)) waiting.add(id);
      publish();
    },
    publish,
    /** Whether an extension answers this command in place of the editor. */
    owns: id => overridable.has(id) && commands.has(id),
    /** Extensions register these together, so publish them together too. */
    registered(id) {
      if (!overridable.has(id) || changed) return;
      changed = setImmediate(() => { changed = undefined; publish(); });
    },
    /** Run the commands for one key, after those of the keys before it. */
    async typed({ commands: list }) {
      const running = [];
      const turn = queue.then(async () => {
        for (const [id, args] of list) await start(id, args, running);
      });
      queue = turn.catch(() => {});
      await turn;
      await Promise.all(running);
    },
  };
}
