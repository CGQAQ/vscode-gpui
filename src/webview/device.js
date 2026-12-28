// What a page is told about its device where the browser can't pretend to be
// another one. It runs before the scripts of a page, and again when the device
// changes. A phone gets its touches from the mouse.
(device => {
  'use strict';
  const NAME = Symbol.for('code-gpui.device');
  // A finger never stays at one place.
  const STILL = 10;
  if (window[NAME]) return void window[NAME](device);
  if (!device) return;

  let now;
  // The finger on the screen, and whether the click after it does not count.
  let finger, dead = false;

  /** Let a property give another value while `told` has one. */
  const override = (target, name, told) => {
    const usual = Object.getOwnPropertyDescriptor(target, name);
    if (usual && !usual.configurable) return;
    Object.defineProperty(target, name, {
      configurable: true,
      enumerable: true,
      get() {
        const value = usual?.get ? usual.get.call(this) : usual?.value;
        return (now && told(now, value, this)) ?? value;
      },
      set: usual?.set,
    });
  };
  for (const name of ['width', 'height']) {
    override(Screen.prototype, name, device => device[name]);
    override(Screen.prototype, name === 'width' ? 'availWidth' : 'availHeight', device => device[name]);
  }
  override(window, 'devicePixelRatio', device => device.ratio);
  override(Navigator.prototype, 'maxTouchPoints', device => device.mobile ? 5 : undefined);
  override(PointerEvent.prototype, 'pointerType', (device, usual, event) =>
    device.mobile && event.isTrusted && usual === 'mouse' ? 'touch' : undefined);

  // Styles still know the mouse, but scripts can ask for a finger.
  const { matchMedia } = window;
  const asked = text => text.replace(/\(\s*(?:any-)?(pointer|hover)\s*(?::\s*([a-z]+)\s*)?\)/gi, (_, name, value) => {
    const has = name.toLowerCase() === 'pointer' ? 'coarse' : 'none';
    const fits = value ? value.toLowerCase() === has : has !== 'none';
    return fits ? '(min-width: 0px)' : '(max-width: 0px)';
  });
  window.matchMedia = function (text) {
    return matchMedia.call(window, now?.mobile ? asked(String(text)) : text);
  };

  const list = touches => Object.assign([...touches], { item: at => touches[at] ?? null });
  const Touch = window.Touch ?? class Touch {
    constructor(facts) {
      Object.assign(this, { radiusX: 0, radiusY: 0, rotationAngle: 0, force: 0 }, facts);
    }
  };
  const KEYS = ['altKey', 'ctrlKey', 'metaKey', 'shiftKey'];
  const TouchEvent = window.TouchEvent ?? class TouchEvent extends UIEvent {
    constructor(kind, facts = {}) {
      super(kind, facts);
      for (const name of ['touches', 'targetTouches', 'changedTouches']) this[name] = list(facts[name] ?? []);
      for (const name of KEYS) this[name] = !!facts[name];
    }
  };

  /** `ontouchstart` and the others, which many pages look for. */
  const handler = (target, name) => {
    if (name in target) return;
    const all = new WeakMap();
    Object.defineProperty(target, name, {
      configurable: true,
      enumerable: true,
      get() { return all.get(this ?? window)?.act ?? null; },
      set(act) {
        const node = this ?? window;
        let own = all.get(node);
        if (!own) {
          all.set(node, own = {});
          node.addEventListener(name.slice(2), event => {
            if (own.act?.call(node, event) === false) event.preventDefault();
          });
        }
        own.act = typeof act === 'function' ? act : null;
      },
    });
  };
  const touchscreen = () => {
    for (const [name, value] of Object.entries({ Touch, TouchEvent })) {
      if (!window[name]) Object.defineProperty(window, name, { configurable: true, writable: true, value });
    }
    for (const kind of ['start', 'move', 'end', 'cancel']) {
      for (const target of [window, Document.prototype, HTMLElement.prototype]) handler(target, 'ontouch' + kind);
    }
  };

  /** It tells whether the page leaves the rest to the browser. */
  const touch = (kind, event) => {
    const { target } = finger;
    const point = new Touch({
      identifier: 1, target, radiusX: 10, radiusY: 10, force: kind === 'touchend' ? 0 : 1,
      clientX: event.clientX, clientY: event.clientY, pageX: event.pageX, pageY: event.pageY,
      screenX: event.screenX, screenY: event.screenY,
    });
    const down = kind === 'touchend' || kind === 'touchcancel' ? [] : [point];
    const facts = {
      bubbles: true, cancelable: kind !== 'touchcancel', composed: true, view: window,
      touches: down, targetTouches: down, changedTouches: [point],
    };
    for (const key of KEYS) facts[key] = event[key];
    return target.dispatchEvent(new TouchEvent(kind, facts));
  };

  const parentOf = node => node.assignedSlot ?? node.parentElement ?? node.getRootNode().host;
  /** What can move below the finger, from the inside to the outside. */
  const movable = node => {
    const boxes = [];
    let ways = [true, true];
    for (; node; node = parentOf(node)) {
      const { overflowX, overflowY, touchAction = 'auto' } = getComputedStyle(node);
      if (/none|pinch-zoom/.test(touchAction)) ways = [false, false];
      else if (/^pan-/.test(touchAction)) {
        ways = [ways[0] && /pan-(x|left|right)/.test(touchAction), ways[1] && /pan-(y|up|down)/.test(touchAction)];
      }
      if (/auto|scroll/.test(overflowX + overflowY)) boxes.push(node);
    }
    const page = document.scrollingElement;
    if (page && !boxes.includes(page)) boxes.push(page);
    return { boxes, ways };
  };
  const scroll = (x, y) => {
    finger.movable ??= movable(finger.target);
    const { boxes, ways } = finger.movable;
    const by = { left: ways[0] ? x : 0, top: ways[1] ? y : 0, behavior: 'instant' };
    for (const box of boxes) {
      const before = [box.scrollLeft, box.scrollTop];
      box.scrollBy(by);
      if (box.scrollLeft === before[0] && box.scrollTop === before[1]) continue;
      // The others stay as they are until the next finger.
      finger.movable.boxes = [box];
      return true;
    }
    return false;
  };
  const cancelPointer = event => finger.target.dispatchEvent(new PointerEvent('pointercancel', {
    bubbles: true, composed: true, view: window, pointerId: 1, pointerType: 'touch', isPrimary: true,
    clientX: event.clientX, clientY: event.clientY,
  }));

  const watch = (kind, act) => window.addEventListener(kind, event => {
    if (now?.mobile && event.isTrusted) act(event);
  }, { capture: true, passive: false });
  const hide = event => event.stopImmediatePropagation();

  watch('mousedown', event => {
    if (event.button !== 0) return;
    hide(event);
    dead = false;
    finger = { target: event.composedPath()[0], x: event.clientX, y: event.clientY };
    finger.from = [finger.x, finger.y];
    finger.kept = !touch('touchstart', event);
    if (finger.kept) event.preventDefault();
  });
  watch('mousemove', event => {
    hide(event);
    if (!finger) return;
    const { clientX: x, clientY: y } = event;
    if (!(event.buttons & 1)) {
      // It left the screen somewhere else.
      touch('touchcancel', event);
      finger = undefined;
      return;
    }
    if (!finger.moves && Math.hypot(x - finger.from[0], y - finger.from[1]) <= STILL) return;
    const first = !finger.moves;
    finger.moves = true;
    const free = touch('touchmove', event);
    // A page that takes the first move gets all of them.
    if (first && !free) finger.kept = true;
    if (free && !finger.kept && finger && scroll(finger.x - x, finger.y - y) && !finger.scrolls) {
      finger.scrolls = true;
      cancelPointer(event);
    }
    if (finger) [finger.x, finger.y] = [x, y];
  });
  watch('mouseup', event => {
    if (event.button !== 0) return;
    hide(event);
    if (!finger) return;
    const free = touch('touchend', event);
    const { target, kept, moves } = finger;
    finger = undefined;
    if (kept || moves || !free) {
      dead = true;
      setTimeout(() => { dead = false; });
      return;
    }
    // Pages without touches get what a mouse would do.
    for (const kind of ['mouseover', 'mousemove', 'mousedown', 'mouseup']) {
      const facts = {
        bubbles: true, cancelable: true, composed: true, view: window, detail: event.detail,
        button: 0, buttons: kind === 'mousedown' ? 1 : 0, clientX: event.clientX, clientY: event.clientY,
        screenX: event.screenX, screenY: event.screenY,
      };
      for (const key of KEYS) facts[key] = event[key];
      target.dispatchEvent(new MouseEvent(kind, facts));
    }
  });
  watch('click', event => {
    if (!dead) return;
    dead = false;
    hide(event);
    event.preventDefault();
  });
  for (const kind of ['mouseover', 'mouseout', 'mouseenter', 'mouseleave']) watch(kind, hide);
  for (const kind of ['pointermove', 'pointerover', 'pointerout', 'pointerenter', 'pointerleave', 'pointerup']) {
    // A finger that is not on the screen is nowhere.
    watch(kind, event => { if (!finger || finger.scrolls) hide(event); });
  }
  // A finger moves the page, and does not select or drag.
  const WRITES = 'input, textarea, select, [contenteditable]:not([contenteditable="false"])';
  for (const kind of ['selectstart', 'dragstart']) {
    watch(kind, event => {
      const node = event.composedPath()[0];
      const element = node.nodeType === Node.ELEMENT_NODE ? node : node.parentElement;
      if (finger && (kind === 'dragstart' || !element?.closest(WRITES))) event.preventDefault();
    });
  }

  const show = next => {
    now = next ?? undefined;
    if (now?.mobile) touchscreen();
    else finger = undefined;
  };
  Object.defineProperty(window, NAME, { value: show });
  show(device);
})
