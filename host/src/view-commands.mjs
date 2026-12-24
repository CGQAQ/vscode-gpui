// Commands that VS Code has for each of its own views and containers.
const views = [
  'workbench.explorer.openEditorsView', 'outline', 'timeline', 'workbench.debug.welcome', 'workbench.debug.variablesView',
  'workbench.debug.watchExpressionsView', 'workbench.debug.callStackView', 'workbench.debug.breakPointsView',
  'workbench.scm.repositories', 'workbench.scm.history', 'workbench.panel.markers.view', 'workbench.panel.output',
  'workbench.panel.repl.view', 'terminal', '~remote.forwardedPorts', 'workbench.panel.comments', 'workbench.panel.tasks',
  'workbench.panel.testResults.view', 'refactorPreview',
];
const containers = [
  'workbench.view.explorer', 'workbench.view.search', 'workbench.view.scm', 'workbench.view.debug',
  'workbench.view.extensions', 'workbench.view.extension.test', 'workbench.panel.markers', 'workbench.panel.output',
  'workbench.panel.repl', 'terminal', '~remote.forwardedPortsContainer', 'workbench.panel.comments', 'workbench.panel.tasks',
  'workbench.panel.testResults', 'refactorPreview',
];
const operations = ['open', 'focus', 'toggleVisibility', 'removeView', 'resetViewLocation'];
const reset = '.resetViewContainerLocation';

/** The containers of extensions have this command too. */
export const resetsContainer = id => id.endsWith(reset);

export const viewCommands = [
  'vscode.moveViews', ...containers.map(id => id + reset),
  ...views.flatMap(id => operations.map(name => id + '.' + name)),
].filter(id => id !== 'timeline.focus'); // timeline.mjs has this one.
