// Extensions may ask whether the connection costs by volume. The editor knows.
export function createMetered({ ext, env = process.env }) {
  const api = ext.ExtHostMeteredConnection, first = env.CODE_GPUI_METERED === '1';
  delete env.CODE_GPUI_METERED;
  return {
    start() { return api.$initializeIsConnectionMetered(first); },
    changed({ value }) { if (typeof value === 'boolean') return api.$onDidChangeIsConnectionMetered(value); },
  };
}
