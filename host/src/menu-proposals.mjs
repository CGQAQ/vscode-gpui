import { editorProposals } from './editor-menus.mjs';
import { reviewProposals } from './review-menus.mjs';

/** Menus that need a proposal (menusExtensionPoint.ts). */
const proposals = new Map([
  ...reviewProposals, ...editorProposals,
  ['debug/createConfiguration', 'contribDebugCreateConfiguration'],
  ['scm/repositories/title', 'contribSourceControlTitleMenu'],
  ['scm/inputBox', 'contribSourceControlInputBoxMenu'],
  ['scm/history/title', 'contribSourceControlHistoryTitleMenu'],
  ['scm/historyItem/context', 'contribSourceControlHistoryItemMenu'],
  ['scm/historyItemRef/context', 'contribSourceControlHistoryItemMenu'],
  ['scm/artifactGroup/context', 'contribSourceControlArtifactGroupMenu'],
  ['scm/artifact/context', 'contribSourceControlArtifactMenu'],
  ['viewContainer/title', 'contribViewContainerTitle'],
  ['titleBar', 'contribTitleBar'],
  ['notebook/kernelSource', 'notebookKernelSource'],
  ['editor/inlineCompletions/actions', 'inlineCompletionsAdditions'],
  ['mergeEditor/result/title', 'contribMergeEditorMenus'],
  ['multiDiffEditor/content', 'contribEditorContentMenu'],
  ['diffEditor/gutter/hunk', 'contribDiffEditorGutterToolBarMenus'],
  ['diffEditor/gutter/selection', 'contribDiffEditorGutterToolBarMenus'],
]);

/** The entries of a manifest that count. */
export function allowedEntries(name, entries, extension) {
  const proposal = proposals.get(name);
  if (proposal && !extension.enabledApiProposals?.includes(proposal)) return [];
  // This place is only for the title of Run and Debug.
  return name === 'viewContainer/title'
    ? entries.filter(entry => entry?.when?.includes('viewContainer == workbench.view.debug')) : entries;
}
