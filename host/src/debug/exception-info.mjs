// Keep adapter data inert. Never evaluate evaluateName, parse links or load
// files named by a stack trace. Bound both nesting and total display text.
export function exceptionInfo(event, response, failure) {
  let remaining = 65536, truncated = false;
  function text(value) {
    if (typeof value !== 'string') return;
    const part = value.slice(0, remaining);
    if (value.length > part.length) truncated = true;
    remaining -= part.length;
    return part.toWellFormed().trim() || undefined;
  }
  const exceptionId = text(response?.exceptionId);
  const description = text(response?.description) ?? text(event.text) ?? text(event.description);
  const breakMode = text(response?.breakMode);
  const error = text(failure);
  const details = [];
  function visit(item, depth) {
    if (!item || typeof item !== 'object' || Array.isArray(item)) return;
    details.push({
      depth, typeName: text(item.typeName), fullTypeName: text(item.fullTypeName),
      message: text(item.message), evaluateName: text(item.evaluateName), stackTrace: text(item.stackTrace),
    });
    if (!Array.isArray(item.innerException)) return;
    for (const child of item.innerException) {
      if (depth >= 8 || details.length >= 64 || !remaining) {
        truncated = true;
        break;
      }
      visit(child, depth + 1);
    }
  }
  visit(response?.details, 0);
  return { exceptionId, description, breakMode, details, error, truncated };
}
