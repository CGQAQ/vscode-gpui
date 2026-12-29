// The Markdown editor writes through an `EditContext`, which WebKit doesn't
// have. This one hides a text field in a shadow root of the editor, so that all
// events still come from the editor itself, and tells what the field gets.
const AROUND = 2000;

/** What has to change in one text to make the other one. */
function change(before, after, caret) {
  const most = Math.min(before.length, after.length);
  let end = 0;
  // What was typed ends at the caret.
  const kept = Math.min(most, after.length - caret);
  while (end < kept && before[before.length - 1 - end] === after[after.length - 1 - end]) end++;
  let start = 0;
  while (start < most - end && before[start] === after[start]) start++;
  return { start, end: before.length - end, text: after.slice(start, after.length - end) };
}

const event = (type, more) => Object.assign(new Event(type), more);
const fields = new WeakMap();

class Field {
  constructor(host) {
    this.host = host;
    this.root = host.shadowRoot ?? host.attachShadow({ mode: 'open', delegatesFocus: true });
    this.input = document.createElement('textarea');
    this.input.tabIndex = 0;
    for (const name of ['autocapitalize', 'autocomplete', 'autocorrect']) this.input.setAttribute(name, 'off');
    this.input.spellcheck = false;
    // It is where the caret is, for the windows of input methods.
    this.input.style.cssText = 'position:fixed;width:1px;height:1em;margin:0;padding:0;border:0;outline:0;resize:none;' +
      'overflow:hidden;white-space:pre;color:transparent;background:transparent;caret-color:transparent;pointer-events:none;z-index:-1;';
    this.input.addEventListener('compositionstart', () => {
      this.composing = true;
      this.context?.dispatchEvent(event('compositionstart', { data: '' }));
    });
    this.input.addEventListener('input', () => this.told());
    this.input.addEventListener('compositionend', ({ data }) => {
      this.told();
      this.composing = false;
      this.context?.dispatchEvent(event('compositionend', { data }));
      this.context?.dispatchEvent(event('textformatupdate', { getTextFormats: () => [] }));
      this.show();
    });
  }
  attach(context) {
    this.context = context;
    if (!this.input.isConnected) {
      if (!this.root.firstChild) this.root.append(document.createElement('slot'));
      const focused = document.activeElement === this.host;
      this.root.prepend(this.input);
      if (focused) this.input.focus({ preventScroll: true });
    }
    this.show();
  }
  detach() {
    this.context = undefined;
    this.composing = false;
    this.input.remove();
  }
  /** The field has the text near the caret, for whatever looks at it. */
  show() {
    const { context, input } = this;
    if (!context || this.composing) return;
    const { text, selectionStart, selectionEnd } = context;
    this.from = Math.max(0, Math.min(selectionStart, selectionEnd) - AROUND);
    const value = text.slice(this.from, Math.max(selectionStart, selectionEnd) + AROUND);
    if (input.value !== value) input.value = value;
    this.value = value;
    const [start, end] = [selectionStart - this.from, selectionEnd - this.from];
    if (input.selectionStart !== start || input.selectionEnd !== end) input.setSelectionRange(start, end);
    this.move();
  }
  move() {
    const bounds = this.context?.bounds;
    if (!bounds) return;
    this.input.style.left = bounds.left + 'px';
    this.input.style.top = bounds.top + 'px';
    if (bounds.height) this.input.style.height = this.input.style.fontSize = bounds.height + 'px';
  }
  told() {
    const { context, input, from } = this;
    if (!context) return;
    const value = input.value.replaceAll('\r\n', '\n');
    const edit = change(this.value, value, input.selectionEnd);
    this.value = value;
    if (edit.start === edit.end && !edit.text && !this.composing) return;
    context.take(from + edit.start, from + edit.end, edit.text, from + input.selectionStart, from + input.selectionEnd);
    if (this.composing) {
      const formats = edit.text ? [{ rangeStart: from + edit.start, rangeEnd: from + edit.start + edit.text.length, underlineStyle: 'solid', underlineThickness: 'thin' }] : [];
      context.dispatchEvent(event('textformatupdate', { getTextFormats: () => formats }));
    } else this.show();
  }
}

class EditContext extends EventTarget {
  #text;
  #start;
  #end;
  host;
  constructor({ text = '', selectionStart = 0, selectionEnd = 0 } = {}) {
    super();
    this.#text = text;
    [this.#start, this.#end] = [selectionStart, selectionEnd];
  }
  get text() { return this.#text; }
  get selectionStart() { return this.#start; }
  get selectionEnd() { return this.#end; }
  attachedElements() { return this.host ? [this.host] : []; }
  characterBounds() { return []; }
  #show() { fields.get(this.host)?.show(); }
  updateText(start, end, text) {
    this.#text = this.#text.slice(0, start) + text + this.#text.slice(end);
    this.#start = Math.min(this.#start, this.#text.length);
    this.#end = Math.min(this.#end, this.#text.length);
    this.#show();
  }
  updateSelection(start, end) {
    [this.#start, this.#end] = [start, end];
    this.#show();
  }
  updateControlBounds() {}
  updateSelectionBounds(bounds) {
    this.bounds = bounds;
    fields.get(this.host)?.move();
  }
  updateCharacterBounds() {}
  /** The field has another text. */
  take(start, end, text, selectionStart, selectionEnd) {
    this.#text = this.#text.slice(0, start) + text + this.#text.slice(end);
    [this.#start, this.#end] = [selectionStart, selectionEnd];
    this.dispatchEvent(event('textupdate', { updateRangeStart: start, updateRangeEnd: end, text, selectionStart, selectionEnd }));
  }
}

if (!('EditContext' in globalThis)) {
  globalThis.EditContext = EditContext;
  Object.defineProperty(HTMLElement.prototype, 'editContext', {
    configurable: true,
    get() { return fields.get(this)?.context ?? null; },
    set(context) {
      const field = fields.get(this) ?? (context && new Field(this));
      if (!field) return;
      fields.set(this, field);
      if (field.context) field.context.host = undefined;
      if (!context) return field.detach();
      context.host = this;
      field.attach(context);
    },
  });
}
