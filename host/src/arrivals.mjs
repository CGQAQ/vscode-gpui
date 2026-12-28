// Extensions that come while the others run. Most can start at once. What
// is asked for only once, when the host starts, needs all of them together.
import { checkActivateWorkspaceContainsExtension } from 'vs/workbench/services/extensions/common/workspaceContains.js';
import { extensionKinds } from './apart/places.mjs';

/** What a manifest can have that is only read at a start. */
export const readOnce = {
  contributions: ['debugVisualizers', 'languageModelChatProviders', 'linkPresentationProviders', 'localizations', 'mcpServerDefinitionProviders',
    'remoteHelp', 'resourceLabelFormatters', 'speechProviders', 'statusBarItems', 'terminalQuickFixes'],
  proposals: ['aiRelatedInformation', 'aiSettingsSearch', 'aiTextSearchProvider', 'canonicalUriProvider', 'contribLabelFormatterWorkspaceTooltip',
    'contribRemoteHelp', 'contribStatusBarItems', 'contribViewsRemote', 'debugVisualization', 'editSessionIdentityProvider', 'embeddings',
    'environmentPower', 'extensionAffinity', 'linkPresentation', 'profileContentHandlers', 'resolvers', 'shareProvider', 'speech',
    'taskProblemMatcherStatus', 'terminalQuickFixProvider', 'textEditorDiffInformation', 'textSearchProvider2', 'tunnels'],
};

const filled = value => Array.isArray(value) ? value.length > 0 : !!value;

/** Why an extension has to start together with all others, or nothing. */
export function waitsForRestart(manifest, { affinity } = {}) {
  const { contributes = {}, enabledApiProposals = [], activationEvents = [] } = manifest, id = manifest.identifier.value.toLowerCase();
  const point = readOnce.contributions.find(name => filled(contributes[name]));
  if (point) return 'contributes.' + point;
  const proposal = readOnce.proposals.find(name => enabledApiProposals.includes(name));
  if (proposal) return 'the proposed API ' + proposal;
  if (Array.isArray(activationEvents) && activationEvents.some(event => String(event).startsWith('onResolveRemoteAuthority'))) return 'a remote resolver';
  // These run in a process of their own.
  if ((manifest.main || manifest.browser) && extensionKinds(manifest)[0] === 'web') return 'a web extension';
  if (affinity && typeof affinity === 'object' && Object.keys(affinity).some(name => name.toLowerCase() === id)) return 'extensions.experimental.affinity';
}

/** The events of the past, for extensions that would have started with them. */
export function createWaker({ ext, log, folders, exists, checkExists }) {
  const past = new Set();
  return {
    note: event => { past.add(event); },
    /** Starts one that is new, if something that it waits for was there before. */
    async wake(manifest, events) {
      let reason = events.find(event => past.has(event) || event === '*' || event === 'onStartupFinished');
      if (!reason && events.some(event => event.startsWith('workspaceContains'))) {
        const host = { logService: { error: error => log(String(error)) }, folders: folders(), forceUsingSearch: false, exists, checkExists };
        reason = (await checkActivateWorkspaceContainsExtension(host, manifest))?.activationEvent;
      }
      if (reason) await ext.ExtHostExtensionService.$activate(manifest.identifier, { startup: false, extensionId: manifest.identifier, activationEvent: reason });
    },
  };
}
