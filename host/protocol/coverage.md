# Extension RPC coverage

Generated from [Code OSS 1.150.0](https://github.com/microsoft/vscode/blob/1.150.0/src/vs/workbench/api/common/extHost.protocol.ts).
Run `npm run protocol` in `host` to update this file. Run `npm run test:protocol` to check it and record actual dispatches in `.cache/protocol-report.json`.

Registration means that the running receiver exposes a callable method. The review column flags simple empty, constant or identity handlers. Complex handlers can still be partial. A test reaching a receiver does not establish correct behavior for every argument.

Project scope excludes built-in Chat, agent comments, code mapping, the GitHub service, telemetry and the OAuth callback. Extension-provided models and generic authentication remain in scope.

| Receiver | Registered / declared | In scope | In scope for review |
| --- | ---: | ---: | ---: |
| MainContext | 331/564 | 329/473 | 21 |
| ExtHostContext | 495/495 | 428/428 | Upstream |

## Main thread

The following table lists gaps in project scope. Interfaces without dollar-prefixed RPC methods do not affect totals.

| Actor | Registered | Missing | Review |
| --- | ---: | --- | --- |
| MainThreadAiEmbeddingVector | 0/2 | $registerAiEmbeddingVectorProvider, $unregisterAiEmbeddingVectorProvider |  |
| MainThreadAiRelatedInformation | 0/3 | $getAiRelatedInformation, $registerAiRelatedInformationProvider, $unregisterAiRelatedInformationProvider |  |
| MainThreadAiSettingsSearch | 0/3 | $handleSearchResult, $registerAiSettingsSearchProvider, $unregisterAiSettingsSearchProvider |  |
| MainThreadAuthentication | 7/14 | $promptForClientRegistration, $promptForResourceClientSecret, $registerDynamicAuthenticationProvider, $sendDidChangeDynamicProviderInfo, $setSessionsForDynamicAuthProvider, $showContinueNotification, $showDeviceCodeModal |  |
| MainThreadBrowserTunnelProxy | 0/5 | $closeNetworkConnection, $endNetworkConnection, $openNetworkConnection, $readNetworkConnection, $writeNetworkConnection |  |
| MainThreadBrowsers | 0/5 | $closeBrowserTab, $closeCDPSession, $openBrowserTab, $sendCDPMessage, $startCDPSession |  |
| MainThreadBulkEdits | 1/2 | $tryApplyWorkspaceEditSequence |  |
| MainThreadComments | 0/9 | $createCommentThread, $deleteCommentThread, $hideCommentThread, $registerCommentController, $revealCommentThread, $unregisterCommentController, $updateCommentControllerFeatures, $updateCommentThread, $updateCommentingRanges |  |
| MainThreadCustomEditors | 5/6 | $onDidChangeCustomTextEditorSelection |  |
| MainThreadDebugService | 17/21 | $registerDebugVisualizer, $registerDebugVisualizerTree, $unregisterDebugVisualizer, $unregisterDebugVisualizerTree | $registerDebugAdapterDescriptorFactory (empty), $registerDebugTypes (empty), $sessionCached (empty), $unregisterDebugAdapterDescriptorFactory (empty) |
| MainThreadDocumentDiff | 0/1 | $computeDocumentDiff |  |
| MainThreadDocuments | 2/3 | $tryCreateDocument |  |
| MainThreadDownloadService | 0/1 | $download |  |
| MainThreadEditorInsets | 0/5 | $createEditorInset, $disposeEditorInset, $postMessage, $setHtml, $setOptions |  |
| MainThreadEditorTabs | 2/3 | $moveTab |  |
| MainThreadEmbeddings | 0/3 | $computeEmbeddings, $registerEmbeddingProvider, $unregisterEmbeddingProvider |  |
| MainThreadExtensionService | 6/8 | $activateExtension, $asBrowserUri | $onDidActivateExtension (empty), $onWillActivateExtension (empty), $setPerformanceMarks (empty) |
| MainThreadGitExtension | 0/1 | $onDidChangeRepository |  |
| MainThreadLabelService | 0/2 | $registerResourceLabelFormatter, $unregisterResourceLabelFormatter |  |
| MainThreadLanguageFeatures | 47/48 | $registerMultiDocumentHighlightProvider |  |
| MainThreadLanguages | 4/5 | $computeFullSyntaxHighlighting | $tokensAtPosition (empty) |
| MainThreadLocalization | 0/2 | $fetchBuiltInBundleUri, $fetchBundleContents |  |
| MainThreadLogger | 6/6 |  | $flush (empty), $registerLogger (empty), $setVisibility (empty) |
| MainThreadManagedSockets | 0/5 | $onDidManagedSocketClose, $onDidManagedSocketEnd, $onDidManagedSocketHaveData, $registerSocketFactory, $unregisterSocketFactory |  |
| MainThreadMcp | 0/9 | $checkMcpServerAllowed, $deleteMcpCollection, $getTokenForProviderId, $getTokenFromServerMetadata, $logMcpAuthSetup, $onDidChangeState, $onDidPublishLog, $onDidReceiveMessage, $upsertMcpCollection |  |
| MainThreadNotebookDocuments | 2/3 | $tryCreateNotebook |  |
| MainThreadNotebookKernels | 8/18 | $addKernelDetectionTask, $addKernelSourceActionProvider, $beginNotebookExecution, $completeNotebookExecution, $createNotebookExecution, $emitNotebookKernelSourceActionsChangeEvent, $receiveVariable, $removeKernelDetectionTask, $removeKernelSourceActionProvider, $variablesUpdated | $updateNotebookPriority (empty) |
| MainThreadPower | 0/7 | $getCurrentThermalState, $getSystemIdleState, $getSystemIdleTime, $isOnBatteryPower, $isPowerSaveBlockerStarted, $startPowerSaveBlocker, $stopPowerSaveBlocker |  |
| MainThreadProfileContentHandlers | 0/2 | $registerProfileContentHandler, $unregisterProfileContentHandler |  |
| MainThreadRemoteAgentHosts | 0/2 | $registerRemoteAgentHost, $unregisterRemoteAgentHost |  |
| MainThreadSCM | 12/17 | $onDidChangeArtifacts, $onDidChangeHistoryProviderCurrentHistoryItemRefs, $onDidChangeHistoryProviderHistoryItemRefs, $setValidationProviderIsEnabled, $showValidationMessage |  |
| MainThreadSearch | 5/8 | $handleKeywordResult, $handleTelemetry, $registerAITextSearchProvider |  |
| MainThreadShare | 0/2 | $registerShareProvider, $unregisterShareProvider |  |
| MainThreadSpeech | 0/6 | $emitKeywordRecognitionEvent, $emitSpeechToTextEvent, $emitTextToSpeechEvent, $registerProvider, $registerVoiceLiveSessionProvider, $unregisterProvider |  |
| MainThreadStorage | 2/3 | $registerExtensionStorageKeysToSync |  |
| MainThreadTask | 9/10 | $customExecutionComplete | $registerSupportedExecutions (empty), $registerTaskSystem (empty) |
| MainThreadTerminalService | 21/23 | $registerCompletionProvider, $unregisterCompletionProvider | $registerProcessSupport (empty) |
| MainThreadTreeViews | 8/9 | $resolveDropFileData | $logResolveTreeNodeFailure (empty) |
| MainThreadTunnelService | 0/11 | $closeTunnel, $getTunnels, $hasTunnelProvider, $onFoundNewCandidates, $openTunnel, $registerPortsAttributesProvider, $setCandidateFilter, $setCandidatePortSource, $setRemoteTunnelService, $setTunnelProvider, $unregisterPortsAttributesProvider |  |
| MainThreadUriOpeners | 0/2 | $registerUriOpener, $unregisterUriOpener |  |
| MainThreadWebviewPanels | 6/7 | $setIconPath |  |
| MainThreadWindow | 3/3 |  | $asExternalUri (identity) |
| MainThreadWorkspace | 9/21 | $getWorkspaceFolderLocations, $lookupAuthorization, $lookupKerberosAuthorization, $registerCanonicalUriProvider, $registerEditSessionIdentityProvider, $requestResourceTrust, $resolveDecoding, $resolveEncoding, $unregisterCanonicalUriProvider, $unregisterEditSessionIdentityProvider, $updateWorkspaceFolders, $validateDetectedEncoding | $isResourceTrusted (constant), $loadCertificates (constant), $requestWorkspaceTrust (constant), $resolveProxy (constant) |
