// How a debugger can carry out a breakpoint, for example in hardware. The
// names stay known after a program ends, because breakpoints keep theirs.
import { say } from '../words.mjs';

const targets = ['source', 'exception', 'data', 'instruction'];
const text = value => typeof value === 'string' && value ? value : undefined;

export function breakpointModes(publish) {
  const known = new Map();

  function register(debugType, modes) {
    if (!Array.isArray(modes) || !modes.length) return;
    for (const raw of modes) {
      if (!text(raw?.mode) || !text(raw.label) || !Array.isArray(raw.appliesTo)) continue;
      const appliesTo = targets.filter(target => raw.appliesTo.includes(target));
      const key = raw.mode + '/' + raw.label;
      const old = known.get(key);
      if (old) {
        old.appliesTo = targets.filter(target => old.appliesTo.includes(target) || appliesTo.includes(target));
        continue;
      }
      // Two debuggers can use the same name for different things.
      const twin = [...known.values()].find(other => other.label === raw.label);
      if (twin) twin.label += ' (' + twin.debugType + ')';
      known.set(key, { mode: raw.mode, label: twin ? raw.label + ' (' + debugType + ')' : raw.label,
        description: text(raw.description), appliesTo, debugType });
    }
    show();
  }

  const show = () => publish({ kind: 'modes',
    modes: [...known.values()].map(({ debugType, ...mode }) => mode) });
  const of = target => [...known.values()].filter(mode => mode.appliesTo.includes(target));

  /** Ask for one of the modes of a kind of breakpoint. A single one is no choice. */
  async function pick(target, request) {
    const modes = of(target);
    if (modes.length < 2) return;
    const { ok, value } = await request({ type: 'pick', title: 'Breakpoint Mode', placeholder: say('Select Breakpoint Mode'),
      items: modes.map(({ label, description }, handle) => ({ label, description, handle })) });
    return ok ? modes[value]?.mode : undefined;
  }

  return { register, pick };
}
