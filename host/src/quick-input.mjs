// MainThreadQuickOpen owns native prompts. Extension objects and validator
// functions stay with ExtHostQuickOpen in the Code - OSS process.
function selection(range) {
  if (Array.isArray(range) && range.length === 2 && range.every(Number.isSafeInteger)) {
    return range.map(n => Math.max(0, n));
  }
}

export function createQuickInput({ request, ext, send }) {
  const waiting = new Map();
  let nextInput = 0;
  let current;
  async function validate(value) {
    try {
      const result = await ext.ExtHostQuickOpen.$validateInput(value);
      if (typeof result === 'string') return result ? { message: result, severity: 3 } : undefined;
      if (result?.content) return { message: result.content, severity: result.severity ?? 3 };
    } catch {
      // A validator can include the input in its exception.
      return { message: 'Unable to validate this input.', severity: 3 };
    }
  }

  function validateInput({ id, revision, value }) {
    const session = current;
    if (!session || session.id !== id || typeof value !== 'string' ||
        !Number.isSafeInteger(revision) || revision <= session.revision) return;
    session.revision = revision;
    session.value = value;
    session.validation = validate(value);
    session.validation.then(validation => {
      if (session === current && revision === session.revision) {
        send({ type: 'inputValidated', id, revision, validation });
      }
    });
  }

  const service = {
    // VS Code may start a picker before the extension's item promise resolves.
    async $show(instance, options, token) {
      let cancellation;
      const items = await new Promise(resolve => {
        waiting.set(instance, resolve);
        cancellation = token.onCancellationRequested(() => resolve(undefined));
      });
      cancellation.dispose();
      waiting.delete(instance);
      if (!items || token.isCancellationRequested) return;
      const many = options.canPickMany === true;
      const choices = items.filter(item => item.type !== 'separator').map(({ handle, label, description, picked }) =>
        ({ handle, label, description, picked: many && picked === true ? true : undefined }));
      const { ok, value } = await request({
        type: 'pick', title: options.title, placeholder: options.placeHolder || options.prompt,
        items: choices, canPickMany: many || undefined,
      }, token);
      if (!ok) return;
      if (!many) return choices.find(item => item.handle === value)?.handle;
      if (!Array.isArray(value)) return;
      // Handles index the original array, which can have gaps for separators.
      const handles = new Set(value);
      return choices.filter(item => handles.has(item.handle)).map(item => item.handle);
    },
    $setItems(instance, items) { waiting.get(instance)?.(items); },
    $setError(instance) { waiting.get(instance)?.(undefined); },
    async $input(options = {}, hasValidator, token) {
      // Code - OSS exposes only the latest validator. Never pass text from
      // a superseded prompt into a new extension's callback.
      const session = { id: ++nextInput, revision: 0 };
      current = session;
      try {
        const { ok, value } = await request({
          type: 'pick', title: options.title, placeholder: options.placeHolder,
          initialValue: options.value, options: {
            prompt: options.prompt, password: options.password,
            selection: selection(options.valueSelection), ignoreFocusOut: options.ignoreFocusOut,
            validator: hasValidator ? session.id : undefined,
          },
        }, token);
        if (!ok || session !== current || typeof value !== 'string') return;
        if (hasValidator) {
          const result = await (value === session.value ? session.validation : validate(value));
          if (session !== current || result?.severity === 3) return;
        }
        return value;
      } finally {
        if (session === current) current = undefined;
      }
    },
  };
  return { service, events: { validateInput } };
}
