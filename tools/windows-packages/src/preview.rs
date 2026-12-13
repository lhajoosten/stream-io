use std::collections::BTreeMap;
use std::env;
use std::fs;
use std::io::{Cursor, Read};
use std::path::Path;

use anyhow::{Context, Result, ensure};
use serde_json::json;
use zip::{CompressionMethod, ZipArchive};

use crate::{
    CHECKSUMS, MAX_BYTES, REPOSITORY, SourceCrates, TARGET, check_executable, checksums, digest,
    git, regular_file, source_crates, tracked_files,
};

pub type Files = BTreeMap<String, Vec<u8>>;
pub type Assets = Vec<(String, Vec<u8>)>;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Role {
    Host,
    Client,
}

impl Role {
    pub const ALL: [Self; 2] = [Self::Host, Self::Client];

    pub fn name(self) -> &'static str {
        match self {
            Self::Host => "host",
            Self::Client => "client",
        }
    }

    pub fn programs(self) -> &'static [&'static str] {
        match self {
            Self::Host => &["stream-io-host.exe", "stream-io-pair.exe"],
            Self::Client => &["stream-io-laptop-shell.exe"],
        }
    }

    pub fn crate_path(self, crates: &SourceCrates) -> &str {
        match self {
            Self::Host => &crates.host,
            Self::Client => &crates.client,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Preview {
    pub tag: String,
    pub revision: String,
    pub tools: String,
    pub run: String,
    pub license: Vec<u8>,
    pub host_lock: String,
    pub client_lock: String,
    pub crates: SourceCrates,
}

impl Preview {
    pub fn from_source(root: &Path) -> Result<Self> {
        Self::from_revision(
            root,
            &env::var("TAG")?,
            &env::var("SOURCE_SHA")?,
            &env::var("PACKAGING_TOOLS_SHA").or_else(|_| env::var("GITHUB_SHA"))?,
            &env::var("GITHUB_RUN_ID")?,
        )
    }

    pub fn from_revision(
        root: &Path,
        tag: &str,
        revision: &str,
        tools: &str,
        run: &str,
    ) -> Result<Self> {
        let crates = source_crates(root, revision)?;
        let host_lock = format!("{}/Cargo.lock", crates.host);
        let client_lock = format!("{}/Cargo.lock", crates.client);
        let paths = ["LICENSE.md", host_lock.as_str(), client_lock.as_str()];
        ensure!(
            tracked_files(root, revision, &paths)?.len() == paths.len(),
            "Expected tracked license and role lockfiles"
        );
        let blob = |path| git(root, &["show", &format!("{revision}:{path}")]);
        Ok(Self {
            tag: tag.to_owned(),
            revision: revision.to_owned(),
            tools: tools.to_owned(),
            run: run.to_owned(),
            license: blob("LICENSE.md")?,
            host_lock: digest(&blob(&host_lock)?),
            client_lock: digest(&blob(&client_lock)?),
            crates,
        })
    }

    pub fn filename(&self, role: Role) -> String {
        format!(
            "stream-io-{}-preview-{}-windows-x64.zip",
            role.name(),
            self.tag
        )
    }

    pub fn instructions(&self, role: Role) -> Vec<u8> {
        let label = match role {
            Role::Host => "Gaming PC host",
            Role::Client => "Laptop client",
        };
        include_str!("preview-readme.txt")
            .replace("\r\n", "\n")
            .replace("{label}", label)
            .replace("{tag}", &self.tag)
            .replace("{revision}", &self.revision)
            .replace("{REPOSITORY}", REPOSITORY)
            .replace("{host}", &self.crates.host)
            .into_bytes()
    }

    pub fn files(&self, role: Role, mut binaries: Files, notices: Vec<u8>) -> Result<Files> {
        ensure!(
            binaries.len() == role.programs().len()
                && role
                    .programs()
                    .iter()
                    .all(|name| binaries.contains_key(*name)),
            "Unexpected executable inventory",
        );
        for (name, data) in &binaries {
            check_executable(name, data, false)?;
        }
        ensure!(
            notices.starts_with(b"Third-party notices\n")
                && notices.windows(7).any(|window| window == b"rustls "),
            "Missing dependency notices",
        );
        let (lock, features) = match role {
            Role::Host => (&self.host_lock, &[][..]),
            Role::Client => (&self.client_lock, &["native-session"][..]),
        };
        let hashes: BTreeMap<_, _> = binaries
            .iter()
            .map(|(name, data)| (name, digest(data)))
            .collect();
        let mut manifest = json!({
            "role": role.name(),
            "tag": self.tag,
            "source": self.revision,
            "workflow": self.tools,
            "run": format!("https://github.com/{REPOSITORY}/actions/runs/{}", self.run),
            "target": TARGET,
            "profile": "release",
            "signed": false,
            "media": false,
            "toolchain": "Rust 1.100.1, MSVC 14.44, Windows SDK 10.0.26100.0",
            "default_features": false,
            "features": features,
            "cargo_lock_sha256": lock,
            "executable_sha256": hashes,
            "notices_sha256": digest(&notices),
        });
        manifest.sort_all_objects();
        let mut build_record = serde_json::to_vec_pretty(&manifest)?;
        build_record.push(b'\n');
        binaries.insert("BUILD.json".into(), build_record);
        binaries.insert("README.txt".into(), self.instructions(role));
        binaries.insert("LICENSE.md".into(), self.license.clone());
        binaries.insert("THIRD-PARTY-NOTICES.txt".into(), notices);
        Ok(binaries)
    }
}

/// Encode the legacy format: stored entries, ASCII names, Unix mode 100644,
/// DOS date 2000-01-01, no optional fields, and identical entry ordering.
pub fn archive(files: &Files) -> Result<Vec<u8>> {
    fn u16_bytes(output: &mut Vec<u8>, values: &[u16]) {
        for value in values {
            output.extend_from_slice(&value.to_le_bytes());
        }
    }

    fn u32_bytes(output: &mut Vec<u8>, values: &[u32]) {
        for value in values {
            output.extend_from_slice(&value.to_le_bytes());
        }
    }

    const DATE: u16 = (20 << 9) | (1 << 5) | 1;
    let mut output = Vec::new();
    let mut directory = Vec::new();
    for (name, data) in files {
        ensure!(name.is_ascii(), "Expected ASCII archive member");
        ensure!(
            data.len() as u64 <= MAX_BYTES,
            "Archive member exceeds size limit"
        );
        let offset = u32::try_from(output.len())?;
        let length = u32::try_from(data.len())?;
        let name_length = u16::try_from(name.len())?;
        let crc = crc32fast::hash(data);
        u32_bytes(&mut output, &[0x04034b50]);
        u16_bytes(&mut output, &[20, 0, 0, 0, DATE]);
        u32_bytes(&mut output, &[crc, length, length]);
        u16_bytes(&mut output, &[name_length, 0]);
        output.extend_from_slice(name.as_bytes());
        output.extend_from_slice(data);

        u32_bytes(&mut directory, &[0x02014b50]);
        u16_bytes(&mut directory, &[0x0314, 20, 0, 0, 0, DATE]);
        u32_bytes(&mut directory, &[crc, length, length]);
        u16_bytes(&mut directory, &[name_length, 0, 0, 0, 0]);
        u32_bytes(&mut directory, &[0o100644 << 16, offset]);
        directory.extend_from_slice(name.as_bytes());
    }
    let directory_offset = u32::try_from(output.len())?;
    let directory_length = u32::try_from(directory.len())?;
    let count = u16::try_from(files.len())?;
    output.extend_from_slice(&directory);
    u32_bytes(&mut output, &[0x06054b50]);
    u16_bytes(&mut output, &[0, 0, count, count]);
    u32_bytes(&mut output, &[directory_length, directory_offset]);
    u16_bytes(&mut output, &[0]);
    ensure!(
        output.len() as u64 <= MAX_BYTES,
        "Archive exceeds size limit"
    );
    Ok(output)
}

pub fn asset_slices(assets: &Assets) -> impl Iterator<Item = (&str, &[u8])> {
    assets
        .iter()
        .map(|(name, data)| (name.as_str(), data.as_slice()))
}

pub fn verify(preview: &Preview, folder: &Path, expected_digest: &str) -> Result<Assets> {
    let names = Role::ALL.map(|role| preview.filename(role));
    let expected = [names[0].as_str(), names[1].as_str(), CHECKSUMS];
    let entries: Vec<_> = fs::read_dir(folder)?.collect::<std::io::Result<_>>()?;
    ensure!(
        entries.len() == expected.len()
            && entries
                .iter()
                .all(|entry| expected.iter().any(|name| entry.file_name() == *name)),
        "Unexpected download inventory",
    );
    for entry in entries {
        let size = regular_file(&entry.path())?.len();
        ensure!(
            (1..=MAX_BYTES).contains(&size),
            "Expected bounded regular files"
        );
    }
    let sums = fs::read(folder.join(CHECKSUMS))?;
    ensure!(
        digest(&sums) == expected_digest,
        "Checksum file differs from build"
    );
    let mut assets = Vec::new();
    for name in names {
        let data = fs::read(folder.join(&name))?;
        assets.push((name, data));
    }
    ensure!(
        checksums(asset_slices(&assets)) == sums,
        "Download checksum mismatch"
    );

    for (role, (_, data)) in Role::ALL.into_iter().zip(&assets) {
        let mut package = ZipArchive::new(Cursor::new(data))?;
        let mut allowed = role.programs().to_vec();
        allowed.extend([
            "README.txt",
            "LICENSE.md",
            "BUILD.json",
            "THIRD-PARTY-NOTICES.txt",
        ]);
        ensure!(
            package.len() == allowed.len()
                && package.file_names().all(|name| allowed.contains(&name)),
            "Unexpected ZIP inventory",
        );
        for index in 0..package.len() {
            let item = package.by_index(index)?;
            ensure!(
                item.compression() == CompressionMethod::Stored && item.size() <= MAX_BYTES,
                "Unexpected ZIP encoding",
            );
        }
        let mut read = |name| -> Result<Vec<u8>> {
            let mut data = Vec::new();
            package
                .by_name(name)?
                .take(MAX_BYTES + 1)
                .read_to_end(&mut data)?;
            ensure!(
                data.len() as u64 <= MAX_BYTES,
                "Archive member exceeds size limit"
            );
            Ok(data)
        };
        let binaries = role
            .programs()
            .iter()
            .map(|&name| Ok((name.into(), read(name)?)))
            .collect::<Result<_>>()?;
        let files = preview.files(
            role,
            binaries,
            read("THIRD-PARTY-NOTICES.txt").context("Read dependency notices")?,
        )?;
        ensure!(
            archive(&files)? == *data,
            "ZIP bytes, provenance or payload hash mismatch"
        );
    }
    assets.push((CHECKSUMS.into(), sums));
    Ok(assets)
}
