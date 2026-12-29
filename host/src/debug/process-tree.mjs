// VS Code asks a native module on Windows whether the shell of a debugger is
// free for the next program. Here the window knows the programs of its shells.
let isBusy = async () => true;

/** `ask` tells whether the shell with this number runs a program. */
export function askWindow(ask) { isBusy = ask; }

export function getProcessTree(pid, tell) {
  // Without an answer another terminal opens, which is always right.
  void isBusy(pid).catch(() => true).then(busy => tell({ pid, name: '', children: busy ? [{ pid: 0, name: '', children: [] }] : [] }));
}
