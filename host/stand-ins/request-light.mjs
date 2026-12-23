// Requests with the "fetch" of the extension host, which follows the settings
// for proxies and certificates. Failures look like the ones of "request-light".
export function configure() {}

export async function xhr({ url, type = 'GET', headers = {}, data, timeout = 30_000 }) {
  let response;
  try {
    response = await fetch(url, { method: type, headers, body: data, signal: AbortSignal.timeout(timeout) });
  } catch (error) {
    throw { status: 500, responseText: `Unable to connect to ${url}. ${error.cause?.message ?? error.message}` };
  }
  const body = new Uint8Array(await response.arrayBuffer());
  const answer = {
    status: response.status, headers: Object.fromEntries(response.headers), body, responseText: new TextDecoder().decode(body),
  };
  if (response.ok) return answer;
  throw answer;
}

export const getErrorStatusDescription = status => `Status ${status}`;
