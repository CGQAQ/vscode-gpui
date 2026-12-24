// Tells the extension that opened the page.
const { postMessage } = acquireVsCodeApi();

exports.tell = row => postMessage(row);
exports.begin = () => { };
exports.lost = act => addEventListener('unhandledrejection', event => act(event.reason));
