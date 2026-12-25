// The terminal that the server keeps to show a window again what it missed.
// This one only keeps the text.
const LIMIT = 200_000;

class Terminal {
  text = '';
  unicode = { activeVersion: '6' };
  parser = Object.fromEntries(['Osc', 'Csi', 'Esc', 'Dcs'].map(kind => [`register${kind}Handler`, () => ({ dispose() {} })]));
  constructor(options) {
    this.options = options;
    this.resize(options.cols, options.rows);
    const none = () => ({ dispose() {} });
    this.onData = this.onCursorMove = this.onLineFeed = this.onWriteParsed = none;
  }
  loadAddon(addon) { addon.activate(this); }
  write(text, done) { this.text = (this.text + text).slice(-LIMIT); done?.(); }
  writeln(text) { this.write(text + '\r\n'); }
  resize(cols, rows) { Object.assign(this, { cols, rows }); }
  clear() { this.text = ''; }
}

export default { Terminal };
export class SerializeAddon {
  activate(terminal) { this.terminal = terminal; }
  serialize() { return this.terminal.text; }
  dispose() {}
}
export class Unicode11Addon {
  activate() {}
  dispose() {}
}
