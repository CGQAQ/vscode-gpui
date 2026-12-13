const { EventEmitter } = require('vscode');
const { execFileSync } = require('node:child_process');

// The test starts with a linked worktree and moves HEAD in it.
exports.activate = context => {
  const changed = new EventEmitter(), opened = new EventEmitter(), closed = new EventEmitter();
  context.subscriptions.push(changed, opened, closed);
  const repositories = [];
  const api = {
    repositories, onDidOpenRepository: opened.event, onDidCloseRepository: closed.event,
    getRepository: () => repositories[0],
    openRepository(rootUri) {
      if (!repositories.length) {
        const head = () => execFileSync('git', ['rev-parse', 'HEAD'], {
          cwd: rootUri.fsPath, encoding: 'utf8',
        }).trim();
        const state = {
          HEAD: { type: 0, commit: head() }, onDidChange: changed.event, remotes: [],
          indexChanges: [], workingTreeChanges: [], untrackedChanges: [], mergeChanges: [],
        };
        const repository = { rootUri, state, status() {
          const commit = head();
          if (commit === state.HEAD.commit) return;
          state.HEAD.commit = commit;
          changed.fire();
        } };
        repositories.push(repository);
        opened.fire(repository);
      }
      return repositories[0];
    },
  };
  return { getAPI(version) { if (version === 1) return api; } };
};
