import './proxy-probe.mjs';

// No HTTP or DNS. Let Code - OSS wrap a terminal fetch that only returns
// synthetic response streams, including a stream blocked until cancellation.
globalThis.downloadAttempts = 0;
globalThis.offlineDownload = globalThis.fetch = async (input, options) => {
  globalThis.downloadAttempts++;
  const url = new URL(input);
  if (url.origin !== 'https://example.invalid' || options.credentials !== 'omit' ||
      options.redirect !== 'error' || !options.signal || url.hash || url.search !== '?private-query=1') {
    throw new Error('Unexpected download request');
  }
  switch (url.pathname.split('/')[1]) {
    case 'ok': return new Response(new Uint8Array([0, 255, 13, 10]));
    case 'failure': throw new Error('private-error ' + url);
    case 'redirect': return new Response('private-body', { status: 302, headers: { location: 'https://other.invalid' } });
    case 'status': return new Response('private-body', { status: 403 });
    case 'truncated': return new Response('private-body', { headers: { 'content-length': '200' } });
    case 'oversized': return new Response('private-body', { headers: { 'content-length': String(17 * 1024 * 1024) } });
    case 'overflow': {
      let remaining = 17;
      return new Response(new ReadableStream({
        pull(controller) {
          if (remaining--) controller.enqueue(new Uint8Array(1024 * 1024));
          else controller.close();
        },
      }));
    }
    case 'wait': return new Response(new ReadableStream({
      start(controller) {
        controller.enqueue(new Uint8Array([1, 2, 3]));
        globalThis.startedDownload();
      },
    }));
    default: throw new Error('Unexpected fixture path');
  }
};
