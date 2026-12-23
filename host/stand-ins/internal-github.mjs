// The part of VS Code's clients for GitHub that profiles need: reading a gist
// without an account, and making one with the account that the user chose.
import * as vscode from 'vscode';

const server = 'https://api.github.com';

async function ask(path, { token, ...init } = {}, headers = {}) {
  const abort = new AbortController();
  const listener = token?.onCancellationRequested(() => abort.abort());
  try {
    const response = await fetch(server + path, {
      ...init, signal: abort.signal, headers: { accept: 'application/vnd.github+json', ...headers },
    });
    if (!response.ok) throw new Error(`GitHub answered with status ${response.status}.`);
    return await response.json();
  } catch (error) {
    throw token?.isCancellationRequested ? new vscode.CancellationError() : error;
  } finally { listener?.dispose(); }
}

const gist = data => ({
  id: data.id, htmlUrl: vscode.Uri.parse(data.html_url),
  files: Object.values(data.files ?? {}).map(file => ({
    name: file.filename, content: file.content, truncated: !!file.truncated, isBinary: file.encoding === 'base64',
  })),
});

const read = headers => async (id, token) => gist(await ask('/gists/' + encodeURIComponent(id), { token }, headers));

export async function getAnonymousClient() {
  return { gists: { get: read() }, dispose() {} };
}

export async function getClient(sessionId) {
  const session = await vscode.authentication.getSession('github', ['gist', 'user:email'], { silent: true });
  if (session?.id !== sessionId) throw new Error('This GitHub account is not signed in any more.');
  const headers = { authorization: `Bearer ${session.accessToken}` };
  return {
    gists: {
      get: read(headers),
      create: async (body, token) =>
        gist(await ask('/gists', { token, method: 'POST', body: JSON.stringify(body) }, headers)),
    },
    dispose() {},
  };
}
