// Bundled classic worker. Count across requests so the probe detects a reload.
let jobs = 0;
self.onmessage = ({ data }) => {
  if (typeof document !== 'undefined' || typeof acquireVsCodeApi !== 'undefined' ||
      !(data instanceof Uint8Array) || data.byteOffset !== 1 || data.length !== 2) {
    self.postMessage({ error: 'Expected a transferred view in a dedicated worker' });
    return;
  }
  data[0] += ++jobs;
  self.postMessage({ jobs, data }, [data.buffer]);
};
