// The values that the window shows below scopes and watched expressions.
const LIMIT = 500;

/** The part of a debug adapter's answer that has room in the window. */
export const visibleValues = variables => (variables ?? []).filter(Boolean).slice(0, LIMIT);

export const isReadOnly = hint => !!hint?.attributes?.includes('readOnly') || !!hint?.lazy;

/** What the window needs to know about a value, besides its name. */
export function describe(value) {
  const lazy = !!value.presentationHint?.lazy;
  return {
    value: String(value.value ?? value.result ?? ''),
    // The children of a lazy value are only the way to the real one.
    reference: lazy ? 0 : value.variablesReference || 0,
    type: typeof value.type === 'string' && value.type ? value.type : undefined,
    evaluateName: typeof value.evaluateName === 'string' && value.evaluateName ? value.evaluateName : undefined,
    lazy: lazy || undefined,
    memory: typeof value.memoryReference === 'string' && value.memoryReference ? value.memoryReference : undefined,
  };
}

/** Ask for the real value behind a lazy one. It is the only child. */
export async function resolveLazy(request, value) {
  if (!value.presentationHint?.lazy || !value.variablesReference) return value;
  const { variables } = await request('variables', { variablesReference: value.variablesReference });
  if (variables?.length !== 1) return value;
  // The name in the program always comes from the answer, also when it has none.
  const { name: _, evaluateName, ...real } = variables[0];
  return { ...value, presentationHint: undefined, ...real, evaluateName };
}
