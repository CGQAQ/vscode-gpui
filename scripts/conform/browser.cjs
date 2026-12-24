// As much of a browser as the editor asks for without being drawn.
const { EventEmitter } = require('node:events');
class Anything extends EventTarget {}
const element = name => new Proxy(Object.assign(new Anything(), {
  tagName: name.toUpperCase(), style: { setProperty() {}, removeProperty() {} }, childNodes: [], children: [], dataset: {},
  classList: { add() {}, remove() {}, toggle() {}, contains: () => false }, nodeType: 1,
  appendChild: x => x, append() {}, prepend() {}, remove() {}, removeChild() {}, insertBefore: x => x, replaceChildren() {},
  setAttribute() {}, removeAttribute() {}, getAttribute: () => null, hasAttribute: () => false, contains: () => false,
  getBoundingClientRect: () => ({ left: 0, top: 0, width: 0, height: 0 }), getClientRects: () => [], focus() {}, blur() {},
  querySelector: () => null, querySelectorAll: () => [], getContext: () => null, cloneNode: () => element(name), sheet: { insertRule() {}, cssRules: [] },
  relList: { supports: () => false },
}), { get: (target, key) => typeof target[key] === 'function' && key in EventTarget.prototype ? target[key].bind(target) : target[key] });
const document = Object.assign(new Anything(), {
  createElement: element, createElementNS: (_, name) => element(name), createTextNode: text => ({ textContent: text }),
  createDocumentFragment: () => element('fragment'), getElementsByTagName: () => [], getElementById: () => null, querySelector: () => null, querySelectorAll: () => [],
  head: element('head'), body: element('body'), documentElement: element('html'), activeElement: null, hasFocus: () => true,
  createRange: () => ({ setStart() {}, setEnd() {} }), implementation: { createHTMLDocument: () => document }, queryCommandSupported: () => false, visibilityState: 'visible', execCommand() {},
});
const window = globalThis;
const set = (name, value) => Object.defineProperty(globalThis, name, { value, configurable: true, writable: true });
document.defaultView = window; document.ownerDocument = document;
set('window', window); set('self', window); set('document', document);
set('navigator', { userAgent: 'Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/140.0 Safari/537.36', platform: 'Win32', language: 'en', languages: ['en'], maxTouchPoints: 0, clipboard: {}, keyboard: undefined });
for (const name of ['Node', 'Element', 'HTMLElement', 'HTMLDivElement', 'HTMLAnchorElement', 'HTMLButtonElement', 'HTMLInputElement', 'HTMLTextAreaElement', 'SVGElement', 'UIEvent', 'MouseEvent', 'KeyboardEvent', 'PointerEvent', 'DragEvent', 'FocusEvent', 'ClipboardEvent', 'CompositionEvent', 'InputEvent', 'WheelEvent', 'ResizeObserver', 'MutationObserver', 'IntersectionObserver', 'DOMRect', 'ShadowRoot', 'Range', 'DOMParser', 'StaticRange', 'CSSStyleSheet', 'HTMLCanvasElement', 'HTMLImageElement', 'HTMLVideoElement', 'Text', 'Image'])
  if (!globalThis[name]) set(name, class { observe() {} disconnect() {} unobserve() {} });
set('location', { href: 'vscode-file://vscode-app/', protocol: 'vscode-file:', search: '', hash: '', origin: 'null', pathname: '/' });
set('matchMedia', () => ({ matches: false, addEventListener() {}, removeEventListener() {}, addListener() {} }));
set('getComputedStyle', () => ({ getPropertyValue: () => '' }));
set('requestAnimationFrame', f => setTimeout(f, 0)); set('cancelAnimationFrame', clearTimeout);
set('CSS', { escape: x => x, supports: () => false });
set('devicePixelRatio', 1); set('innerWidth', 1000); set('innerHeight', 800);
for (const name of ['addEventListener', 'removeEventListener', 'dispatchEvent']) if (!globalThis[name]) set(name, () => {});
set('customElements', { define() {}, get: () => undefined });
set('localStorage', { getItem: () => null, setItem() {} });
