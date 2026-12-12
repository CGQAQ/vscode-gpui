export function activate(context) {
  let decorator;
  return {
    decorate(callback) { decorator = callback; },
    async renderOutputItem(item, element, signal) {
      const { title, value } = item.json();
      element.textContent = title;
      const bar = document.createElement('progress');
      bar.max = 100;
      bar.value = value;
      element.append(bar);
      await decorator?.(bar, element);
      if (context.postMessage) {
        const listener = context.onDidReceiveMessage(reply => {
          if (reply.echo === value && reply.notebook.endsWith('.gpnb') && bar.value === value) {
            element.append(' ' + value + '%');
            context.postMessage('rendered');
          }
        });
        signal.addEventListener('abort', () => listener.dispose());
        context.postMessage(value);
      }
    },
  };
}
