use std::collections::{BTreeMap, BTreeSet};
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context, Result, ensure};
use first_run_kit::{Environment, Output};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use windows_packages::build::dependency_notices;
use windows_packages::{SourceCrates, TARGET, digest, regular_file};

use crate::build::{AUDIO, INPUT};

#[derive(Deserialize, Serialize)]
struct Metadata {
    packages: Vec<Package>,
}

#[derive(Deserialize, Serialize)]
struct Package {
    name: String,
    version: String,
    license: Option<String>,
    source: Option<String>,
    manifest_path: PathBuf,
}

const SUPPLEMENTS: &str = "tools/windows-hardware/notices";
const PORTABLE_SUPPLEMENTS: &str = "tools/windows-packages/licenses";

// Complete reviewed component sets. See ../notices/README.md.
const CARGO_SHA: &str = "dc5318da9be336537cff16f817279aa632f149126bae9c73554f3be0c871f9f2";
const PNPM_WEB_SHA: &str = "0cd9bc0cd2e16bb8bebc2a730e110cd3356d431cffbb553ce978bff282f5e9c5";
const WEB_SHA: &str = "3fc76f0c71c30cda322d822fd50149c8001708c1ec08818ac36394c1833ed7c1";
const LOADER_SHA: &str = "89c6b872783b8f6c3cedbff618adb42082d455c615453ae10cfc753f1e8f25d8";

const SCOPE: &str = "Third-party notices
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
";

pub fn iscc() -> Result<PathBuf> {
    Ok(
        PathBuf::from(env::var_os("ProgramFiles(x86)").context("Expected Program Files (x86)")?)
            .join("Inno Setup 6/ISCC.exe"),
    )
}

fn read(path: &Path) -> Result<String> {
    regular_file(path).with_context(|| format!("Missing or invalid notice {}", path.display()))?;
    let text = fs::read_to_string(path)?;
    let text = text
        .trim_start_matches('\u{feff}')
        .replace("\r\n", "\n")
        .replace('\r', "\n");
    ensure!(
        !text.trim().is_empty() && !text.contains('\0'),
        "Malformed notice {}",
        path.display()
    );
    Ok(text)
}

fn cargo_packages(
    work: &Path,
    crates: &SourceCrates,
    env: &Environment,
    run: &mut impl FnMut(&mut Command, Output) -> Result<Vec<u8>>,
) -> Result<Vec<Package>> {
    let mut locals = BTreeMap::from([
        ("stream-io-audio-clock", AUDIO),
        ("stream-io-audio-output", "prototypes/windows-audio/output"),
        ("stream-io-input-fixture", INPUT),
        ("stream-io-native-session", crates.host.as_str()),
        ("stream-io-laptop-shell", crates.client.as_str()),
    ]);
    // Historical source archives predate the Windows path crate.
    let windows = windows_packages::WINDOWS;
    if work.join(windows).join("Cargo.toml").is_file() {
        locals.insert("stream-io-windows", windows);
    }
    let mut local = BTreeSet::new();
    let mut registry = BTreeMap::<_, Package>::new();
    for (directory, features) in [
        (crates.host.as_str(), Some("live-test")),
        (crates.client.as_str(), Some("native-session,setup-window")),
        ("prototypes/windows-audio/output", None),
        (INPUT, None),
    ] {
        let mut command = Command::new("cargo");
        command
            .current_dir(work.join(directory))
            .env_clear()
            .envs(env)
            .args([
                "metadata",
                "--frozen",
                "--format-version",
                "1",
                "--filter-platform",
                TARGET,
                "--no-default-features",
            ]);
        if let Some(features) = features {
            command.args(["--features", features]);
        }
        let metadata: Metadata = serde_json::from_slice(&run(&mut command, Output::Capture)?)?;
        for package in metadata.packages {
            if package.source.is_none() {
                let path = locals
                    .get(package.name.as_str())
                    .context("Unknown path dependency")?;
                let expected = fs::canonicalize(work.join(path).join("Cargo.toml"))?;
                ensure!(
                    fs::canonicalize(&package.manifest_path)? == expected,
                    "Unknown path dependency"
                );
                local.insert(package.name);
                continue;
            }
            let key = (package.name.clone(), package.version.clone());
            if let Some(previous) = registry.get(&key) {
                ensure!(
                    previous.source == package.source
                        && previous.manifest_path == package.manifest_path
                        && previous.license == package.license,
                    "Conflicting Cargo metadata for {}",
                    package.name
                );
            } else {
                registry.insert(key, package);
            }
        }
    }
    ensure!(
        local.iter().map(String::as_str).eq(locals.keys().copied()),
        "Incomplete local Cargo resolution"
    );
    Ok(registry.into_values().collect())
}

