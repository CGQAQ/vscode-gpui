// Installed at document start, before the extension's own scripts.
(initialState => {
    // WebView2 injects initialization scripts into subframes too.
    if (window !== window.top) return;
    // The page may add to its address or change it. After a reload it is still
    // the same page.
    const documentURL = window.location.href.split(/[?#]/)[0];
    const messagePrefix = '{"url":' + JSON.stringify(documentURL) + ',"message":';
    let lastActivity = -Infinity;
    const active = event => {
        if (!event.isTrusted || performance.now() - lastActivity < 1000) return;
        lastActivity = performance.now();
        window.ipc.postMessage("activity:" + documentURL);
    };
    for (const name of ["keydown", "mousedown", "touchstart"]) {
        window.addEventListener(name, active, { capture: true, passive: true });
    }
    window.addEventListener("load", () => window.ipc.postMessage(documentURL), { once: true });

    const page = event => window.ipc.postMessage("page:" + documentURL + "\n" + JSON.stringify(event));

    // As in Code - OSS: a link within the page scrolls to its place, and the
    // workbench decides about all others. The page itself never leaves.
    const links = event => event.composedPath().filter(node => node.tagName?.toLowerCase() === "a" && node.href);
    window.addEventListener("click", event => {
        const [link] = event.isTrusted ? links(event) : [];
        if (!link) return;
        const written = link.getAttribute("href");
        const base = document.querySelector("base");
        if (written === "#") {
            window.scrollTo(0, 0);
        } else if (link.hash && (written === link.hash || (base && link.href === base.href + link.hash))) {
            const id = link.hash.slice(1);
            let name = id;
            try { name = decodeURIComponent(id); } catch { /* It stays as it is written. */ }
            const place = document.getElementById(id) ?? document.getElementById(name);
            if (place) place.scrollIntoView();
            else if (name.toLowerCase() === "top") window.scrollTo(0, 0);
        } else {
            const href = link.href.baseVal || link.href;
            page({ type: "link", href });
        }
        event.preventDefault();
    });
    window.addEventListener("auxclick", event => {
        if (event.button === 1 && links(event).length) event.preventDefault();
    });

    // The workbench shows the context menu, with the entries for what the
    // elements around the pointer say about themselves. It calls this after
    // the scripts of the page, which can handle the event before.
    const menu = event => {
        if (event.defaultPrevented) return;
        event.preventDefault();
        let context = {};
        const next = element => element?.closest?.("[data-vscode-context]");
        for (let element = next(event.target); element; element = next(element.parentElement)) {
            try {
                context = { ...JSON.parse(element.dataset.vscodeContext), ...context };
            } catch (error) {
                console.error("Error parsing 'data-vscode-context' as json", element, error);
            }
        }
        page({ type: "menu", x: event.clientX, y: event.clientY, context });
    };
    Object.defineProperty(window, "__gpuiMenu", {
        value: () => window.addEventListener("contextmenu", menu)
    });

    const key = "vscode.webview.state";
    let acquired = false;
    let state;
    try {
        // Initialization scripts also run on webview.html replacement.
        // Seed the first revision only, otherwise setState(undefined) could
        // resurrect a stale value after navigating to the next revision.
        if (initialState !== null && documentURL.endsWith("/.gpui-webview/1")) {
            state = JSON.parse(initialState);
            sessionStorage.setItem(key, initialState);
        } else {
            const saved = sessionStorage.getItem(key);
            if (saved !== null) state = JSON.parse(saved);
        }
    } catch {
        // Storage can be disabled. Keep state in memory for this document.
    }

    // Numeric tags follow Code - OSS WebviewMessageArrayBufferViewType.
    const views = [null, Int8Array, Uint8Array, Uint8ClampedArray, Int16Array, Uint16Array,
        Int32Array, Uint32Array, Float32Array, Float64Array, BigInt64Array, BigUint64Array];
    const reference = "$$vscode_array_buffer_reference$$";
    function encode(buffer) {
        const bytes = new Uint8Array(buffer);
        // Keep spread arguments small and encode on whole base64 triplets.
        const chunk = 3 * 8192;
        let base64 = "";
        for (let i = 0; i < bytes.length; i += chunk) {
            base64 += btoa(String.fromCharCode(...bytes.subarray(i, i + chunk)));
        }
        return base64;
    }
    function decode(encoded) {
        const bytes = atob(encoded);
        const array = new Uint8Array(bytes.length);
        for (let i = 0; i < bytes.length; i++) array[i] = bytes.charCodeAt(i);
        return array.buffer;
    }
    function deserialize(json, buffers) {
        if (!buffers.length) return JSON.parse(json);
        const decoded = buffers.map(decode);
        return JSON.parse(json, (_, value) => {
            if (value?.[reference] !== true || !Number.isInteger(value.index)) return value;
            const buffer = decoded[value.index];
            if (!buffer) return value;
            const view = value.view;
            if (!view) return buffer;
            const type = Number.isInteger(view.type) && views[view.type];
            if (!type) return value;
            return new type(buffer, view.byteOffset, view.byteLength / type.BYTES_PER_ELEMENT);
        });
    }

    // WKNavigationDelegate and even an entry module's load event may finish
    // before a deferred import installs the page's message listener. Observe
    // only the first registration, then restore the native method. Use real
    // postMessage so the browser supplies the actual origin and source window.
    const deliver = window.postMessage.bind(window);
    const original = window.addEventListener;
    const own = Object.getOwnPropertyDescriptor(window, "addEventListener");
    let pending = [];
    let pendingBytes = 0;
    let timeout;
    function finish() {
        if (!pending) return;
        if (window.addEventListener === listen) {
            if (own) Object.defineProperty(window, "addEventListener", own);
            else delete window.addEventListener;
        }
        clearTimeout(timeout);
        const messages = pending;
        pending = null;
        for (const [json, buffers] of messages) deliver(deserialize(json, buffers), "*");
    }
    function listen(type, listener) {
        const target = this ?? window;
        const result = original.apply(target, arguments);
        if (target === window && type === "message" && listener) finish();
        return result;
    }
    window.addEventListener = listen;
    // Do not override the DOM's onmessage accessor. Poll that legacy path
    // briefly only when the host has sent something before the listener.
    function waitForHandler(deadline) {
        if (window.onmessage || performance.now() >= deadline) finish();
        else timeout = setTimeout(() => waitForHandler(deadline), 50);
    }
    Object.defineProperty(window, "__gpuiDeliver", {
        value(url, json, buffers) {
            if (url !== documentURL) return;
            if (pending && window.onmessage) finish();
            if (!pending) return deliver(deserialize(json, buffers), "*");
            pendingBytes += json.length + buffers.reduce((sum, b) => sum + b.length, 0);
            if (pending.length >= 1024 || pendingBytes > 64 * 1024 * 1024) {
                finish();
                return deliver(deserialize(json, buffers), "*");
            }
            pending.push([json, buffers]);
            if (pending.length === 1) waitForHandler(performance.now() + 5000);
        }
    });

    function postMessage(message) {
        const indices = new Map();
        const buffers = [];
        let size = 0;
        const json = JSON.stringify(message, (_, value) => {
            const type = ArrayBuffer.isView(value) ? views.indexOf(value.constructor) : -1;
            if (type < 1 && !(value instanceof ArrayBuffer)) return value;
            const buffer = type > 0 ? value.buffer : value;
            let index = indices.get(buffer);
            if (index === undefined) {
                size += Math.ceil(buffer.byteLength / 3) * 4;
                if (buffers.length >= 1024 || size > 32 * 1024 * 1024) {
                    throw new RangeError("Webview buffers too large");
                }
                index = buffers.length;
                indices.set(buffer, index);
                buffers.push(encode(buffer));
            }
            const ref = { [reference]: true, index };
            if (type > 0) ref.view = { type, byteOffset: value.byteOffset, byteLength: value.byteLength };
            return ref;
        });
        if (json !== undefined) {
            window.ipc.postMessage(messagePrefix + json + ',"buffers":' + JSON.stringify(buffers) + '}');
        }
    }

    // Like the upstream API, the factory can be wrapped by extension scripts.
    window.acquireVsCodeApi = () => {
        if (acquired) throw new Error("An instance of the VS Code API has already been acquired");
        acquired = true;
        return Object.freeze({
            postMessage,
            getState() {
                return state;
            },
            setState(value) {
                state = value;
                // Keep persistence out of the extension's postMessage channel.
                // An empty payload clears a previous value. JSON null is data.
                const json = JSON.stringify(value);
                const snapshot = json && json.length <= 1024 * 1024 ? json : "";
                window.ipc.postMessage("state:" + documentURL + "\n" + snapshot);
                try {
                    if (json === undefined) sessionStorage.removeItem(key);
                    else sessionStorage.setItem(key, json);
                } catch {
                    // The state stays available even when storage is disabled.
                }
                return value;
            }
        });
    };
})(/*initial-state*/null);
