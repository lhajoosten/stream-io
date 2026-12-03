# Stream I/O laptop client demo

A repository-local React/TypeScript control-surface prototype. Select a demo
host, open the local scene, then disconnect. The offline example shows the
unavailable state. Device names, availability and the SVG scene are fixtures:
there is no discovery, pairing, video playback, telemetry, network back end,
deployment. The Windows shell below is a separate build-only check.

Use Node and npm versions from `.nvmrc` and `package.json`, then from this
directory run:

```sh
npm ci
npm run dev
```

Open the loopback address printed by Vite. Verify the production build and
browser interaction with:

```sh
npm run build
npx playwright install chromium
npm test
```

When deliberately testing with a locally maintained Chromium build, set
`PLAYWRIGHT_CHROMIUM_EXECUTABLE` to its absolute executable path. CI uses the
Playwright-pinned browser. No screenshots or bundles are uploaded by CI.

Future native composition can replace the preview with a renderer surface.
This prototype does not move frames through the React UI, and establishes no
Windows, RTX, network latency or playback quality claim.

## Windows shell build-only check

From this directory, build the existing UI as above, then use an x64 Visual
Studio developer prompt with MSVC 14.44, SDK 10.0.26100.0 and the Rust version
pinned in `src-tauri/rust-toolchain.toml`:

```bat
cd src-tauri
cargo test --locked --release --target x86_64-pc-windows-msvc
cargo build --locked --release --target x86_64-pc-windows-msvc
```

The tests inspect the production assets and shell policy without creating a
window or starting WebView2. Windows CI links and inspects a GUI executable but
does not run, package or upload it. The shell still contains only the offline
demo, with no native commands exposed to the UI and no renderer integration.
