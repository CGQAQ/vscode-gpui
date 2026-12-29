// The first script of each document in a browser tab. A browser without a
// window refuses what it would have to ask for, so the workbench asks first.
(name => {
    const ask = window.gpuiAsk;
    delete window.gpuiAsk;
    if (!ask) return;
    const waits = new Map();
    let last = 0;
    Object.defineProperty(window, name, {
        value(id, answer) {
            waits.get(id)?.(answer);
            waits.delete(id);
        }
    });
    const { stringify } = JSON;
    const wish = (type, more) => new Promise(done => {
        waits.set(++last, done);
        ask(stringify({ type, id: last, ...more }));
    });
    const right = name => wish("right", { right: name });
    // Pages see the same function as before, with another beginning.
    const change = (owner, name, made) => {
        const own = owner?.[name];
        if (typeof own !== "function") return;
        const changed = { [name](...given) { return made(own, this, given); } }[name];
        Object.defineProperty(owner, name, { value: changed, configurable: true, enumerable: true, writable: true });
    };

    const places = window.Geolocation?.prototype;
    change(places, "getCurrentPosition", (own, here, given) => {
        right("location").then(() => own.apply(here, given));
    });
    const watches = new Map();
    let watch = 0;
    change(places, "watchPosition", (own, here, given) => {
        const id = ++watch;
        watches.set(id, 0);
        right("location").then(() => {
            if (watches.has(id)) watches.set(id, own.apply(here, given));
        });
        return id;
    });
    change(places, "clearWatch", (own, here, [id]) => {
        const real = watches.get(id);
        watches.delete(id);
        if (real) own.call(here, real);
    });
    change(window.MediaDevices?.prototype, "getUserMedia", async (own, here, given) => {
        for (const [kind, name] of [["video", "camera"], ["audio", "microphone"]]) {
            if (given[0]?.[kind]) await right(name);
        }
        return own.apply(here, given);
    });

    // The clipboard of this browser is not the one of the system.
    const board = window.Clipboard?.prototype;
    const refused = () => new DOMException("Document is not focused or has no permission.", "NotAllowedError");
    const put = async more => {
        if (!await wish("copy", more)) throw refused();
    };
    const read = async () => {
        await right("clipboard");
        const text = await wish("paste");
        if (typeof text !== "string") throw refused();
        return text;
    };
    const inText = blob => new Promise((done, fail) => {
        const reader = new FileReader();
        reader.onload = () => done(reader.result.slice(reader.result.indexOf(",") + 1));
        reader.onerror = () => fail(reader.error);
        reader.readAsDataURL(blob);
    });
    change(board, "writeText", (_, __, [text]) => put({ text: String(text) }));
    change(board, "readText", read);
    change(board, "write", async (_, __, [[item]]) => {
        if (item.types.includes("image/png")) await put({ image: await inText(await item.getType("image/png")) });
        else await put({ text: await (await item.getType("text/plain")).text() });
    });
    change(board, "read", async () => {
        const text = new Blob([await read()], { type: "text/plain" });
        return [new ClipboardItem({ "text/plain": text })];
    });
})
