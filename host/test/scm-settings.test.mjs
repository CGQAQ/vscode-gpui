import assert from 'node:assert/strict';
import { writeFileSync } from 'node:fs';
import { join } from 'node:path';
import test from 'node:test';
import { launch, project } from './helpers.mjs';

function run(t, p, activate) {
  writeFileSync(join(p.dir, 'package.json'), JSON.stringify({
    name: 'scm-settings', publisher: 'local', version: '1.0.0', engines: { vscode: '^1.110.0' },
    main: 'test.cjs', activationEvents: ['*'],
  }));
  writeFileSync(join(p.dir, 'test.cjs'), "const v = require('vscode'); exports.activate = " + activate.toString());
  return launch(t, p, p.dir);
}

test('settings of changed lines have the defaults of VS Code', async t => {
  const h = await run(t, project(t), async () => {
    const { diffDecorations, ...rest } = v.workspace.getConfiguration('scm');
    const names = Object.keys(rest).filter(name => name.startsWith('diffDecorations'));
    const defaults = Object.fromEntries(names.map(name => [name, v.workspace.getConfiguration('scm').inspect(name).defaultValue]));
    await v.window.showInformationMessage(JSON.stringify({ diffDecorations, ...defaults }));
  });
  assert.deepEqual(await h.message(), {
    diffDecorations: 'all', diffDecorationsGutterWidth: 3, diffDecorationsGutterVisibility: 'always',
    diffDecorationsGutterAction: 'diff', diffDecorationsGutterPattern: { added: false, modified: true },
    diffDecorationsIgnoreTrimWhitespace: 'false',
  });
  await h.stop();
});

test('settings of the Source Control view have the defaults of VS Code', async t => {
  const expected = {
    defaultViewMode: 'list', defaultViewSortKey: 'path', compactFolders: true, autoReveal: true,
    alwaysShowActions: false, alwaysShowRepositories: false, countBadge: 'all', providerCountBadge: 'hidden',
    showActionButton: true, inputMinLineCount: 1, inputMaxLineCount: 10, inputFontFamily: 'default', inputFontSize: 13,
    'repositories.sortOrder': 'discovery time', 'repositories.selectionMode': 'multiple', 'repositories.visible': 10, 'repositories.explorer': false,
    'graph.pageOnScroll': true, 'graph.pageSize': 50, 'graph.badges': 'filter',
    'graph.showIncomingChanges': true, 'graph.showOutgoingChanges': true,
    'workingSets.enabled': false, 'workingSets.default': 'current',
  };
  const p = project(t);
  writeFileSync(join(p.dir, 'names.json'), JSON.stringify(Object.keys(expected)));
  const h = await run(t, p, async () => {
    const config = v.workspace.getConfiguration('scm');
    const names = require('./names.json');
    const defaults = Object.fromEntries(names.map(name => [name, config.inspect(name)?.defaultValue]));
    await v.window.showInformationMessage(JSON.stringify(defaults));
  });
  assert.deepEqual(await h.message(), expected);
  await h.stop();
});

