// Keep validation independent of resource groups. A cursor move should never
// cause the host to serialize an entire changeset.
export function createScmValidation({ providers, api, send }) {
  function cancel(p) {
    clearTimeout(p?.validationJob?.timer);
    if (p) p.validationJob = undefined;
  }

  function display(p, value, type) {
    const message = typeof value === 'string' ? value : value?.value;
    const v = typeof message === 'string' && message && [0, 1, 2].includes(type)
      ? { message, severity: 3 - type } : undefined;
    const { input, handle } = p;
    if (!v && !input.validation) return;
    input.validation = v;
    // Pending registration or an input replacement includes this state.
    if (!p.pending) send({ type: 'scmValidation', handle, text: input.text, revision: input.revision,
      cursor: input.cursor, validation: v });
  }

  function refresh(p, cursor = p.input.text.length) {
    cancel(p);
    const input = p.input;
    input.cursor = cursor;
    display(p);
    if (!p.validate || !input.enabled || !input.visible) return;
    const job = p.validationJob = {};
    job.timer = setTimeout(async () => {
      let result;
      try {
        result = await api.$validateInput(p.handle, input.text, cursor);
      } catch {
        // Keep extension exceptions containing draft text out of logs.
        result = ['Unable to validate this input.', 0];
      }
      if (p.validationJob !== job) return;
      p.validationJob = undefined;
      display(p, result?.[0], result?.[1]);
    }, 200).unref();
  }

  return {
    cancel, refresh,
    service: {
      $setValidationProviderIsEnabled(handle, enabled) {
        const p = providers.get(handle);
        if (!p) return;
        p.validate = enabled;
        refresh(p, p.input.cursor);
      },
      $showValidationMessage(handle, message, type) {
        const p = providers.get(handle);
        if (!p?.input.visible || !p.input.enabled) return;
        cancel(p);
        display(p, message, type);
        if (!p.input.validation) return;
        const job = p.validationJob = {};
        job.timer = setTimeout(() => {
          if (p.validationJob !== job) return;
          p.validationJob = undefined;
          display(p);
        }, [10000, 8000, 5000][type]).unref();
      },
    },
    shutdown() { for (const p of providers.values()) cancel(p); },
  };
}
