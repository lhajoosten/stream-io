# Stream I/O laptop client demo

A repository-local React/TypeScript control-surface prototype. Select a demo
host, cancel the short simulated connect, or open the local scene. Use
**Connection actions** to reconnect to the same fictional host or return to
the picker before selecting and connecting to another; **Disconnect** remains
visible. The unavailable example remains selectable without enabling Connect. Device names, availability and the SVG scene are fixtures:
there is no discovery, pairing, video playback, telemetry, network back end,
deployment. The Windows shell is a separate check.

See the [laptop client style guide](STYLE_GUIDE.md) for components, states,
colors, spacing, responsive behavior, and conventions for new controls.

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

## Windows shell checks

From this directory, build the existing UI as above, then use an x64 Visual
Studio developer prompt with MSVC 14.44, SDK 10.0.26100.0 and the Rust version
pinned in `src-tauri/rust-toolchain.toml`:

```bat
cd src-tauri
cargo test --locked --release --target x86_64-pc-windows-msvc
cargo build --locked --release --target x86_64-pc-windows-msvc
```

The tests inspect the production assets and shell policy without creating a
window or starting WebView2. Windows CI links and inspects a GUI executable,
and can also run the [optional startup smoke](https://github.com/lhajoosten/stream-io/pull/69)
when hosted prerequisites are available; it publishes no installer or artifact.
The shell still contains only the offline
demo, with no native commands exposed to the UI and no renderer integration.
