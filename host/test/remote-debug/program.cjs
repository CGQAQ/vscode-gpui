// What the debugger starts in a terminal. It goes on until somebody types.
const { BOXED, CODE_GPUI_SIDE, CODE_GPUI_ONLY_HERE } = process.env;
console.log(['Debugged', CODE_GPUI_SIDE ?? 'here', BOXED, process.argv[2], CODE_GPUI_ONLY_HERE ?? 'clean', process.cwd().split(/[\\/]/).at(-1)].join(' '));
process.stdin.once('data', () => process.exit());
