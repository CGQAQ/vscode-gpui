// Keeps what the other script says about a key until the workbench asks for it.
(() => {
    const all = [];
    const asks = [];
    globalThis.gpuiHeard = (code, came, prevented) => {
        const told = { came, prevented };
        const at = asks.findIndex(ask => ask.code === code);
        if (at >= 0) return asks.splice(at, 1)[0].answer(told);
        all.push({ code, told, time: performance.now() });
        if (all.length > 9) all.shift();
    };
    globalThis.gpuiKey = code => {
        const now = performance.now();
        // Those that come after it are asked for next.
        const at = all.findIndex(key => key.code === code && now - key.time < 1000);
        if (at >= 0) return all.splice(0, at + 1).at(-1).told;
        return new Promise(answer => asks.push({ code, answer }));
    };
})();
