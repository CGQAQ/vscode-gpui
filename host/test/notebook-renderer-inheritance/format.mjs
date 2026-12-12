export function activate(context) {
  context.setState('formatter');
  return {
    format(value) {
      if (globalThis.metrics !== 'active' || !globalThis.staticPreload) throw new Error('No kernel preload');
      if (context.getState() !== 'formatter') throw new Error('Incorrect renderer state');
      return value + '%';
    },
    renderOutputItem(item, element) { element.textContent = this.format(item.json().value); },
  };
}
