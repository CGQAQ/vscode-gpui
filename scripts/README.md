# Local macOS bundle

Use Xcode command line tools, the Rust toolchain pinned in this repository, and the official standalone Node.js 24 distribution with npm on `PATH`. An installation via nvm works. From the project root, run

```sh
npm ci --prefix host
npm run build --prefix host
cargo build --locked --release
scripts/package-macos.sh
"dist/Code GPUI.app/Contents/MacOS/code-gpui" .
```

For a debug bundle, run `cargo build --locked` and `scripts/package-macos.sh --debug`. The script packages the existing build and replaces the previous generated app in `dist`. It installs production npm dependencies in a staging directory and verifies the ad hoc signature. Keep the Cargo cache available for generating the Rust notices.

The app uses its own Node executable and Code - OSS host. Run `node scripts/smoke-package.mjs` after packaging to verify the runtime and the bundled TypeScript, JSON, CSS, HTML, Markdown and Emmet extensions with an empty `PATH`. The HTML checks include CSS value and JavaScript DOM completions. Pass `--extension` with a trusted extension directory or VSIX when launching the executable. Extensions have your user account's access to files and processes.

This bundle is for local development. The script skips Developer ID signing and notarization. Third-party notices are in `Contents/Resources/Notices`.
