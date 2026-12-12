document.addEventListener("DOMContentLoaded", () => {
    const vars = {
        "font-family": "-apple-system, sans-serif",
        "font-size": "13px",
        "font-weight": "400",
        "foreground": "#cccccc",
        "descriptionForeground": "#9d9d9d",
        "focusBorder": "#0078d4",
        "editor-background": "#1f1f1f",
        "editor-foreground": "#cccccc",
        "editor-font-family": "Menlo, monospace",
        "editor-font-size": "13px",
        "editor-font-weight": "400",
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
    const root = document.documentElement.style;
    for (const [key, value] of Object.entries(vars)) root.setProperty("--vscode-" + key, value);
    root.colorScheme = "dark";
    const body = document.body;
    if (!body) return;
    body.classList.add("vscode-dark");
    body.dataset.vscodeThemeId = "Default Dark Modern";
    body.dataset.vscodeThemeKind = "vscode-dark";
    body.dataset.vscodeThemeName = "Dark Modern";
    const style = document.createElement("style");
    style.textContent = `
        :where(body) { margin: 0; padding: 0 20px; color: var(--vscode-editor-foreground);
            background: var(--vscode-editor-background); font: var(--vscode-font-size) var(--vscode-font-family); }
        :where(a) { color: var(--vscode-textLink-foreground); }
        :where(code, pre) { font-family: var(--vscode-editor-font-family); }
    `;
    document.head.prepend(style);
}, {once: true});
