// The initial document is static. Even HTML output travels as bytes, and
// only the installed renderer decides how to display the item.
(() => {
    const bridge = acquireVsCodeApi();
    const root = document.getElementById("output");
    const controller = new AbortController();
    const listeners = new Set();
    const event = listener => {
        listeners.add(listener);
        return { dispose: () => listeners.delete(listener) };
    };
    let api, id, started = false;

    function dispose() {
        if (controller.signal.aborted) return;
        controller.abort();
        listeners.clear();
        api?.disposeOutputItem?.(id);
    }

    async function start({ src, renderer, messaging, output, mime, metadata, data }) {
        id = output;
        const module = await import(src);
        if (controller.signal.aborted) return;
        const context = {
            workspace: Object.freeze({ isTrusted: true }),
            settings: Object.freeze({
                lineLimit: 1000, outputScrolling: true, outputWordWrap: false,
                linkifyFilePaths: false, minimalError: false,
            }),
            onDidChangeSettings: () => ({ dispose() {} }),
            setState: bridge.setState,
            getState: bridge.getState,
            getRenderer: async other => other === renderer ? api : undefined,
        };
        if (messaging) {
            context.postMessage = message => bridge.postMessage({ op: "message", message });
            context.onDidReceiveMessage = event;
            bridge.postMessage({ op: "ready" });
        }
        api = await module.activate(Object.freeze(context));
        if (controller.signal.aborted) return;
        const bytes = Uint8Array.from(atob(data), c => c.charCodeAt(0));
        const text = () => new TextDecoder().decode(bytes);
        const item = Object.freeze({
            id, mime, metadata, text,
            data: () => bytes,
            json: () => JSON.parse(text()),
            blob: () => new Blob([bytes], { type: mime }),
            appendedText: () => undefined,
        });
        await api.renderOutputItem(item, root, controller.signal);
        if (controller.signal.aborted) return;
        const observer = new ResizeObserver(() => {
            bridge.postMessage({ op: "resize", height: root.scrollHeight });
        });
        observer.observe(root);
        controller.signal.addEventListener("abort", () => observer.disconnect());
    }

    addEventListener("pagehide", dispose);
    addEventListener("message", ({ data }) => {
        if (data?.op === "dispose") return dispose();
        if (data?.op === "message") {
            for (const listener of listeners) listener(data.message);
        } else if (data?.op === "render" && !started) {
            started = true;
            start(data).catch(error => {
                bridge.postMessage({ op: "failed", reason: String(error).slice(0, 256) });
                dispose();
            });
        }
    });
})();
