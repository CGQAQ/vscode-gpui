import { liveInputs } from './live-input.mjs';

/** VS Code waits so long for more letters before it asks for a check. */
const PAUSE = 100;

// MainThreadQuickOpen owns native prompts. Extension objects and validator
// functions stay with ExtHostQuickOpen in the Code - OSS process.
export function createQuickInput({ ext, send, folders }) {
  const live = liveInputs({ ext, send, folders });
  // Lists whose rows have not come yet.
  const waiting = new Map();
  // A list that opens in a moment.
  let opening;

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

  /** Shows it, and closes it with the first answer or when nobody wants one any more. */
  function ask(properties, token, events) {
    // In VS Code, this one would be on the screen for a moment.
    if (token?.isCancellationRequested) return live.leave();
    return new Promise(resolve => {
      const finish = answer => {
        cancellation?.dispose();
        if (input.close()) resolve(answer);
      };
      const input = live.open(properties, { $onDidHide: () => finish(), ...events(finish, () => input) });
      const cancellation = token?.onCancellationRequested(() => finish());
    });
  }

  async function pick(contents, options, token) {
    // Rows that are there already come together with the list.
    const soon = Promise.race([contents.catch(() => {}), new Promise(resolve => setImmediate(resolve))]);
    const [early] = await (opening = Promise.all([soon, opening?.then(() => {})]));
    const many = !!options.canPickMany;
    const rows = items => ({ busy: false, items,
      ...many && { selectedItems: items.filter(item => item.picked).map(item => item.handle) } });
    return ask({
      type: 'quickPick', title: options.title, placeholder: options.placeHolder, prompt: options.prompt, canSelectMany: many,
      ignoreFocusOut: options.ignoreFocusLost, matchOnDescription: options.matchOnDescription, matchOnDetail: options.matchOnDetail,
      ...early ? rows(early) : { busy: true },
    }, token, (finish, input) => {
      if (!early) contents.then(items => input().set(rows(items)), () => finish());
      return {
        $onDidChangeActive(_, [handle]) { if (handle !== undefined) ext.ExtHostQuickOpen.$onItemSelected(handle); },
        $onDidChangeSelection(_, [handle]) { if (!many && handle !== undefined) finish(handle); },
        $onDidAccept() {
          const { activeItems: [active], selectedItems } = input().state;
          if (many) finish(selectedItems);
          else if (active !== undefined) finish(active);
        },
      };
    });
  }

  const service = {
    ...live.service,
    async $show(instance, options, token) {
      const contents = new Promise((resolve, reject) => waiting.set(instance, { resolve, reject }));
      try { return await pick(contents, options, token); }
      finally { waiting.delete(instance); }
    },
    $setItems(instance, items) { waiting.get(instance)?.resolve(items); },
    $setError(instance, error) { waiting.get(instance)?.reject(error); },
    async $input(options = {}, hasValidator, token) {
      // It takes the place of a list that opens earlier.
      await opening;
      const { title, prompt, password, valueSelection, ignoreFocusOut } = options ?? {};
      let checked = options?.value || '';
      let result = hasValidator ? validate(checked) : undefined;
      let timer;
      const check = value => {
        if (hasValidator && value !== checked) result = validate(checked = value);
        return result;
      };
      return ask({
        type: 'inputBox', title, prompt, password, valueSelection, ignoreFocusOut, placeholder: options?.placeHolder, value: checked,
      }, token, (finish, input) => {
        // Another text can be there when the answer comes.
        const show = (value, found) => {
          if (value === checked) input().set({ validationMessage: found?.message, severity: found?.severity ?? 0 });
        };
        const end = answer => {
          clearTimeout(timer);
          finish(answer);
        };
        return {
          $onDidHide: () => end(),
          $onDidChangeValue(_, value) {
            if (!hasValidator) return;
            clearTimeout(timer);
            timer = setTimeout(async () => show(value, await check(value)), PAUSE);
          },
          async $onDidAccept() {
            const { value } = input().state;
            const found = await check(value);
            if (found?.severity === 3) show(value, found);
            else end(value);
          },
        };
      });
    },
  };
  return { service, choose: live.choose, open: live.open, tip: live.tip, ready: () => opening, events: { quickInput: live.onEvent } };
}
