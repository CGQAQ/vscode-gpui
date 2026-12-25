// Which snippets of extensions stay out of the suggestions, and which ones were
// inserted last. Each profile has its own.
import { profileFile, replaceState } from './profile-files.mjs';

/** VS Code remembers this many. */
const MOST = 100;
const names = value => Array.isArray(value) ? value.filter(name => typeof name === 'string') : [];

/** Other windows can change it, so it is read anew. */
export function createSnippetMemory(file) {
  function read() {
    let state;
    try { state = JSON.parse(profileFile(file).text ?? '{}'); } catch {}
    return { hidden: names(state?.hidden), used: names(state?.used) };
  }
  function change(edit) {
    const state = read();
    edit(state);
    try { replaceState(file, state); } catch (error) { console.warn(error); }
  }
  const without = (list, id) => list.filter(other => other !== id);
  return {
    read,
    hide(id, on) {
      change(state => {
        state.hidden = without(state.hidden, id);
        if (on) state.hidden.push(id);
      });
    },
    use(id) { change(state => { state.used = [...without(state.used, id), id].slice(-MOST); }); },
  };
}
