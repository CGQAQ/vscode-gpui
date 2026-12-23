import { existsSync, readFileSync, statSync } from 'node:fs';

/** What grammars and extensions know about the text at one place. */
export function createTokenInspector({ docs, grammars, semanticTokens, send }) {
  return async ({ session, path, version, language, source, line, character }) => {
    const doc = path && docs.get(path);
    const text = doc ? doc.text : source;
    const attempt = async work => {
      try { return await work(); } catch (error) { console.warn(error); }
    };
    const [grammar, tokens] = await Promise.all([
      attempt(() => grammars.inspect(language, text, line, character)),
      doc?.version === version ? attempt(() => semanticTokens.inspect(doc, line, character)) : undefined,
    ]);
    send({ type: 'tokenInfo', session, grammar, color: tokens?.color, semantic: tokens?.semantic });
  };
}

/**
 * The names and sizes of what extensions keep in this window and in all
 * windows. The values stay out of it, they can be private.
 */
export function storedKeys(stateFile, ids) {
  const items = [];
  for (const id of ids) {
    for (const shared of [true, false]) {
      const path = stateFile(shared, id);
      if (!existsSync(path)) continue;
      let keys = [];
      try {
        keys = Object.entries(JSON.parse(readFileSync(path, 'utf8')) ?? {})
          .map(([key, value]) => [key, JSON.stringify(value)?.length ?? 0]);
      } catch (error) { console.warn(error); }
      items.push({ id, shared, path, bytes: statSync(path).size, keys });
    }
  }
  return items;
}
