(() => {
    if (window !== window.top) return;
    const defaults = {
        "font-family": "-apple-system, Segoe UI, sans-serif",
        "font-size": "13px",
        "font-weight": "400",
        "foreground": "#cccccc",
        "descriptionForeground": "#9d9d9d",
        "focusBorder": "#0078d4",
        "editor-background": "#1f1f1f",
        "editor-foreground": "#cccccc",
        "editor-font-family": "Menlo, Consolas, monospace",
        "editor-font-size": "13px",
        "editor-font-weight": "400",
        "editor-font-feature-settings": "\"liga\" off, \"calt\" off",
        "editor-selectionBackground": "#264f78",
        "sideBar-background": "#181818",
        "panel-border": "#2b2b2b",
        "button-background": "#0078d4",
        "button-foreground": "#ffffff",
        "button-hoverBackground": "#026ec1",
        "button-secondaryBackground": "#313131",
        "button-secondaryForeground": "#cccccc",
        "button-secondaryHoverBackground": "#3c3c3c",
        "input-background": "#313131",
        "input-foreground": "#cccccc",
        "input-border": "#3c3c3c",
        "textLink-foreground": "#4daafc",
        "textLink-activeForeground": "#4daafc",
        "textCodeBlock-background": "#2b2b2b",
        "errorForeground": "#f85149",
        "list-hoverBackground": "#2a2d2e",
        "list-activeSelectionBackground": "#04395e"
    };
    const classes = { dark: "vscode-dark", light: "vscode-light", hcDark: "vscode-high-contrast",
        hcLight: "vscode-high-contrast-light" };
    let current = { kind: "dark", id: "Dark 2026", label: "Dark 2026", colors: {} };
    let keys = [];
    const still = window.matchMedia("(prefers-reduced-motion: reduce)");
    still.addEventListener("change", () => apply());
    function apply() {
        const root = document.documentElement.style;
        for (const key of keys) root.removeProperty("--vscode-" + key);
        const vars = { ...defaults, ...current.fonts };
        for (const [key, value] of Object.entries(current.colors)) {
            vars[key.replaceAll(".", "-")] = value;
        }
        keys = Object.keys(vars);
        for (const key of keys) root.setProperty("--vscode-" + key, vars[key]);
        root.setProperty("--text-link-decoration", current.links ? "underline" : "none");
        root.colorScheme = current.kind === "light" || current.kind === "hcLight" ? "light" : "dark";
        const body = document.body;
        if (!body) return;
        body.classList.remove(...Object.values(classes));
        const kind = classes[current.kind] || classes.dark;
        body.classList.add(kind);
        body.classList.toggle("vscode-reduce-motion",
            current.motion === "on" || current.motion !== "off" && still.matches);
        body.dataset.vscodeThemeId = current.id;
        body.dataset.vscodeThemeKind = kind;
        body.dataset.vscodeThemeName = current.label;
    }
    Object.defineProperty(window, "__gpuiColorTheme", {
        value(theme) {
            current = theme;
            if (document.readyState !== "loading") apply();
        },
    });
    document.addEventListener("DOMContentLoaded", () => {
        apply();
        const style = document.createElement("style");
        style.textContent = `
        :where(body) { margin: 0; padding: 0 20px; color: var(--vscode-editor-foreground);
            background: var(--vscode-editor-background); font: var(--vscode-font-size) var(--vscode-font-family); }
        :where(a) { color: var(--vscode-textLink-foreground); }
        :where(p > a) { text-decoration: var(--text-link-decoration); }
        :where(code, pre) { font-family: var(--vscode-editor-font-family); }
    `;
        document.head.prepend(style);
    }, {once: true});
})();
