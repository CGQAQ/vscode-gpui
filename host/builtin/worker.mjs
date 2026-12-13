import { parentPort } from 'node:worker_threads';
import { TextDocument } from 'vscode-languageserver-textdocument';

// LSP and the VS Code API both index UTF-16 positions. Keep offsets on the
// exact unsaved text, including CRLFs, for the whole lifetime of a request.
export function serve(execute) {
  parentPort.on('message', async job => {
    const dependencies = new Set();
    try {
      const document = TextDocument.create(job.uri, job.languageId, job.version, job.text);
      const result = await execute(document, job, dependencies);
      parentPort.postMessage({ result, dependencies });
    } catch {
      parentPort.postMessage({ dependencies });
    }
  });
}