fn cargo_extra_notices(packages: &[Package], extra: &mut Vec<String>) -> Result<Option<PathBuf>> {
    let mut loader = None;
    for package in packages {
        let root = package
            .manifest_path
            .parent()
            .context("Missing Cargo package root")?;
        let nested = match (package.name.as_str(), package.version.as_str()) {
            ("ring", "0.17.14") => &[
                "src/polyfill/once_cell/LICENSE-APACHE",
                "src/polyfill/once_cell/LICENSE-MIT",
                "third_party/fiat/LICENSE",
            ][..],
            ("regex-syntax", "0.8.12") => &["src/unicode_tables/LICENSE-UNICODE"],
            ("tracing-core", "0.1.36") => &["src/spin/LICENSE"],
            ("webview2-com-sys", "0.39.1") => {
                loader = Some(root.join("x64/WebView2LoaderStatic.lib"));
                &[]
            }
            _ => &[],
        };
        let unlicense = root.join("UNLICENSE");
        let additional = unlicense.exists().then_some("UNLICENSE");
        for name in nested.iter().copied().chain(additional) {
            extra.push(format!(
                "--- {} {} | {name} ---",
                package.name, package.version
            ));
            extra.push(read(&root.join(name))?);
        }
    }

    Ok(loader)
}

fn append_cargo_supplements(work: &Path, extra: &mut Vec<String>) -> Result<()> {
    let supplement = |name| read(&work.join(SUPPLEMENTS).join(name));
    extra.extend([
        "Additional copyright notices from ring, rustls-webpki and curve25519-dalek".to_owned(),
        supplement("ring-webpki-copyrights.txt")?,
        supplement("curve25519-dalek-copyrights.txt")?,
        "Microsoft WebView2 SDK 1.0.3800.47 | x64 static loader".to_owned(),
        "https://www.nuget.org/packages/Microsoft.Web.WebView2/1.0.3800.47".to_owned(),
        supplement("WebView2-LICENSE.txt")?,
        supplement("WebView2-NOTICE.txt")?,
        "Microsoft C++ Standard Library | Visual Studio 2022 17.14".to_owned(),
        supplement("MSVC-STL.txt")?,
    ]);
    Ok(())
}

fn cargo(
    work: &Path,
    crates: &SourceCrates,
    env: &Environment,
    loader_sha: &str,
    run: &mut impl FnMut(&mut Command, Output) -> Result<Vec<u8>>,
) -> Result<String> {
    let packages = cargo_packages(work, crates, env, run)?;
    let mut extra =
        vec!["Unmodified MPL-2.0 sources are available under the MPL at these URLs:".to_owned()];
    for package in &packages {
        if package.license.as_deref() == Some("MPL-2.0") {
            extra.push(format!(
                "https://crates.io/api/v1/crates/{}/{}/download",
                package.name, package.version
            ));
        }
    }
    let loader = cargo_extra_notices(&packages, &mut extra)?;

    let root_text = dependency_notices(
        &serde_json::to_vec(&Metadata { packages })?,
        &work.join(PORTABLE_SUPPLEMENTS),
    )?;
    let loader = loader.context("Review Microsoft WebView2 SDK version")?;
    regular_file(&loader).context("Review changed Microsoft WebView2 loader")?;
    ensure!(
        digest(&fs::read(loader)?) == loader_sha,
        "Review changed Microsoft WebView2 loader"
    );

    append_cargo_supplements(work, &mut extra)?;
    extra.insert(0, String::from_utf8(root_text)?);
    Ok(extra.join("\n"))
}

const PRODUCTION: [&str; 4] = ["qrcode.react", "react", "react-dom", "scheduler"];
const BUILDERS: [&str; 4] = ["tailwindcss", "vite", "rollup", "esbuild"];

fn frontend_notice(
    name: &str,
    root: &Path,
    locked_version: Option<&str>,
    locked_license: Option<&str>,
    lines: &mut Vec<String>,
) -> Result<()> {
    let manifest = root.join("package.json");
    regular_file(&manifest)?;
    let package: Value = serde_json::from_slice(&fs::read(manifest)?)?;
    let version = package["version"]
        .as_str()
        .context("Missing frontend version")?;
    let license = package["license"]
        .as_str()
        .context("Missing frontend license")?;
    ensure!(
        package["name"] == name
            && locked_version.is_none_or(|expected| version == expected)
            && locked_license.is_none_or(|expected| license == expected),
        "Wrong frontend package {name}"
    );
    let license_file = if matches!(name, "vite" | "rollup" | "esbuild") {
        "LICENSE.md"
    } else {
        "LICENSE"
    };
    lines.extend([
        format!("{name} {version} | {license}"),
        read(&root.join(license_file))?,
    ]);
    Ok(())
}

