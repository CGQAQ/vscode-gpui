const api = acquireVsCodeApi();
const title = document.querySelector('h1');
const summary = document.querySelector('p');
const content = document.querySelector('section');
const hex = value => value.toString(16).padStart(2, '0').toUpperCase();

let pendingEdit = false;
window.addEventListener('message', ({ data }) => {
  if (data.command === 'editFirst') {
    const input = content.querySelector('input');
    if (!input) { pendingEdit = true; return; }
    if (input.type === 'checkbox') input.click();
    else {
      input.value = hex((parseInt(input.value, 16) + 1) % 256);
      input.dispatchEvent(new Event('change'));
    }
    return;
  }
  content.replaceChildren();
  if (data.mode === 'checklist') {
    const checked = data.items.filter(item => item.checked).length;
    title.textContent = 'Checklist';
    summary.textContent = data.items.length
      ? `${checked} of ${data.items.length} complete${data.dirty ? ' · Unsaved' : ''}`
      : 'Use Reopen Editor With… → Text Editor to add tasks like “- [ ] Check the build”.';
    for (const item of data.items) {
      const label = document.createElement('label');
      const input = document.createElement('input');
      input.type = 'checkbox';
      input.checked = item.checked;
      input.onchange = () => api.postMessage({ type: 'edit', index: item.index, version: data.version });
      label.append(input, item.label);
      content.append(label);
    }
  } else if (data.mode === 'hex') {
    title.textContent = 'Hex Editor';
    summary.textContent = `${data.length} bytes · Edit a byte and press Enter`;
    // The page can close and come back with the next start of the editor.
    api.setState({ offset: data.offset });
    const grid = document.createElement('div');
    data.bytes.forEach((byte, i) => {
      const index = data.offset + i;
      if (i % 16 === 0) {
        const address = document.createElement('span');
        address.textContent = hex(index).padStart(8, '0');
        grid.append(address);
      }
      const input = document.createElement('input');
      input.maxLength = 2;
      input.value = hex(byte);
      input.setAttribute('aria-label', 'Byte ' + index);
      input.onfocus = () => input.select();
      input.onchange = () => {
        if (/^[0-9a-f]{2}$/i.test(input.value)) api.postMessage({ type: 'edit', index, value: parseInt(input.value, 16) });
        else input.value = hex(byte);
      };
      grid.append(input);
    });
    content.append(grid);
    for (const [text, offset] of [['Previous', data.offset - 256], ['Next', data.offset + 256]]) {
      const button = document.createElement('button');
      button.textContent = text;
      button.disabled = offset < 0 || offset >= data.length;
      button.onclick = () => api.postMessage({ type: 'page', offset });
      content.append(button);
    }
  }
  if (pendingEdit && content.querySelector('input')) {
    pendingEdit = false;
    window.postMessage({ command: 'editFirst' }, '*');
  }
});
api.postMessage({ type: 'ready' });
const { offset } = api.getState() ?? {};
if (offset) api.postMessage({ type: 'page', offset });
