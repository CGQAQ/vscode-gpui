// A fresh native page per output. Executable URLs come from the workbench,
// never from notebook metadata or the bytes passed to renderOutputItem.
(() => {
    const bridge = acquireVsCodeApi();
    const root = document.getElementById("output");
    const controller = new AbortController();
    const { signal } = controller;
    const records = new Map();
    const provided = new Set();
    const kernel = new Set();
    const watchers = new Set();
    let settings = Object.freeze({
        lineLimit: 30, outputScrolling: false, outputWordWrap: false,
        linkifyFilePaths: false, minimalError: false,
    });
    let outputId;
    const send = data => { if (!signal.aborted) bridge.postMessage(data); };
    const event = listeners => (listener, owner, disposables) => {
        const callback = data => listener.call(owner, data);
        if (!signal.aborted) listeners.add(callback);
        const subscription = { dispose: () => listeners.delete(callback) };
        disposables?.push(subscription);
        return subscription;
    };

    function release(record) {
        record.listeners.clear();
        const api = record.api;
        record.api = undefined;
        try { api?.disposeOutputItem?.(outputId); }
        catch (error) { console.error(error); }
    }

    function dispose() {
        if (signal.aborted) return;
        controller.abort();
        kernel.clear();
        watchers.clear();
        for (const record of records.values()) {
            record.resolve?.();
            release(record);
        }
    }

    function context(record) {
        const { id } = record;
        const ctx = {
            workspace: Object.freeze({ isTrusted: true }),
            get settings() { return settings; }, onDidChangeSettings: event(watchers),
            setState: value => bridge.setState({ ...bridge.getState(), [id]: value }),
            getState() {
                const state = bridge.getState();
                return state && Object.hasOwn(state, id) ? state[id] : undefined;
            },
            getRenderer: other => load(other, record),
        };
        if (record.messaging) {
            ctx.postMessage = message => send({ op: "message", renderer: id, message });
            ctx.onDidReceiveMessage = event(record.listeners);
            send({ op: "ready", renderer: id });
        }
        return Object.freeze(ctx);
    }

    // Detect cycles even between concurrent calls to getRenderer. An extender
    // may immediately use the already activated API of its parent.
    function waitsFor(record, target, seen = new Set()) {
        if (record === target) return true;
        if (seen.has(record)) return false;
        seen.add(record);
        for (const next of record.waiting) if (waitsFor(next, target, seen)) return true;
        return false;
    }

    async function load(id, caller) {
        const record = records.get(id);
        if (!record || signal.aborted) return;
        if (record.active) return record.api;
        if (record.parent && !records.get(record.parent)?.active) {
            await load(record.parent, caller);
            if (record.active) return record.api;
        }
        if (caller && waitsFor(record, caller)) throw new Error("Cyclic getRenderer dependency: " + id);
        caller?.waiting.add(record);
        try {
            record.task ??= activate(record);
            return await record.task;
        } finally {
            caller?.waiting.delete(record);
        }
    }

    async function activate(record) {
        const { id, dependencies } = record;
        if (dependencies.length && !dependencies.some(name => provided.has(name))) {
            throw new Error("Kernel preload unavailable for " + id);
        }
        const src = await new Promise(resolve => {
            const timeout = setTimeout(() => record.resolve?.(), 10000);
            record.resolve = value => {
                clearTimeout(timeout);
                record.resolve = undefined;
                resolve(value);
            };
            send({ op: "load", renderer: id });
        });
        if (signal.aborted) return;
        if (!src) throw new Error("Renderer module unavailable: " + id);
        const module = await import(src);
        if (signal.aborted) return;
        record.api = await module.activate(context(record));
        if (signal.aborted) return release(record);
        record.active = true;
        for (const child of records.values()) {
            if (child.parent !== id) continue;
            try { await load(child.id, record); }
            catch (error) {
                release(child);
                send({ op: "warning", renderer: child.id, reason: String(error).slice(0, 256) });
            }
        }
        return record.api;
    }

    function follow(look) {
        settings = Object.freeze({ ...look.settings });
        for (const [name, value] of Object.entries(look.style)) document.documentElement.style.setProperty(name, value);
        for (const watcher of watchers) watcher(settings);
    }

    async function start({ renderer, modules, preloads, output, mime, metadata, data, look }) {
        outputId = output;
        if (look) follow(look);
        for (const module of modules) {
            records.set(module.id, { ...module, listeners: new Set(), waiting: new Set() });
        }
        const preloadContext = Object.freeze({
            onDidReceiveKernelMessage: event(kernel),
            postKernelMessage: message => send({ op: "kernelMessage", message }),
        });
        for (const { src, provides } of preloads) {
            try {
                const module = await import(src);
                if (signal.aborted) return;
                await module.activate(preloadContext);
                for (const name of provides) provided.add(name);
            } catch (error) {
                send({ op: "warning", reason: String(error).slice(0, 256) });
            }
        }
        const api = await load(renderer);
        if (signal.aborted) return;
        if (typeof api?.renderOutputItem !== "function") throw new Error("Missing renderOutputItem");
        const bytes = Uint8Array.from(atob(data), c => c.charCodeAt(0));
        const text = () => new TextDecoder().decode(bytes);
        const item = Object.freeze({
            id: output, mime, metadata, text,
            data: () => bytes, json: () => JSON.parse(text()),
            blob: () => new Blob([bytes], { type: mime }), appendedText: () => undefined,
        });
        await api.renderOutputItem(item, root, signal);
        if (signal.aborted) return;
        const observer = new ResizeObserver(() => send({ op: "resize", height: Math.ceil(root.getBoundingClientRect().height) }));
        observer.observe(root);
        signal.addEventListener("abort", () => observer.disconnect());
    }

    // Whether all of the page is selected, with the other outputs of the cell.
    let whole = false;
    function select(all) {
        if (!all && !whole) return;
        whole = all;
        const selection = getSelection();
        if (all) selection.selectAllChildren(root);
        else selection.removeAllRanges();
    }
    addEventListener("pointerdown", () => {
        if (!whole) return;
        whole = false;
        send({ op: "selectOther" });
    });
    addEventListener("copy", event => {
        if (!whole || !event.isTrusted) return;
        event.preventDefault();
        send({ op: "copyAll" });
    });

    // The notebook scrolls when nothing below the pointer can.
    addEventListener("wheel", event => {
        if (event.defaultPrevented || event.ctrlKey) return;
        const { deltaX: x, deltaY: y } = event;
        const scale = event.deltaMode === 1 ? 20 : 1;
        for (let node = event.target; node?.nodeType === Node.ELEMENT_NODE; node = node.parentElement) {
            const { overflowX, overflowY } = getComputedStyle(node);
            const scrolls = style => style === "auto" || style === "scroll" || node === document.documentElement;
            const down = node.scrollHeight - node.clientHeight - node.scrollTop;
            const right = node.scrollWidth - node.clientWidth - node.scrollLeft;
            if (y && scrolls(overflowY) && (y < 0 ? node.scrollTop > 0 : down > 1)) return;
            if (x && scrolls(overflowX) && (x < 0 ? node.scrollLeft > 0 : right > 1)) return;
        }
        send({ op: "scroll", x: x * scale, y: y * scale });
    }, { passive: true });

    // A page can't go anywhere. The workbench asks before it opens a link.
    addEventListener("click", event => {
        const link = event.target?.closest?.("a[href]");
        if (!link || event.defaultPrevented) return;
        event.preventDefault();
        const name = link.getAttribute("href");
        const place = name.startsWith("#") && document.getElementById(name.slice(1));
        if (place) place.scrollIntoView();
        else if (/^(https?|mailto):/i.test(name)) send({ op: "link", href: link.href });
        else if (/^file:/i.test(name) || !/^[\w-]{2,}:/.test(name)) send({ op: "link", href: name });
    });
    // Keys that leave the page, unless it has a use for them.
    addEventListener("keydown", event => {
        const { key, shiftKey: shift, ctrlKey: control, metaKey: meta, altKey: alt } = event;
        if (event.defaultPrevented || event.isComposing || alt) return;
        const mac = /^Mac/.test(navigator.platform);
        if (key.toLowerCase() === "a" && !shift && (mac ? meta && !control : control && !meta)) {
            // Fields select their own text.
            if (document.activeElement?.closest("input, textarea, [contenteditable]")) return;
            event.preventDefault();
            return send({ op: "selectAll" });
        }
        const held = mac ? control && meta && !shift : control && !meta;
        const move = key === "Escape" && !shift && !control && !meta ? "list"
            : held && key === "ArrowDown" && !shift ? "next"
            : held && key === "ArrowUp" && (mac || shift) ? "text" : undefined;
        if (!move) return;
        event.preventDefault();
        send({ op: "leave", to: move });
    });
    addEventListener("pagehide", dispose);
    addEventListener("message", ({ data }) => {
        if (signal.aborted) return;
        if (data?.op === "dispose") return dispose();
        if (data?.op === "look") return follow(data.look);
        if (data?.op === "select") return select(data.all);
        if (data?.op === "module") return records.get(data.renderer)?.resolve?.(data.src);
        if (data?.op === "message") {
            const listeners = data.renderer == null ? kernel : records.get(data.renderer)?.listeners;
            for (const listener of listeners ?? []) listener(data.message);
        } else if (data?.op === "render" && outputId === undefined) {
            start(data).catch(error => {
                send({ op: "failed", reason: String(error).slice(0, 256) });
                dispose();
            });
        }
    });
})();