fn web_footer(work: &Path, mut lines: Vec<String>) -> Result<String> {
    lines.extend([
        "qrcode.react 4.2.0 | bundled QR Code generator | MIT".to_owned(),
        read(&work.join(SUPPLEMENTS).join("qrcodegen-MIT.txt"))?,
    ]);
    Ok(lines.join("\n"))
}

fn web(work: &Path, ui: &Path) -> Result<String> {
    let lock: Value = serde_json::from_slice(&fs::read(ui.join("package-lock.json"))?)?;
    let locked = lock["packages"]
        .as_object()
        .context("Missing locked frontend packages")?;
    let selected = locked
        .iter()
        .filter(|(name, package)| {
            !name.is_empty() && package.get("dev").and_then(Value::as_bool) != Some(true)
        })
        .map(|(name, _)| name.as_str())
        .collect::<BTreeSet<_>>();
    ensure!(
        selected
            == PRODUCTION
                .map(|name| format!("node_modules/{name}"))
                .iter()
                .map(String::as_str)
                .collect(),
        "Review changed frontend dependencies"
    );
    let mut lines =
        vec!["Frontend | npm production resolution, Tailwind CSS and bundlers".to_owned()];
    for name in PRODUCTION
        .into_iter()
        .chain(BUILDERS)
        .collect::<BTreeSet<_>>()
    {
        let key = format!("node_modules/{name}");
        let package = locked
            .get(&key)
            .context("Missing locked frontend package")?;
        frontend_notice(
            name,
            &ui.join(&key),
            Some(
                package["version"]
                    .as_str()
                    .context("Missing locked frontend version")?,
            ),
            Some(
                package["license"]
                    .as_str()
                    .context("Missing locked frontend license")?,
            ),
            &mut lines,
        )?;
    }
    web_footer(work, lines)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PnpmDependencies {
    #[serde(default)]
    dependencies: BTreeMap<String, PnpmPackage>,
    #[serde(default)]
    optional_dependencies: BTreeMap<String, PnpmPackage>,
}

#[derive(Deserialize)]
struct PnpmPackage {
    from: String,
    version: String,
    path: PathBuf,
    #[serde(flatten)]
    children: PnpmDependencies,
}

impl PnpmDependencies {
    fn closure<'a>(&'a self, found: &mut BTreeMap<&'a str, &'a PnpmPackage>) -> Result<()> {
        for (name, package) in self.dependencies.iter().chain(&self.optional_dependencies) {
            ensure!(
                name == &package.from,
                "Review changed frontend dependency {name}"
            );
            if let Some(previous) = found.insert(name, package) {
                ensure!(
                    previous.version == package.version && previous.path == package.path,
                    "Review multiple frontend resolutions for {name}"
                );
            }
            package.children.closure(found)?;
        }
        Ok(())
    }
}

fn pnpm_package_root(
    name: &str,
    package: Option<&&PnpmPackage>,
    modules: &Path,
    vite_modules: &Path,
) -> Result<PathBuf> {
    Ok(match package {
        Some(package) => package.path.canonicalize()?,
        None if matches!(name, "rollup" | "esbuild") => vite_modules.join(name).canonicalize()?,
        None => modules.join(name).canonicalize()?,
    })
}

fn pnpm_notice_lines(ui: &Path, production: &BTreeMap<&str, &PnpmPackage>) -> Result<Vec<String>> {
    let modules = ui.join("node_modules").canonicalize()?;
    let vite = modules.join("vite").canonicalize()?;
    let vite_modules = vite.parent().context("Missing Vite dependency directory")?;
    let mut lines =
        vec!["Frontend | pnpm production resolution, Tailwind CSS and bundlers".to_owned()];
    for name in PRODUCTION
        .into_iter()
        .chain(BUILDERS)
        .collect::<BTreeSet<_>>()
    {
        let package = production.get(name);
        let root = pnpm_package_root(name, package, &modules, vite_modules)?;
        ensure!(
            root.starts_with(&modules),
            "Unexpected frontend package location for {name}"
        );
        frontend_notice(
            name,
            &root,
            package.map(|item| item.version.as_str()),
            None,
            &mut lines,
        )?;
    }
    Ok(lines)
}

