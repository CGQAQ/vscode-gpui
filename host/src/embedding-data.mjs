// Validate before Code - OSS serializes the arguments and provider results.
// Keep arbitrary provider properties, sparse vectors and non-finite values
// out of the RPC payload.
export function embeddingModel(id) {
  if (typeof id !== 'string' || !id.trim() || id.length > 256 || !id.isWellFormed() || /[\p{C}\p{Zl}\p{Zp}]/u.test(id)) {
    throw new Error('Invalid embedding model identifier.');
  }
  return id;
}

export function embeddingInput(input) {
  if (!Array.isArray(input) || input.length > 256) throw new Error('Expected up to 256 text inputs.');
  const texts = [];
  let bytes = 0;
  for (let i = 0, n = input.length; i < n; i++) {
    const text = input[i];
    if (typeof text !== 'string' || !text.isWellFormed()) throw new Error('Expected text for embeddings.');
    bytes += Buffer.byteLength(text);
    if (bytes > 1024 * 1024) throw new Error('Embedding input exceeds 1 MiB.');
    texts.push(text);
  }
  return { texts, bytes };
}

export function embeddingResult(result, count, legacy) {
  if (!Array.isArray(result) || result.length !== count) throw new Error('Unexpected embedding count.');
  const rows = [];
  let dimensions;
  for (let i = 0; i < count; i++) {
    const row = result[i];
    const values = legacy ? row : row?.values;
    dimensions ??= values?.length;
    if (!Array.isArray(values) || !dimensions || values.length !== dimensions ||
        dimensions > 65_536 || dimensions * count > 1_048_576) throw new Error('Invalid embedding dimensions.');
    const copy = [];
    for (let i = 0; i < dimensions; i++) {
      const value = values[i];
      if (!Number.isFinite(value)) throw new Error('Invalid embedding value.');
      copy.push(value);
    }
    rows.push(legacy ? copy : { values: copy });
  }
  return rows;
}
