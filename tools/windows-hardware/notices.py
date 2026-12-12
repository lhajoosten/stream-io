"""Generate one offline notice inventory for both Windows hardware preview kits."""

from html.parser import HTMLParser
import json
import os
from pathlib import Path
import runpy
import subprocess
import sys

HERE = Path(__file__).resolve().parent
PORTABLE = HERE.parent / "windows-packages"
SUPPLEMENTS = HERE / "notices"

# Both entry points are called build.py. Load the portable collector by path.
sys.path.insert(0, str(PORTABLE))
try:
    from packages import TARGET, digest, require
    crate_notices = runpy.run_path(str(PORTABLE / "build.py"))["notices"]
finally:
    sys.path.pop(0)


AUDIO = "prototypes/windows-audio"
INPUT = "prototypes/windows-input"
LOCAL = {
    "stream-io-audio-clock": AUDIO,
    "stream-io-audio-output": AUDIO + "/output",
    "stream-io-input-fixture": INPUT,
}
NESTED = {
    ("ring", "0.17.14"): ("src/polyfill/once_cell/LICENSE-APACHE",
                          "src/polyfill/once_cell/LICENSE-MIT", "third_party/fiat/LICENSE"),
    ("regex-syntax", "0.8.12"): ("src/unicode_tables/LICENSE-UNICODE",),
    ("tracing-core", "0.1.36"): ("src/spin/LICENSE",),
}

# The digests bind the complete reviewed dependency and notice sets. See notices/README.md.
CARGO_SHA = "dc5318da9be336537cff16f817279aa632f149126bae9c73554f3be0c871f9f2"
WEB_SHA = "3fc76f0c71c30cda322d822fd50149c8001708c1ec08818ac36394c1833ed7c1"
LOADER_SHA = "89c6b872783b8f6c3cedbff618adb42082d455c615453ae10cfc753f1e8f25d8"

SCOPE = """Third-party notices
Stream I/O | Windows x64 hardware preview | Host and Laptop

LICENSE.md covers original Stream I/O code and documentation. It excludes
third-party software, license texts and notices, the concept trailer and
poster, and brand assets including logos, wordmark and app icon. No trademark
rights are granted. Third-party material retains its own terms.

This combined inventory includes build dependencies and components specific
to one role. It does not imply that every listed package ships in each EXE.
Windows, Evergreen WebView2 Runtime, Media Foundation codecs and graphics
drivers are supplied separately and remain subject to their own terms.
The C++ programs link the Microsoft Visual C++ 14.44 runtime statically.
No standalone Visual C++ redistributable package is included.
"""


def iscc() -> Path:
    return Path(os.environ["ProgramFiles(x86)"]) / "Inno Setup 6/ISCC.exe"


def read(path):
    require(path.is_file() and not path.is_symlink(), f"Missing or invalid notice {path.name}")
    text = path.read_text(encoding="utf-8-sig")
    require(text.strip() and "\0" not in text, f"Malformed notice {path.name}")
    return text


def cargo(work, crates, env):
    registry = {}
    local = set()
    local_paths = LOCAL | {
        "stream-io-native-session": crates["host"],
        "stream-io-laptop-shell": crates["client"],
    }
    for path, features in ((crates["host"], ["--features", "live-test"]),
                           (crates["client"], ["--features", "native-session,setup-window"]),
                           (AUDIO + "/output", []), (INPUT, [])):
        raw = subprocess.check_output(
            ["cargo", "metadata", "--frozen", "--format-version", "1",
             "--filter-platform", TARGET, "--no-default-features", *features],
            cwd=work / path, env=env)
        for package in json.loads(raw)["packages"]:
            name = package["name"]
            if package["source"] is None:
                require(name in local_paths and Path(package["manifest_path"]).samefile(
                    work / local_paths[name] / "Cargo.toml"), "Unknown path dependency")
                local.add(name)
                continue
            key = name, package["version"]
            previous = registry.setdefault(key, package)
            for field in ("source", "manifest_path", "license"):
                require(previous[field] == package[field], f"Conflicting Cargo metadata for {name}")

    require(local == local_paths.keys(), "Incomplete local Cargo resolution")
    packages = [registry[key] for key in sorted(registry)]
    root_text = crate_notices({"packages": packages}).decode()
    extra = ["Unmodified MPL-2.0 sources are available under the MPL at these URLs:"]
    for package in packages:
        name, version = package["name"], package["version"]
        if package["license"] == "MPL-2.0":
            extra.append(f"https://crates.io/api/v1/crates/{name}/{version}/download")

    for key in sorted(registry):
        root = Path(registry[key]["manifest_path"]).parent
        files = NESTED.get(key, ())
        if (root / "UNLICENSE").exists():
            files = (*files, "UNLICENSE")
        for filename in files:
            extra.extend([f"--- {key[0]} {key[1]} | {filename} ---", read(root / filename)])

    require(("webview2-com-sys", "0.39.1") in registry, "Review Microsoft WebView2 SDK version")
    loader = Path(registry["webview2-com-sys", "0.39.1"]["manifest_path"]).parent
    library = loader / "x64/WebView2LoaderStatic.lib"
    require(not library.is_symlink() and digest(library.read_bytes()) == LOADER_SHA,
            "Review changed Microsoft WebView2 loader")
    extra.extend(["Additional copyright notices from ring, rustls-webpki and curve25519-dalek",
                  read(SUPPLEMENTS / "ring-webpki-copyrights.txt"),
                  read(SUPPLEMENTS / "curve25519-dalek-copyrights.txt"),
                  "Microsoft WebView2 SDK 1.0.3800.47 | x64 static loader",
                  "https://www.nuget.org/packages/Microsoft.Web.WebView2/1.0.3800.47",
                  read(SUPPLEMENTS / "WebView2-LICENSE.txt"),
                  read(SUPPLEMENTS / "WebView2-NOTICE.txt"),
                  "Microsoft C++ Standard Library | Visual Studio 2022 17.14",
                  read(SUPPLEMENTS / "MSVC-STL.txt")])
    return "\n".join([root_text, *extra])


