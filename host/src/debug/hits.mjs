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
