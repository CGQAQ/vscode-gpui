# Extension RPC coverage

Generated from [Code OSS 1.150.0](https://github.com/microsoft/vscode/blob/1.150.0/src/vs/workbench/api/common/extHost.protocol.ts).
Run `npm run protocol` in `host` to update this file. Run `npm run test:protocol` to check it and record actual dispatches in `.cache/protocol-report.json`.

Registration means that the running receiver exposes a callable method. The review column flags simple empty, constant or identity handlers. Complex handlers can still be partial. A test reaching a receiver does not establish correct behavior for every argument.

The [roadmap](../../ROADMAP.md#where-we-stand) separates calls from ordinary integration tests and extra calls from a [direct RPC client](../test/protocol-client.test.mjs). The report records both sources per method and counts their union once.

Project scope excludes built-in Chat, agent comments, code mapping, the GitHub service, telemetry and the OAuth callback. Extension-provided models and generic authentication remain in scope.

| Receiver | Registered / declared | In scope | In scope for review |
| --- | ---: | ---: | ---: |
| MainContext | 475/564 | 469/469 | 0 |
| ExtHostContext | 495/495 | 428/428 | Upstream |

## Main thread

All 469 in-scope workbench methods have handlers. There are no review flags. See the [roadmap](../../ROADMAP.md#where-we-stand) for test calls and remaining workflow checks.

## Original workbench baseline

The original baseline has **469/473** registered methods. The following methods remain in that comparison and the raw totals. They are excluded from the project target.

| Method | Reason |
| --- | --- |
| `MainThreadSearch.$handleTelemetry` | Search telemetry |
| `MainThreadMcp.$logMcpAuthSetup` | MCP authentication telemetry |
| `MainThreadRemoteAgentHosts.$registerRemoteAgentHost` | Built-in Chat agent registration |
| `MainThreadRemoteAgentHosts.$unregisterRemoteAgentHost` | Built-in Chat agent removal |
