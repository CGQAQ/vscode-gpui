// As in Code - OSS: a page of an extension keeps a key from the workbench if it
// stops the event on its way. A page of the web only has to prevent what the
// key would do.
(tell => {
    addEventListener("keydown", event => {
        if (!event.isTrusted || !(event.ctrlKey || event.altKey || event.metaKey || /^(Escape|F\d+)$/.test(event.key))) return;
        let came = false;
        const last = other => { came ||= other === event; };
        // Those of the page are there already, so this one is the last.
        addEventListener("keydown", last);
        setTimeout(() => {
            removeEventListener("keydown", last);
            tell(event.keyCode, came, event.defaultPrevented);
        });
    }, true);
})