def web(ui):
    locked = json.loads((ui / "package-lock.json").read_bytes())["packages"]
    production = {"node_modules/" + name for name in ("qrcode.react", "react", "react-dom", "scheduler")}
    require({k for k, v in locked.items() if k and not v.get("dev")} == production,
            "Review changed frontend dependencies")
    lines = ["Frontend | npm production resolution, Tailwind CSS and bundlers"]
    for key in sorted(production | {"node_modules/" + name for name in
                                    ("tailwindcss", "vite", "rollup", "esbuild")}):
        root = ui / key
        package = json.loads((root / "package.json").read_bytes())
        require(package["name"] == root.name and all(
            package[field] == locked[key][field] for field in ("version", "license")),
            f"Wrong frontend package {root.name}")
        filename = "LICENSE.md" if root.name in ("vite", "rollup", "esbuild") else "LICENSE"
        lines.extend([f"{root.name} {package['version']} | {package['license']}", read(root / filename)])
    lines.extend(["qrcode.react 4.2.0 | bundled QR Code generator | MIT",
                  read(SUPPLEMENTS / "qrcodegen-MIT.txt")])
    return "\n".join(lines)


def runtime(work, env):
    sysroot = subprocess.check_output(["rustc", "--print", "sysroot"], cwd=work, env=env)
    docs = Path(sysroot.decode().strip()) / "share/doc/rust"
    source = read(docs / "COPYRIGHT-library.html")
    require(all(marker in source for marker in (
        "Copyright notices for The Rust Standard Library", "The Rust Project Developers",
        "Out-of-tree dependencies", "</pre>", "</html>")), "Missing Rust standard library notices")
    lines = ["Rust 1.100.1 | https://github.com/rust-lang/rust/tree/1.100.1/library"]

    class NoticesParser(HTMLParser):
        def handle_data(self, data):
            lines.append(data)

    parser = NoticesParser()
    parser.feed(source)
    parser.close()
    for name in ("Apache-2.0", "LLVM-exception", "MIT", "BSD-2-Clause", "ISC", "Unicode-3.0"):
        lines.extend(["\n" + name + "\n", read(docs / "licenses" / (name + ".txt"))])
    license_text = read(iscc().with_name("license.txt"))
    require(all(marker in license_text for marker in (
        "Inno Setup License", "Jordan Russell", "Martijn Laan", "Permission is granted",
        "https://jrsoftware.org")), "Unexpected Inno Setup license")
    return "".join(lines) + "\nInno Setup 6 | https://jrsoftware.org/\n" + license_text


def notices(work: Path, crates) -> bytes:
    env = dict(os.environ, RUSTUP_TOOLCHAIN="1.100.1-" + TARGET, RUSTUP_AUTO_INSTALL="0")
    native = cargo(work, crates, env)
    frontend = web((work / crates["client"]).parent)
    require(digest(native.encode()) == CARGO_SHA, "Review changed Cargo or native notices")
    require(digest(frontend.encode()) == WEB_SHA, "Review changed frontend notices")
    return ("\n".join([SCOPE, frontend, native, runtime(work, env)]) + "\n").encode()
