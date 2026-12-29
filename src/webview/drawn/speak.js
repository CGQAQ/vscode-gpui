// The first script of each page. Only the page itself can speak to the
// workbench, not its frames.
((word, scripts) => {
    const say = window.gpuiSay;
    delete window.gpuiSay;
    if (window !== window.top || !scripts) return;
    const speak = (kind, text) => say(word + kind + text);
    window.ipc = Object.freeze({ postMessage: text => speak("ipc:", String(text)) });

    // The clipboard of this browser is not the one of the system.
    const own = window.Clipboard?.prototype;
    if (!own) return;
    const waits = new Map();
    let last = 0;
    Object.defineProperty(window, "__gpuiPasted", {
        value(id, text) {
            const wait = waits.get(id);
            waits.delete(id);
            if (!wait) return;
            if (text === null) wait.reject(new DOMException("Read permission denied.", "NotAllowedError"));
            else wait.resolve(text);
        }
    });
    const read = () => new Promise((resolve, reject) => {
        waits.set(++last, { resolve, reject });
        speak("paste:", last);
    });
    own.writeText = async text => speak("copy:", String(text));
    own.readText = async () => read();
    const inText = blob => new Promise((resolve, reject) => {
        const reader = new FileReader();
        reader.onload = () => resolve(reader.result.slice(reader.result.indexOf(",") + 1));
        reader.onerror = () => reject(reader.error);
        reader.readAsDataURL(blob);
    });
    own.write = async ([item]) => {
        if (item.types.includes("image/png")) speak("image:", await inText(await item.getType("image/png")));
        else speak("copy:", await (await item.getType("text/plain")).text());
    };
    own.read = async () => [new ClipboardItem({ "text/plain": new Blob([await read()], { type: "text/plain" }) })];
})
