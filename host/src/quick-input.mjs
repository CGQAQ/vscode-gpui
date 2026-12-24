import { choices, liveInputs, valueSelection } from './live-input.mjs';

// MainThreadQuickOpen owns native prompts. Extension objects and validator
// functions stay with ExtHostQuickOpen in the Code - OSS process.
export function createQuickInput({ request, ext, send }) {
  const live = liveInputs({ ext, send });
  const waiting = new Map();
  let focusedPick;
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
    ...live.service,
    // VS Code may start a picker before the extension's item promise resolves.
    async $show(instance, options, token) {
      focusedPick = undefined;
      let cancellation;
      const items = await new Promise(resolve => {
        waiting.set(instance, resolve);
        cancellation = token.onCancellationRequested(() => resolve(undefined));
      });
      cancellation.dispose();
      waiting.delete(instance);
      if (!items || token.isCancellationRequested) return;
      const many = options.canPickMany === true;
      const rows = choices(items, many);
      focusedPick = { instance, rows };
      const { ok, value } = await request({
        type: 'pick', title: options.title, placeholder: options.placeHolder || options.prompt,
        items: rows, canPickMany: many || undefined,
        options: { focusId: instance, matchDescription: !!options.matchOnDescription,
          matchDetail: !!options.matchOnDetail, ignoreFocusOut: !!options.ignoreFocusLost },
      }, token);
      if (focusedPick?.instance === instance) focusedPick = undefined;
      if (!ok) return;
      if (!many) return rows.find(item => item.handle === value)?.handle;
      if (!Array.isArray(value)) return;
      // Handles index the original array, which can have gaps for separators.
      const handles = new Set(value);
      return rows.filter(item => handles.has(item.handle)).map(item => item.handle);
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
            selection: valueSelection(options.valueSelection), ignoreFocusOut: options.ignoreFocusOut,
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
  function focusPick({ id, handle }) {
    if (focusedPick?.instance === id && focusedPick.handle !== handle &&
        focusedPick.rows.some(item => item.handle === handle)) {
      focusedPick.handle = handle;
      return ext.ExtHostQuickOpen.$onItemSelected(handle);
    }
  }
  return { service, choose: live.choose, events: { validateInput, focusPick, quickInput: live.onEvent } };
}
