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
    const settings = Object.freeze({
        lineLimit: 1000, outputScrolling: true, outputWordWrap: false,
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
        for (const record of records.values()) {
            record.resolve?.();
            release(record);
        }
    }

    function context(record) {
        const { id } = record;
        const ctx = {
            workspace: Object.freeze({ isTrusted: true }),
            settings, onDidChangeSettings: () => ({ dispose() {} }),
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

    async function start({ renderer, modules, preloads, output, mime, metadata, data }) {
        outputId = output;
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
        const observer = new ResizeObserver(() => send({ op: "resize", height: root.scrollHeight }));
        observer.observe(root);
        signal.addEventListener("abort", () => observer.disconnect());
    }

    addEventListener("pagehide", dispose);
    addEventListener("message", ({ data }) => {
        if (signal.aborted) return;
        if (data?.op === "dispose") return dispose();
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
