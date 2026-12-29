// WebKit lets a page write to the clipboard only while a key is down. What
// fails goes through the selection of the page.
const { clipboard } = navigator;
if (clipboard) {
  const write = clipboard.writeText.bind(clipboard);
  clipboard.writeText = text => write(text).catch(error => {
    const copy = event => {
      event.preventDefault();
      event.stopImmediatePropagation();
      event.clipboardData.setData('text/plain', text);
    };
    addEventListener('copy', copy, true);
    try {
      if (!document.execCommand('copy')) throw error;
    } finally {
      removeEventListener('copy', copy, true);
    }
  });
}
