# Extension RPC coverage

Generated from [Code OSS 1.150.0](https://github.com/microsoft/vscode/blob/1.150.0/src/vs/workbench/api/common/extHost.protocol.ts).
Run `npm run protocol` in `host` to update this file. Run `npm run test:protocol` to check it and record actual dispatches in `.cache/protocol-report.json`.

Registration means that the running receiver exposes a callable method. The review column flags simple empty, constant or identity handlers. Complex handlers can still be partial. A test reaching a receiver does not establish correct behavior for every argument.

Project scope excludes built-in Chat, agent comments, code mapping, the GitHub service, telemetry and the OAuth callback. Extension-provided models and generic authentication remain in scope.

| Receiver | Registered / declared | In scope | In scope for review |
| --- | ---: | ---: | ---: |
| MainContext | 456/564 | 454/469 | 0 |
| ExtHostContext | 495/495 | 428/428 | Upstream |

## Main thread

The following table lists gaps in project scope. Interfaces without dollar-prefixed RPC methods do not affect totals.

| Actor | Registered | Missing | Review |
| --- | ---: | --- | --- |
| MainThreadAuthentication | 7/14 | $promptForClientRegistration, $promptForResourceClientSecret, $registerDynamicAuthenticationProvider, $sendDidChangeDynamicProviderInfo, $setSessionsForDynamicAuthProvider, $showContinueNotification, $showDeviceCodeModal |  |
| MainThreadBrowserTunnelProxy | 0/5 | $closeNetworkConnection, $endNetworkConnection, $openNetworkConnection, $readNetworkConnection, $writeNetworkConnection |  |
| MainThreadMcp | 7/8 | $getTokenFromServerMetadata |  |
| MainThreadWorkspace | 19/21 | $lookupAuthorization, $lookupKerberosAuthorization |  |

## Original workbench baseline

The original baseline has **454/473** registered methods. The following methods remain in that comparison and the raw totals. They are excluded from the project target.

| Method | Reason |
| --- | --- |
| `MainThreadSearch.$handleTelemetry` | Search telemetry |
| `MainThreadMcp.$logMcpAuthSetup` | MCP authentication telemetry |
| `MainThreadRemoteAgentHosts.$registerRemoteAgentHost` | Built-in Chat agent registration |
| `MainThreadRemoteAgentHosts.$unregisterRemoteAgentHost` | Built-in Chat agent removal |
