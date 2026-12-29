// The extension host and this extension meet here. Node keeps one copy of a
// CommonJS module, so both sides see the same object. It opens browser tabs of
// the app and connects to them.
module.exports = { tabs: undefined };
