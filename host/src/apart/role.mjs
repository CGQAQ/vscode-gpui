// Which extension host this process is. The first one, 0, also holds the side
// of the workbench. It starts all others with their number.
const at = process.argv.indexOf('--apart');
export const own = at > 1 ? Number(process.argv[at + 1]) : 0;

// Every host counts its handles from a different start. A number alone then
// tells which host it belongs to. All of them fit into 32 bits.
export const SPAN = 1e8;
export const MOST = 16;
export const FIRST = own * SPAN;
// Whether it runs the entries for browsers.
export const role = { web: false };
export const hostOf = handle => Number.isInteger(handle) && handle >= SPAN ? Math.floor(handle / SPAN) : 0;
