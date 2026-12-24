const most = 1024 * 1024;

/** A picture from an address that an extension gave, such as the face of an author. */
export async function picture(address) {
  const url = typeof address === 'string' && URL.parse(address);
  if (!url || !['https:', 'data:'].includes(url.protocol)) return;
  const { ok, body } = await fetch(url, {
    credentials: 'omit', referrerPolicy: 'no-referrer', signal: AbortSignal.timeout(15_000),
  });
  if (!ok || !body) return;
  const parts = [];
  let size = 0;
  for await (const part of body) {
    size += part.length;
    if (size > most) return;
    parts.push(part);
  }
  return Buffer.concat(parts).toString('base64');
}