test('settings of Git have the defaults of its extension', async t => {
  const expected = {
    untrackedChanges: 'mixed', countBadge: 'all', openDiffOnClick: true, showInlineOpenFileAction: true,
    // Here the merge editor is on at first, and the extension leaves it off.
    mergeEditor: true,
    alwaysShowStagedChangesResourceGroup: false, showCommitInput: true, closeDiffOnOperation: false,
    enableSmartCommit: false, smartCommitChanges: 'all', suggestSmartCommit: true, promptToSaveFilesBeforeCommit: 'always',
    postCommitCommand: 'none', rememberPostCommitCommand: false, confirmSync: true, enableCommitSigning: false,
    alwaysSignOff: false, requireGitUserConfig: true, allowNoVerifyCommit: false, confirmNoVerifyCommit: true,
    confirmEmptyCommits: true, 'diagnosticsCommitHook.enabled': false, 'diagnosticsCommitHook.sources': { '*': 'error' },
    inputValidation: false, inputValidationLength: 72, inputValidationSubjectLength: 50, discardUntrackedChangesToTrash: true,
    checkoutType: ['local', 'remote', 'tags'], branchSortOrder: 'committerdate', showReferenceDetails: true,
    commitShortHashLength: 7, pullBeforeCheckout: false, branchPrefix: '', branchValidationRegex: '', branchWhitespaceChar: '-',
    'branchRandomName.enable': false, 'branchRandomName.dictionary': ['adjectives', 'animals'], pruneOnFetch: false,
    fetchOnPull: false, pullTags: true, replaceTagsWhenPull: false, autoStash: false, ignoreRebaseWarning: false,
    rebaseWhenSync: false, followTagsWhenSync: false, showPushSuccessNotification: false, allowForcePush: false,
    confirmForcePush: true, useForcePushWithLease: true, useForcePushIfIncludes: true, promptToSaveFilesBeforeStash: 'always',
    useCommitInputAsStashMessage: false, autofetch: false, autofetchPeriod: 180, branchProtection: [],
    branchProtectionPrompt: 'alwaysPrompt', enableStatusBarSync: true,
    showActionButton: { commit: true, publish: true, sync: true },
    enabled: true, path: null, autorefresh: true, 'decorations.enabled': true, defaultBranchName: 'main',
    defaultCloneDirectory: null, openAfterClone: 'prompt', autoRepositoryDetection: true, repositoryScanMaxDepth: 1,
    repositoryScanIgnoredFolders: ['node_modules'], scanRepositories: [], ignoredRepositories: [], detectSubmodules: true,
    detectSubmodulesLimit: 10, detectWorktrees: false, detectWorktreesLimit: 50, openRepositoryInParentFolders: 'prompt',
    useEditorAsCommitInput: true, verboseCommit: false, useIntegratedAskPass: true, terminalAuthentication: true,
    terminalGitEditor: false, statusLimit: 10000, ignoreLimitWarning: false, similarityThreshold: 50,
    optimisticUpdate: true, showProgress: true, supportCancellation: false, commandsToLog: [],
    'timeline.date': 'committed', 'timeline.showAuthor': true, 'timeline.showUncommitted': false,
  };
  const p = project(t);
  writeFileSync(join(p.dir, 'names.json'), JSON.stringify(Object.keys(expected)));
  const h = await run(t, p, async () => {
    const config = v.workspace.getConfiguration('git');
    const names = require('./names.json');
    const defaults = Object.fromEntries(names.map(name => [name, config.inspect(name)?.defaultValue]));
    await v.window.showInformationMessage(JSON.stringify(defaults));
  });
  assert.deepEqual(await h.message(), expected);
  await h.stop();
});

test('commands of Git learn the file or the repository that they are for', async t => {
  const h = await run(t, project(t), async () => {
    const uri = v.Uri.file('/work/a.txt');
    for (const arg of [uri, [uri], { resourceUri: uri }, { rootUri: uri }]) await v.commands.executeCommand('git.stage', arg);
    await v.commands.executeCommand('git.commit');
    await v.commands.executeCommand('git.checkout', { rootUri: uri }, 'topic');
  });
  const file = arg => (arg?.resourceUri ?? arg?.rootUri ?? arg?.[0] ?? arg)?.fsPath?.replaceAll('\\', '/');
  for (let count = 0; count < 4; count++) {
    const request = await h.next('nativeCommand');
    assert.deepEqual([request.id, file(request.arg)], ['git.stage', '/work/a.txt']);
    h.result(request, null);
  }
  const request = await h.next('nativeCommand');
  assert.deepEqual([request.id, request.arg, request.text], ['git.commit', undefined, undefined]);
  h.result(request, null);
  const checkout = await h.next('nativeCommand');
  assert.deepEqual([checkout.id, file(checkout.arg), checkout.text], ['git.checkout', '/work/a.txt', 'topic']);
  h.result(checkout, null);
  await h.stop();
});

