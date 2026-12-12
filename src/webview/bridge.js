// Installed by WebKit at document start, before the extension's own scripts.
(() => {
    const key = "vscode.webview.state";
    let acquired = false;
    let state;
    try {
        const saved = sessionStorage.getItem(key);
        if (saved !== null) state = JSON.parse(saved);
    } catch {
        // Storage can be disabled. Keep state in memory for this document.
    }

    Object.defineProperty(window, "acquireVsCodeApi", {
        value() {
            if (acquired) throw new Error("An instance of the VS Code API has already been acquired");
            acquired = true;
            return Object.freeze({
                postMessage(message) {
                    window.ipc.postMessage(JSON.stringify(message));
                },
                getState() {
                    return state;
                },
                setState(value) {
                    state = value;
                    try {
                        if (value === undefined) sessionStorage.removeItem(key);
                        else sessionStorage.setItem(key, JSON.stringify(value));
                    } catch {
                        // The state stays available even when storage is disabled.
                    }
                    return value;
                }
            });
        }
    });
})();
