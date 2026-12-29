// The first script of each document in a browser tab. A browser without a
// window refuses what it would have to ask for, and the web view of macOS does
// not even know who could answer. So the workbench asks, and answers there.
// `known` has what the sites may do, if the browser itself does not know it.
((name, known) => {
    const { stringify, parse } = JSON;
    let wish;
    if (known) {
        const port = window.webkit?.messageHandlers?.gpuiAsk;
        if (!port) return;
        wish = async (type, more) => parse(await port.postMessage(stringify({ type, ...more })));
    } else {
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
        wish = (type, more) => new Promise(done => {
            waits.set(++last, done);
            ask(stringify({ type, id: last, ...more }));
        });
    }
    const mine = { ...known?.[location.origin] ?? known?.[location.href.replace(/[?#].*/s, "")] };
    // Whether the site may. Nothing means that nobody decided it.
    const right = async name => mine[name] = await wish("right", { right: name });
    // Pages see the same function as before, with another beginning.
    const change = (owner, name, made) => {
        const own = owner?.[name];
        if (typeof own !== "function") return;
        const changed = { [name](...given) { return made(own, this, given); } }[name];
        Object.defineProperty(owner, name, { value: changed, configurable: true, enumerable: true, writable: true });
    };

    const places = window.Geolocation?.prototype;
    if (known) here(places);
    else {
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
    }

    // The app finds the place, as WebKit has nobody to ask for it.
    function here(places) {
        const made = (kind, values) => {
            const all = Object.entries(values).map(([key, value]) => [key, { value, enumerable: true }]);
            return Object.create(window[kind]?.prototype ?? Object.prototype, Object.fromEntries(all));
        };
        const find = async (key, options, after) => {
            if (!isSecureContext) return { code: 1, message: "Only secure origins can use the location" };
            if (await right("location") !== true) return { code: 1, message: "User denied Geolocation" };
            const most = options?.timeout;
            const late = new Promise(done => {
                if (Number.isFinite(most)) setTimeout(done, Math.max(0, most), { code: 3, message: "Timeout expired" });
            });
            return Promise.race([wish("place", { key, after }), late]);
        };
        const tell = (found, shown, failed) => {
            if (!found?.coords) return failed?.(made("GeolocationPositionError", found ?? { code: 2, message: "Position unavailable" }));
            const coords = made("GeolocationCoordinates", found.coords);
            shown(made("GeolocationPosition", { coords, timestamp: found.timestamp }));
        };
        // A computer on a desk hears of its place only once in a while.
        const since = options => Date.now() - Math.max(60_000, Number(options?.maximumAge) || 0);
        const check = shown => {
            if (typeof shown !== "function") throw new TypeError("The first argument must be a function");
        };
        const key = () => `${Date.now()} ${Math.random()}`;
        change(places, "getCurrentPosition", (_, __, [shown, failed, options]) => {
            check(shown);
            const own = key();
            find(own, options, since(options)).then(found => {
                if (!found?.coords) wish("noplace", { key: own });
                tell(found, shown, failed);
            });
        });
        const watches = new Map();
        let watch = 0;
        change(places, "watchPosition", (_, __, [shown, failed, options]) => {
            check(shown);
            const id = ++watch, own = key();
            watches.set(id, own);
            (async () => {
                let after = since(options);
                while (watches.has(id)) {
                    const found = await find(own, options, after);
                    if (!watches.has(id)) return;
                    try {
                        tell(found, shown, failed);
                    } catch (error) {
                        setTimeout(() => { throw error; });
                    }
                    if (found?.code === 1) return watches.delete(id);
                    // Only the first place has to come in time.
                    if (found?.coords) [after, options] = [found.timestamp, undefined];
                    else await new Promise(done => setTimeout(done, 5000));
                }
            })();
            return id;
        });
        change(places, "clearWatch", (_, __, [id]) => {
            if (watches.has(id)) wish("noplace", { key: watches.get(id) });
            watches.delete(id);
        });
    }

    // Notifications. The system shows them, and a click comes back here.
    const Native = window.Notification;
    const speaks = isSecureContext && window.top === window;
    const state = () => {
        if (!speaks) return "denied";
        if (!known && Native) return Native.permission;
        return { true: "granted", false: "denied" }[mine.notifications] ?? "default";
    };
    let count = 0;
    class Notification extends EventTarget {
        #key;
        constructor(title, options) {
            if (!arguments.length) throw new TypeError("Failed to construct 'Notification': 1 argument required, but only 0 present.");
            super();
            const facts = {
                title: String(title), body: "", tag: "", icon: "", badge: "", image: "", lang: "", dir: "auto",
                data: null, silent: null, requireInteraction: false, renotify: false, timestamp: Date.now(), actions: []
            };
            for (const name of Object.keys(facts)) {
                const value = name === "title" ? undefined : options?.[name];
                Object.defineProperty(this, name, { value: value ?? facts[name], enumerable: true });
            }
            this.#key = this.tag ? `t${this.tag}` : `n${++count}`;
            for (const type of ["click", "close", "error", "show"]) {
                this[`on${type}`] = null;
                this.addEventListener(type, event => this[`on${type}`]?.(event));
            }
            this.#show();
        }
        async #show() {
            const tell = type => this.dispatchEvent(new Event(type, { cancelable: type === "click" }));
            const { title, body } = this;
            const end = state() === "granted" ? wish("notify", { key: this.#key, title, body: String(body) }) : "error";
            // The page adds its listeners first.
            await undefined;
            if (end !== "error") tell("show");
            const how = await end;
            if (how === "click") tell("click");
            tell(how === "error" ? "error" : "close");
        }
        close() {
            wish("unnotify", { key: this.#key });
        }
        static get permission() {
            return state();
        }
        static get maxActions() {
            return 0;
        }
        static async requestPermission(done) {
            if (speaks) await right("notifications");
            done?.(state());
            return state();
        }
    }
    if (known || Native) {
        Object.defineProperty(window, "Notification", { value: Notification, configurable: true, writable: true });
        const worker = window.ServiceWorkerRegistration?.prototype;
        if (worker) worker.showNotification = async (title, options) => {
            if (state() !== "granted") throw new TypeError("No notification permission has been granted for this origin.");
            new Notification(title, options);
        };
    }

    // The clipboard of a browser without a window is not the one of the system,
    // and WebKit wants another click each time.
    const board = window.Clipboard?.prototype;
    const refused = () => new DOMException("Document is not focused or has no permission.", "NotAllowedError");
    const read = async () => {
        await right("clipboard");
        const text = await wish("paste");
        if (typeof text !== "string") throw refused();
        return text;
    };
    change(board, "readText", read);
    if (known) {
        const names = { geolocation: "location", notifications: "notifications", "clipboard-read": "clipboard" };
        change(window.Permissions?.prototype, "query", async (own, here, given) => {
            const name = names[given[0]?.name];
            if (!name) return own.apply(here, given);
            const status = new EventTarget();
            const now = { true: "granted", false: "denied" }[mine[name]] ?? "prompt";
            status.onchange = null;
            Object.defineProperty(status, "name", { value: given[0].name, enumerable: true });
            Object.defineProperty(status, "state", { value: now, enumerable: true });
            return status;
        });
        return;
    }
    const put = async more => {
        if (!await wish("copy", more)) throw refused();
    };
    const inText = blob => new Promise((done, fail) => {
        const reader = new FileReader();
        reader.onload = () => done(reader.result.slice(reader.result.indexOf(",") + 1));
        reader.onerror = () => fail(reader.error);
        reader.readAsDataURL(blob);
    });
    change(board, "writeText", (_, __, [text]) => put({ text: String(text) }));
    change(board, "write", async (_, __, [[item]]) => {
        if (item.types.includes("image/png")) await put({ image: await inText(await item.getType("image/png")) });
        else await put({ text: await (await item.getType("text/plain")).text() });
    });
    change(board, "read", async () => {
        const text = new Blob([await read()], { type: "text/plain" });
        return [new ClipboardItem({ "text/plain": text })];
    });
})
