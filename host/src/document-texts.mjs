// The workbench sends a long text once. After that it says what a small change
// has put in, and which part of the last text this replaces.
export function createDocumentTexts() {
  let last = '';
  return event => {
    if (event.type !== 'document') return event;
    const { within, ...rest } = event;
    if (within) rest.text = last.slice(0, within[0]) + event.text + last.slice(within[1]);
    if (typeof rest.text === 'string') last = rest.text;
    return rest;
  };
}
