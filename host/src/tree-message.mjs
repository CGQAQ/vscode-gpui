// The text above the rows of a tree. In Markdown, a line that is nothing but a
// link becomes a button, as in empty views.
import { hoverPart } from './hovers.mjs';
import { welcomeLines } from './views-welcome.mjs';

export function messageParts(message) {
  // An empty text takes away the message with its room.
  if (typeof message === 'string') return message.trim() ? [{ plain: message }] : undefined;
  const parts = (message?.value ?? '').split('\n').flatMap(line => {
    const [button] = welcomeLines(line);
    if (button?.button) return [{ button }];
    const text = hoverPart([{ ...message, value: line }])?.contents[0];
    return text ? [{ text }] : [];
  });
  return parts.length ? parts : undefined;
}
