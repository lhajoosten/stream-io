# Stream I/O laptop client demo

A repository-local React/TypeScript control-surface prototype. Select a demo
host, open the local scene, then disconnect. The offline example shows the
unavailable state. Device names, availability and the SVG scene are fixtures:
there is no discovery, pairing, video playback, telemetry, network back end,
native window integration or deployment.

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