fn pnpm_web(work: &Path, ui: &Path, graph: &[u8]) -> Result<String> {
    let projects: Vec<PnpmDependencies> = serde_json::from_slice(graph)?;
    let [project] = projects.as_slice() else {
        anyhow::bail!("Expected one locked frontend project");
    };
    let mut production = BTreeMap::new();
    project.closure(&mut production)?;
    ensure!(
        production.keys().copied().collect::<BTreeSet<_>>() == BTreeSet::from(PRODUCTION),
        "Review changed frontend dependencies"
    );

    let lines = pnpm_notice_lines(ui, &production)?;
    web_footer(work, lines)
}

fn html_text(mut source: &str) -> Result<String> {
    let mut text = String::new();
    while let Some((before, tag)) = source.split_once('<') {
        text.push_str(before);
        let end = if tag.starts_with("!--") { "-->" } else { ">" };
        source = tag
            .split_once(end)
            .context("Malformed Rust standard library notices")?
            .1;
    }
    text.push_str(source);
    // The pinned rustc license template uses these entities in its rendered text.
    for (entity, value) in [
        ("&#34;", "\""),
        ("&#39;", "'"),
        ("&#60;", "<"),
        ("&#62;", ">"),
        ("&quot;", "\""),
        ("&apos;", "'"),
        ("&lt;", "<"),
        ("&gt;", ">"),
        ("&amp;", "&"),
    ] {
        text = text.replace(entity, value);
    }
    Ok(text)
}

fn runtime(
    work: &Path,
    env: &Environment,
    compiler: &Path,
    run: &mut impl FnMut(&mut Command, Output) -> Result<Vec<u8>>,
) -> Result<String> {
    let sysroot = run(
        Command::new("rustc")
            .current_dir(work)
            .env_clear()
            .envs(env)
            .args(["--print", "sysroot"]),
        Output::Capture,
    )?;
    let docs = Path::new(std::str::from_utf8(&sysroot)?.trim()).join("share/doc/rust");
    let html = read(&docs.join("COPYRIGHT-library.html"))?;
    ensure!(
        [
            "Copyright notices for The Rust Standard Library",
            "The Rust Project Developers",
            "Out-of-tree dependencies",
            "</pre>",
            "</html>"
        ]
        .into_iter()
        .all(|marker| html.contains(marker)),
        "Missing Rust standard library notices"
    );
    let mut text =
        "Rust 1.100.1 | https://github.com/rust-lang/rust/tree/1.100.1/library".to_owned();
    text.push_str(&html_text(&html)?);
    for name in [
        "Apache-2.0",
        "LLVM-exception",
        "MIT",
        "BSD-2-Clause",
        "ISC",
        "Unicode-3.0",
    ] {
        text.push_str(&format!("\n{name}\n"));
        text.push_str(&read(&docs.join("licenses").join(format!("{name}.txt")))?);
    }
    let license = read(&compiler.with_file_name("license.txt"))?;
    ensure!(
        [
            "Inno Setup License",
            "Jordan Russell",
            "Martijn Laan",
            "Permission is granted",
            "https://jrsoftware.org"
        ]
        .into_iter()
        .all(|marker| license.contains(marker)),
        "Unexpected Inno Setup license"
    );
    text.push_str("\nInno Setup 6 | https://jrsoftware.org/\n");
    text.push_str(&license);
    Ok(text)
}

pub fn notices(
    work: &Path,
    crates: &SourceCrates,
    env: &Environment,
    compiler: &Path,
    run: &mut impl FnMut(&mut Command, Output) -> Result<Vec<u8>>,
) -> Result<Vec<u8>> {
    let native = cargo(work, crates, env, LOADER_SHA, run)?;
    let client = work.join(&crates.client);
    let ui = client.parent().context("Missing laptop directory")?;
    let (frontend, expected_web_sha) = if ui.join("pnpm-lock.yaml").is_file() {
        let graph = run(
            Command::new("cmd.exe")
                .current_dir(ui)
                .env_clear()
                .envs(env)
                .args([
                    "/d",
                    "/c",
                    "pnpm",
                    "list",
                    "--prod",
                    "--lockfile-only",
                    "--json",
                    "--depth",
                    "Infinity",
                ]),
            Output::Capture,
        )?;
        (pnpm_web(work, ui, &graph)?, PNPM_WEB_SHA)
    } else {
        (web(work, ui)?, WEB_SHA)
    };
    ensure!(
        digest(native.as_bytes()) == CARGO_SHA,
        "Review changed Cargo or native notices"
    );
    ensure!(
        digest(frontend.as_bytes()) == expected_web_sha,
        "Review changed frontend notices"
    );
    Ok(format!(
        "{SCOPE}\n{frontend}\n{native}\n{}\n",
        runtime(work, env, compiler, run)?
    )
    .into_bytes())
}

#[cfg(test)]
#[path = "notices_tests.rs"]
mod tests;
