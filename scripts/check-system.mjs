// Type-checks Code GPUI for macOS or Linux on a computer with another system.
// Nothing gets linked, so stand-ins take the place of the C compiler and of
// the libraries of that system.
import { spawnSync } from 'node:child_process';
import { copyFileSync, existsSync, mkdirSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const systems = { linux: ['Linux', 'x86_64-unknown-linux-gnu'], macos: ['macOS', 'aarch64-apple-darwin'] };
const root = dirname(dirname(fileURLToPath(import.meta.url)));
const [wanted, ...flags] = process.argv.slice(2);
const [system, target] = Object.hasOwn(systems, wanted ?? '') ? systems[wanted] : [];
if (!target || flags.some(flag => flag !== '--clippy')) {
  console.error('Usage: node scripts/check-system.mjs linux|macos [--clippy]');
  process.exit(2);
}

function run(program, args, options = {}) {
  const done = spawnSync(program, args, { cwd: root, encoding: 'utf8', ...options });
  if (done.error) {
    console.error(`Could not start ${program}. ${done.error.message}`);
    process.exit(1);
  }
  return done;
}

const libraries = run('rustc', ['--print', 'target-libdir', '--target', target]).stdout.trim();
if (!existsSync(libraries)) {
  console.error(`Rust has no libraries for ${system} yet. Get them with\n\n  rustup target add ${target}\n`);
  process.exit(1);
}

const folder = resolve(root, process.env.CARGO_TARGET_DIR ?? 'target', 'check-system');
mkdirSync(join(folder, 'sdk'), { recursive: true });
const end = process.platform === 'win32' ? '.exe' : '';
const [compiler, archiver, packages] = ['cc', 'ar', 'pkg-config'].map(name => join(folder, name + end));
const made = run('rustc', ['--edition', '2024', '-o', compiler, join(root, 'scripts', 'stand-in.rs')], { stdio: 'inherit' });
if (made.status) process.exit(1);
for (const copy of [archiver, packages]) copyFileSync(compiler, copy);

const name = target.replaceAll('-', '_');
const env = {
  ...process.env,
  [`CC_${name}`]: compiler, [`CXX_${name}`]: compiler,
  [`AR_${name}`]: archiver, [`RANLIB_${name}`]: archiver,
  PKG_CONFIG: packages, PKG_CONFIG_ALLOW_CROSS: '1',
  AWS_LC_SYS_CMAKE_BUILDER: '0',
  SDKROOT: join(folder, 'sdk'), MACOSX_DEPLOYMENT_TARGET: '11.0',
};
const clippy = flags.includes('--clippy');
const common = [clippy ? 'clippy' : 'check', '--locked', '--target', target];
const last = clippy ? ['--', '-D', 'warnings'] : [];
let failed = false;
for (const [title, args] of [['The app', []], ['Tests and workflows', ['--all-targets', '--features', 'smoke']]]) {
  console.log(`${title} for ${system}`);
  failed = run('cargo', [...common, ...args, ...last], { env, stdio: 'inherit' }).status !== 0 || failed;
}
if (!failed) console.log(`Everything type-checks for ${system}. Only a computer with ${system} can link and run it.`);
process.exit(failed ? 1 : 0);
