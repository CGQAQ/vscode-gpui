/** Names that extensions add to `window.title` with `registerWindowTitleVariable`. */
export function createTitleVariables(send) {
  const names = new Map();
  let context;
  let sent = '{}';

  function publish() {
    if (!names.size) return;
    const values = {};
    for (const [key, name] of names) {
      const value = context?.getValue(key);
      // The title shows text, and nothing for a number or a switch.
      if (value && typeof value === 'string') values[name] = value;
    }
    const next = JSON.stringify(values);
    if (next === sent) return;
    sent = next;
    send({ type: 'titleVariables', values });
  }

  return {
    register(name, key) {
      if (typeof name !== 'string' || typeof key !== 'string' || names.has(key)) return;
      names.set(key, name);
      publish();
    },
    refresh(next) {
      context = next;
      publish();
    },
  };
}
