export async function activate(context) {
  context.setState('decorator');
  const base = await context.getRenderer('test.chart');
  const formatter = await context.getRenderer('test.format');
  if (formatter !== await context.getRenderer('test.format') ||
      await context.getRenderer('test.absent') || context.getState() !== 'decorator') {
    throw new Error('Renderer lookup or state failed');
  }
  base.decorate((bar, element) => {
    const label = formatter.format(bar.value);
    element.append(label);
    context.postMessage('Decorated ' + label);
  });
}
