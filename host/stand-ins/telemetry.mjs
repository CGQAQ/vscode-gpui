// Built-in extensions create a reporter. This one sends nothing.
export default class TelemetryReporter {
  telemetryLevel = 'off';
  sendTelemetryEvent() {}
  sendTelemetryErrorEvent() {}
  sendDangerousTelemetryEvent() {}
  sendDangerousTelemetryErrorEvent() {}
  dispose() { return Promise.resolve(); }
}
export { TelemetryReporter };
