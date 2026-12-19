# Hardware preview notices

[The collector](../src/notices.rs) produces the same UTF-8 notice inventory for
both roles from the offline build inputs. Ship it with the source revision’s
`LICENSE.md`. These third-party texts retain their own terms. See the
[project license scope](../../../README.md#license).

## What the inventory covers

- The Windows x64 Cargo resolution across native session, the Tauri shell,
  audio output and the input fixture, including build tools.
  The [portable collector](../../windows-packages/src/build.rs)
  supplies crate-root notices and [version-specific supplements](../../windows-packages/licenses/README.md).
  The hardware collector also includes UNLICENSE files, nested licenses in
  ring, regex-syntax and tracing-core, and additional copyright lines from
  [ring 0.17.14](https://crates.io/crates/ring/0.17.14) and
  [rustls-webpki 0.103.17](https://crates.io/crates/rustls-webpki/0.103.17).
  The latter file collects distinct dated copyright lines from the two
  published crates, including support code. The built-in pairing path adds
  rcgen and spake2. The crate-root notices include curve25519-dalek's BSD
  terms and the embedded Go attribution. [Additional copyright lines](curve25519-dalek-copyrights.txt)
  come from `src/` in [curve25519-dalek 4.1.3](https://crates.io/crates/curve25519-dalek/4.1.3).
- The five MPL-2.0 packages are unmodified. The notices give direct
  crates.io source download links for cssparser 0.38.0, cssparser-macros
  0.7.1, dtoa-short 0.3.5, option-ext 0.2.0 and selectors 0.41.0.
  Preserve these source rights. A patched dependency would need its own
  corresponding source review.
- The native stylesheet and setup bundle use Tailwind CSS, React, React DOM
  and Scheduler. The notices cover the complete frontend production resolution
  and the Vite, Rollup and esbuild license files. This includes qrcode.react
  4.2.0 even though the current setup entry point does not import it.
  [qrcodegen-MIT.txt](qrcodegen-MIT.txt) supplies the license for the
  [QR library bundled by qrcode.react](https://github.com/zpao/qrcode.react/blob/v4.2.0/src/third-party/qrcodegen/LICENSE).
  React 19.3.1, React DOM 19.3.1 and Scheduler 0.28.0 retain their MIT
  root license texts. React DOM's server bundles also contain a Gary Court
  MIT notice. The setup frontend imports `react-dom/client`, and its built
  assets do not include those server bundles. Review that notice if server
  rendering is introduced. Their source is available from the
  [React repository](https://github.com/facebook/react/tree/v19.3.1).
- The compiler installation supplies Rust 1.100.1’s standard library
  copyright inventory and license texts. The inventory includes dependencies
  specific to other targets. The installer uses the [Inno Setup](https://jrsoftware.org/)
  license installed alongside ISCC.exe. Preserve the installer’s existing
  copyright and website references.

## Microsoft components

The MSVC build of webview2-com-sys 0.39.1 statically links the x64 loader.
Its SHA-256 `89c6b872783b8f6c3cedbff618adb42082d455c615453ae10cfc753f1e8f25d8`
matches `build/native/x64/WebView2LoaderStatic.lib` from the official
[Microsoft.Web.WebView2 1.0.3800.47 NuGet package](https://api.nuget.org/v3-flatcontainer/microsoft.web.webview2/1.0.3800.47/microsoft.web.webview2.1.0.3800.47.nupkg)
(SHA-256 `56c9f26bdd07916a2d1949fb58a5c7e434dfa1173577dca879206050c4e718db`).
[WebView2-LICENSE.txt](WebView2-LICENSE.txt) and
[WebView2-NOTICE.txt](WebView2-NOTICE.txt) are its unmodified root LICENSE.txt
and NOTICE.txt. Binary distribution requires the copyright, terms and disclaimer.
The Evergreen WebView2 Runtime is a separate machine prerequisite.

[MSVC-STL.txt](MSVC-STL.txt) contains the [Visual Studio 2022 17.14 C++ Standard Library
license](https://github.com/microsoft/STL/blob/vs-2022-17.14/LICENSE.txt) with LF
line endings. The C++ programs use release `/MT`. The STL terms do not grant
rights to unrelated Microsoft software. Keep the build under valid Visual
Studio and Windows SDK terms and check the [Microsoft redistribution list](https://learn.microsoft.com/en-us/visualstudio/releases/2022/redistribution)
before changing the payload. No VC redistributable installer, SDK, graphics
driver or codec is packaged. This review covers the identified notice texts.
It does not establish a publisher’s toolchain entitlement or grant codec patent rights.

## Checking changes

Run `cargo +1.100.1 test --frozen --manifest-path tools/windows-hardware/Cargo.toml`
from the repository root. The notice tests use only disposable inputs.
The actual builder also compares the SHA-256 of the UTF-8 text returned by
the Cargo and frontend collectors with `CARGO_SHA`, `WEB_SHA` (npm),
and `PNPM_WEB_SHA`. The digests cover the ordered package names, versions,
declared licenses, collected texts and applicable supplements. The pnpm
collector uses pnpm’s lockfile graph and checks it against the package metadata
in the freshly installed production closure. The selected package manager
and Cargo enforce their own lockfiles. Rust and Inno Setup notices come from the installed tools.

For a dependency change, review the new frozen Windows resolutions and
frontend imports, inspect root and nested notices, verify terms and source
availability, and update any supplements before refreshing those digests.
Rehearse the full Windows build and inspect the resulting installed notices.
