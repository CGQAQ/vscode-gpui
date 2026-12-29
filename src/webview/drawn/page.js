// Runs beside the scripts of a page, which can't see or change it. A browser
// without a window has no cursor, no lists that open and no clipboard of the
// system, so the workbench hears about them from here.
(() => {
    const tell = message => gpuiTell(JSON.stringify(message));
    const here = document;

    // Where this frame is in the page.
    const place = () => {
        let [x, y] = [0, 0];
        try {
            for (let frame = window.frameElement; frame; frame = frame.ownerDocument.defaultView.frameElement) {
                const box = frame.getBoundingClientRect();
                x += box.x + frame.clientLeft;
                y += box.y + frame.clientTop;
            }
        } catch { /* Another site can't know it. */ }
        return [x, y];
    };

    const inside = (box, x, y) => x >= box.left && x < box.right && y >= box.top && y < box.bottom;
    const buttons = /^(button|checkbox|color|file|hidden|image|radio|range|reset|submit)$/;
    const takesText = element => element?.isContentEditable || element?.tagName === "TEXTAREA"
        || element?.tagName === "INPUT" && !buttons.test(element.type);

    // As a browser does it: a cursor for text above letters, unless the page
    // says something else.
    const shape = (element, x, y) => {
        const wanted = getComputedStyle(element).cursor.split(",").at(-1).trim();
        if (wanted !== "auto") return wanted;
        if (takesText(element)) return "text";
        const text = here.caretRangeFromPoint(x, y)?.startContainer;
        if (text?.nodeType !== 3 || getComputedStyle(text.parentElement).userSelect === "none") return "default";
        const range = here.createRange();
        range.selectNodeContents(text);
        return [...range.getClientRects()].some(box => inside(box, x, y)) ? "text" : "default";
    };

    // One layer above the page, for lists and for the texts of titles.
    const layer = () => {
        const host = here.createElement("div");
        host.popover = "manual";
        host.style.cssText = "all:initial;position:fixed;inset:auto;margin:0;padding:0;border:0;background:none;overflow:visible";
        const root = host.attachShadow({ mode: "closed" });
        (here.body ?? here.documentElement).append(host);
        host.showPopover();
        return { host, root };
    };
    const dark = () => getComputedStyle(here.documentElement).colorScheme.includes("dark");
    const looks = () => dark()
        ? "background:#2b2b2b;color:#ddd;border:1px solid #555" : "background:#fff;color:#222;border:1px solid #999";
    // Next to a box, and always in the window.
    const beside = (host, box, gap) => {
        const own = host.getBoundingClientRect();
        const below = innerHeight - box.bottom - gap;
        const top = own.height <= below || below >= box.top ? box.bottom + gap : box.top - gap - own.height;
        host.style.top = Math.max(0, top) + "px";
        host.style.left = Math.max(0, Math.min(box.left, innerWidth - own.width)) + "px";
    };

    let last = "";
    let title;
    const hideTitle = () => {
        clearTimeout(title?.timer);
        title?.shown?.remove();
        title = undefined;
    };
    addEventListener("mousemove", event => {
        const target = event.composedPath()[0];
        const element = target?.nodeType === 1 ? target : target?.parentElement ?? here.documentElement;
        if (!element) return;
        const cursor = shape(element, event.clientX, event.clientY);
        if (cursor !== last) tell({ type: "cursor", cursor: last = cursor });
        const from = element.closest("[title]");
        if (from === title?.from) return;
        hideTitle();
        if (!from?.title) return;
        const { clientX: x, clientY: y } = event;
        const timer = setTimeout(() => {
            const { host, root } = layer();
            const text = here.createElement("div");
            text.style.cssText = "font:12px sans-serif;padding:3px 7px;border-radius:3px;max-width:400px;white-space:pre-wrap;" + looks();
            text.textContent = from.title;
            root.append(text);
            beside(host, { left: x, top: y, bottom: y }, 18);
            title.shown = host;
        }, 700);
        title = { from, timer };
    }, { capture: true, passive: true });
    for (const name of ["mousedown", "keydown", "wheel", "blur"]) {
        addEventListener(name, hideTitle, { capture: true, passive: true });
    }
    here.addEventListener("mouseleave", () => {
        last = "";
        hideTitle();
    });

    // Lists that open.
    let list;
    const close = () => {
        list?.host.remove();
        list = undefined;
    };
    const opens = select => select?.tagName === "SELECT" && !select.multiple && select.size <= 1 && !select.disabled;
    const choose = index => {
        const { select } = list;
        close();
        if (index < 0 || index === select.selectedIndex) return;
        select.selectedIndex = index;
        for (const name of ["input", "change"]) select.dispatchEvent(new Event(name, { bubbles: true, composed: name === "input" }));
    };
    const mark = index => {
        const row = list.rows.get(index);
        if (!row) return;
        const old = list.rows.get(list.at);
        if (old) old.style.background = "";
        row.style.background = dark() ? "#04395e" : "#cce4f7";
        row.scrollIntoView({ block: "nearest" });
        list.at = index;
    };
    const open = select => {
        close();
        const { host, root } = layer();
        const box = select.getBoundingClientRect();
        const style = getComputedStyle(select);
        const all = here.createElement("div");
        const room = Math.max(innerHeight - box.bottom, box.top) - 4;
        all.style.cssText = `font:${style.font};box-sizing:border-box;min-width:${box.width}px;max-width:${innerWidth}px;`
            + `max-height:${Math.max(60, Math.min(room, 400))}px;overflow:auto;cursor:default;user-select:none;${looks()}`;
        const rows = new Map();
        const add = (text, indent, index) => {
            const row = here.createElement("div");
            row.style.cssText = `padding:2px 8px 2px ${8 + indent}px;white-space:pre;overflow:hidden;text-overflow:ellipsis`;
            row.textContent = text || "\u00a0";
            if (index === undefined) row.style.fontWeight = "bold";
            else {
                rows.set(index, row);
                row.addEventListener("mousemove", () => mark(index));
                row.addEventListener("mouseup", () => choose(index));
            }
            all.append(row);
            return row;
        };
        let group;
        for (const [index, option] of [...select.options].entries()) {
            const parent = option.parentElement;
            if (option.hidden || parent.hidden) continue;
            const grouped = parent.tagName === "OPTGROUP";
            if (grouped && parent !== group) add(parent.label, 0);
            group = parent;
            const off = option.disabled || grouped && parent.disabled;
            const row = add(option.label, grouped ? 12 : 0, off ? undefined : index);
            if (off) row.style.cssText += ";font-weight:normal;opacity:.5";
        }
        root.append(all);
        list = { select, host, rows, at: -1, typed: "", time: 0 };
        beside(host, box, 0);
        mark(select.selectedIndex);
    };
    addEventListener("mousedown", event => {
        const target = event.composedPath()[0];
        if (list) {
            // The list has the button now, also for the rest of this click.
            if (event.composedPath().includes(list.host)) {
                event.preventDefault();
                return event.stopImmediatePropagation();
            }
            const { select } = list;
            close();
            if (select.contains(target)) return event.preventDefault();
        }
        const select = target?.closest?.("select");
        if (event.button || !opens(select) || event.defaultPrevented) return;
        event.preventDefault();
        select.focus({ preventScroll: true });
        open(select);
    }, true);
    addEventListener("keydown", event => {
        if (!list) {
            const wants = event.key === " " || event.key === "F4" || event.altKey && /^Arrow(Up|Down)$/.test(event.key);
            const target = event.composedPath()[0];
            if (wants && opens(target)) {
                event.preventDefault();
                open(target);
            }
            return;
        }
        event.preventDefault();
        event.stopImmediatePropagation();
        const all = [...list.rows.keys()];
        const now = all.indexOf(list.at);
        const to = index => mark(all[Math.max(0, Math.min(all.length - 1, index))]);
        switch (event.key) {
            case "ArrowDown": return to(now + 1);
            case "ArrowUp": return to(now - 1);
            case "PageDown": return to(now + 10);
            case "PageUp": return to(now - 10);
            case "Home": return to(0);
            case "End": return to(all.length - 1);
            case "Enter": case " ": case "Tab": return choose(list.at);
            case "Escape": return close();
        }
        if (event.key.length !== 1 || event.ctrlKey || event.metaKey) return;
        const time = performance.now();
        const same = list.typed === event.key.toLowerCase();
        list.typed = time - list.time < 1000 && !same ? list.typed + event.key.toLowerCase() : event.key.toLowerCase();
        list.time = time;
        const from = list.typed.length === 1 ? now + 1 : now;
        const found = [...all.slice(from), ...all.slice(0, from)]
            .find(index => list.select.options[index].label.trim().toLowerCase().startsWith(list.typed));
        if (found !== undefined) mark(found);
    }, true);
    for (const name of ["resize", "scroll", "wheel"]) {
        addEventListener(name, event => {
            if (list && !event.composedPath().includes(list.host)) close();
        }, { capture: true, passive: true });
    }

    // What is copied goes to the clipboard of the system. Listeners of the
    // page come first, as they can change it.
    const focused = () => {
        let element = here.activeElement;
        while (element?.shadowRoot?.activeElement) element = element.shadowRoot.activeElement;
        return element;
    };
    const selected = () => {
        const field = focused();
        if (field && takesText(field) && !field.isContentEditable) {
            return field.type === "password" ? "" : field.value.slice(field.selectionStart, field.selectionEnd);
        }
        return String(getSelection());
    };
    for (const name of ["copy", "cut"]) {
        addEventListener(name, event => {
            // Scripts can make such events up.
            if (!event.isTrusted) return;
            addEventListener(name, event => {
                if (event.defaultPrevented) {
                    const text = event.clipboardData.getData("text/plain");
                    if (text) tell({ type: "copy", text });
                    return;
                }
                const text = selected();
                event.preventDefault();
                if (!text) return;
                tell({ type: "copy", text });
                if (name === "cut") here.execCommand("delete");
            }, { once: true });
        }, true);
    }
    addEventListener("paste", event => {
        if (!event.isTrusted) return;
        event.preventDefault();
        event.stopImmediatePropagation();
        tell({ type: "paste" });
    }, true);
    globalThis.gpuiPaste = ({ text, image }) => {
        const data = new DataTransfer();
        if (text) data.setData("text/plain", text);
        if (image) {
            const bytes = Uint8Array.from(atob(image), letter => letter.charCodeAt(0));
            data.items.add(new File([bytes], "image.png", { type: "image/png" }));
        }
        const target = focused() ?? here.body;
        const paste = new ClipboardEvent("paste", { clipboardData: data, bubbles: true, cancelable: true, composed: true });
        if (target.dispatchEvent(paste) && text && takesText(target)) here.execCommand("insertText", false, text);
    };

    // An input method shows its suggestions beside the text.
    let caret = "";
    let asked = false;
    const tellCaret = () => {
        asked = false;
        const field = focused();
        const edits = !!takesText(field);
        let box = field?.getBoundingClientRect();
        if (field?.isContentEditable) {
            const range = getSelection().rangeCount && getSelection().getRangeAt(0).getClientRects()[0];
            if (range) box = range;
        }
        const [x, y] = place();
        const now = edits ? { edits, x: x + box.x, y: y + box.y, height: Math.min(box.height, 40) } : { edits };
        const text = JSON.stringify(now);
        if (text === caret) return;
        caret = text;
        tell({ type: "caret", ...now });
    };
    for (const name of ["focusin", "focusout", "input", "selectionchange"]) {
        here.addEventListener(name, () => {
            if (asked) return;
            asked = true;
            setTimeout(tellCaret, 0);
        }, { capture: true, passive: true });
    }

    // A page here always believes that it has the keyboard.
    globalThis.gpuiFocus = (has, quiet) => {
        if (!has) close();
        here.documentElement?.style.setProperty("caret-color", has ? "" : "transparent");
        if (!quiet) dispatchEvent(new Event(has ? "focus" : "blur"));
    };
})();
