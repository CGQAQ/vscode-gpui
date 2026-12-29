// Runs beside the scripts of a site in a browser tab, and tells the workbench
// what the tab needs: the title, the icon, and where someone wants a menu.
(() => {
    if (location.protocol === "chrome-extension:") return;
    const tell = message => gpuiTell(JSON.stringify(message));
    const here = document;

    if (window === window.top) {
        let title;
        let icon;
        // Large pictures get small again, but small ones never get sharp.
        const size = link => {
            if (link.type === "image/svg+xml" || link.sizes?.value === "any") return 48;
            const width = parseInt(link.sizes?.value) || 16;
            return width > 64 ? 64 / width : width;
        };
        const look = () => {
            if (here.title !== title) tell({ type: "title", title: title = here.title });
            const links = [...here.querySelectorAll("link[rel~='icon' i]")].filter(link => link.href);
            const best = links.sort((one, other) => size(other) - size(one))[0];
            const wanted = best?.href ?? (/^https?:$/.test(location.protocol) ? new URL("/favicon.ico", location.href).href : "");
            if (here.readyState !== "loading" && wanted !== icon) tell({ type: "icon", icon: icon = wanted });
        };
        let soon;
        const later = () => {
            soon ??= setTimeout(() => {
                soon = undefined;
                look();
            }, 20);
        };
        const start = () => {
            look();
            const watch = new MutationObserver(later);
            watch.observe(here.head ?? here, { childList: true, subtree: true, characterData: true, attributes: true, attributeFilter: ["href", "rel"] });
        };
        if (here.readyState === "loading") here.addEventListener("DOMContentLoaded", start);
        else start();
        addEventListener("pageshow", event => {
            if (!event.persisted) return;
            title = icon = undefined;
            look();
        });
    }

    const takesText = element => element?.isContentEditable || element?.tagName === "TEXTAREA"
        || element?.tagName === "INPUT" && !/^(button|checkbox|color|file|hidden|image|radio|range|reset|submit)$/.test(element.type);
    addEventListener("contextmenu", event => {
        if (!event.isTrusted) return;
        const path = event.composedPath();
        // Scripts of the page can want the click for themselves.
        setTimeout(() => {
            if (event.defaultPrevented) return;
            const link = path.find(element => /^(a|area)$/i.test(element.tagName ?? "") && element.href);
            const image = path[0]?.tagName === "IMG" ? path[0].currentSrc : "";
            const field = path[0]?.closest?.("input, textarea");
            const marked = field && takesText(field) ? field.selectionStart !== field.selectionEnd : !getSelection().isCollapsed;
            tell({
                type: "menu", x: event.clientX, y: event.clientY,
                link: link ? String(link.href.baseVal ?? link.href) : null, image: image || null,
                selection: marked, editable: !!takesText(path.find(element => element.nodeType === 1))
            });
        }, 0);
    }, true);
})();
