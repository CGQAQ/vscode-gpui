import './proxy-probe.mjs';

// Exercise the real Code - OSS fetch patch with a terminal transport that
// never creates a socket, performs DNS, or sees a live server.
globalThis.offlineFetch = globalThis.fetch = async (_url, init) => {
  init?.signal?.throwIfAborted();
  if (init?.headers?.fail) throw new TypeError('Offline transport failed');
  return new Response(init?.dispatcher?.constructor.name ?? 'No dispatcher');
};