const commands = {
  'Git for files and commits': [
    ...['stage', 'stageAll', 'stageAllTracked', 'stageAllUntracked', 'stageAllMerge', 'stageSelectedRanges', 'unstage',
      'unstageAll', 'unstageSelectedRanges', 'clean', 'cleanAll', 'cleanAllTracked', 'cleanAllUntracked', 'revertSelectedRanges',
      'commit', 'commitStaged', 'commitAll', 'commitEmpty', 'commitAmend', 'commitSigned', 'commitStagedAmendNoVerify',
      'undoCommit', 'restoreCommitTemplate', 'diff.stageHunk', 'diff.stageSelection'].map(id => 'git.' + id),
  ],
  'Git for branches, remotes and stashes': [
    'checkout', 'checkoutDetached', 'branch', 'branchFrom', 'renameBranch', 'deleteBranch', 'deleteRemoteBranch', 'merge',
    'mergeAbort', 'rebase', 'rebaseAbort', 'cherryPick', 'cherryPickAbort', 'createTag', 'deleteTag', 'deleteRemoteTag',
    'addRemote', 'removeRemote', 'fetch', 'fetchPrune', 'fetchAll', 'pull', 'pullRebase', 'pullFrom', 'push', 'pushForce',
    'pushTo', 'pushToForce', 'pushTags', 'pushWithTags', 'pushWithTagsForce', 'sync', 'syncRebase', 'publish', 'stash',
    'stashStaged', 'stashIncludeUntracked', 'stashPop', 'stashPopLatest', 'stashApply', 'stashApplyLatest', 'stashDrop',
    'stashDropAll', 'stashView',
  ].map(id => 'git.' + id),
  'the comparison below changed lines': [
    'editor.action.dirtydiff.next', 'editor.action.dirtydiff.previous', 'closeQuickDiff', 'toggleQuickDiffWidgetFocus',
  ],
  'the Source Control view': [
    ...['setListViewMode', 'setTreeViewMode', 'setListViewModeNavigation', 'setTreeViewModeNavigation', 'setSortKey.name',
      'setSortKey.path', 'setSortKey.status', 'collapseAll', 'focusNextInput', 'focusPreviousInput',
      'focusNextResourceGroup', 'focusPreviousResourceGroup'].map(id => 'workbench.scm.action.' + id),
    ...['acceptInput', 'clearInput', 'clearValidation', 'viewNextCommit', 'viewPreviousCommit', 'forceViewNextCommit',
      'forceViewPreviousCommit'].map(id => 'scm.' + id),
  ],
  repositories: [
    ...['openRepository', 'close', 'closeOtherRepositories', 'reopenClosedRepositories', 'openRepositoriesInParentFolders',
      'manageUnsafeRepositories'].map(id => 'git.' + id),
    'scm.setActiveProvider', 'scm.openInTerminal', 'scm.openInIntegratedTerminal',
    ...['discoveryTime', 'name', 'path'].map(key => 'workbench.scm.action.repositories.setSortKey.' + key),
  ],
  'the graph': [
    'workbench.scm.history.focus', 'git.copyCommitId', 'git.copyCommitMessage',
    ...['pickHistoryItemRefs', 'revealCurrentHistoryItem', 'refresh', 'setListViewMode', 'setTreeViewMode']
      .map(id => 'workbench.scm.action.graph.' + id),
  ],
};
for (const [name, ids] of Object.entries(commands)) {
  test('extensions find and run the commands of ' + name, async t => {
    const p = project(t);
    writeFileSync(join(p.dir, 'ids.json'), JSON.stringify(ids));
    const h = await run(t, p, async () => {
      const ids = require('./ids.json');
      const all = await v.commands.getCommands(true);
      await v.window.showInformationMessage(JSON.stringify(ids.filter(id => !all.includes(id))));
      for (const id of ids) await v.commands.executeCommand(id);
      await v.window.showInformationMessage(JSON.stringify('done'));
    });
    assert.deepEqual(await h.message(), []);
    for (const id of ids) {
      const request = await h.next('nativeCommand');
      assert.equal(request.id, id);
      h.result(request, null);
    }
    assert.equal(await h.message(), 'done');
    await h.stop();
  });
}
