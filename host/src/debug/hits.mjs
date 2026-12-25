/** Whether a program stopped at a breakpoint. Debuggers that do not name the
 * ones that were hit leave only the place of the top frame to compare. */
export function isHit(bp, result, ids, frame) {
  if (ids) return result?.id != null && ids.includes(result.id);
  if (!frame || (bp.generated ? bp.generated.uri !== frame.uri : !bp.path || bp.path !== frame.path)) return false;
  const line = result?.line ?? bp.line + 1;
  const column = result?.column ?? (bp.character > 0 ? bp.character + 1 : undefined);
  return line >= frame.line && line <= (frame.endLine ?? frame.line)
    && (!column || (column >= frame.column && column <= (frame.endColumn ?? frame.column)));
}

/**
 * What the sessions say about one breakpoint. The places that they agree on count more than a program that
 * can't stop there. If the places differ, the breakpoint stays where it was set.
 */
export function merged(results) {
  const set = results.filter(result => result.verified);
  if (!set.length) return results[0];
  const places = new Set(set.map(({ line, column }) => line + ':' + column));
  return places.size === 1 ? set[0] : undefined;
}

/** Where a debugger has set a breakpoint. */
export function boundPlace(result, column) {
  if (!result?.verified || !(result.line > 0)) return;
  return { line: result.line, column: result.column > 0 ? result.column : column };
}
