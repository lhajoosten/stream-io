use std::env;
use std::path::Path;

use anyhow::{Context, Result, bail, ensure};
use windows_packages::build::{package, real_command, source_inputs, write_output};
use windows_packages::preview::{Preview, verify};
use windows_packages::release::valid_tag;

fn main() -> Result<()> {
    let args: Vec<_> = env::args().skip(1).collect();
    let strings: Vec<_> = args.iter().map(String::as_str).collect();
    match strings.as_slice() {
        ["source-inputs"] => {
            let (laptop, native) = source_inputs(Path::new("source"), &env::var("SOURCE_SHA")?)?;
            write_output(&[
                ("laptop", laptop),
                ("generate_native", if native { "yes" } else { "no" }),
            ])
        }
        ["build"] => {
            let workspace = env::current_dir()?;
            let preview = Preview::from_source(&workspace.join("source"))?;
            ensure!(
                preview.tag == "rehearsal" || valid_tag(&preview.tag),
                "Expected a safe preview tag"
            );
            let runner_temp = env::var_os("RUNNER_TEMP").context("Missing RUNNER_TEMP")?;
            let checksum = package(
                &workspace,
                Path::new(&runner_temp),
                &preview,
                &mut real_command,
            )?;
            let artifact = format!(
                "windows-preview-{}-{}",
                preview.run,
                env::var("GITHUB_RUN_ATTEMPT")?
            );
            write_output(&[("checksum", &checksum), ("artifact", &artifact)])
        }
        ["verify"] => {
            verify(
                &Preview::from_source(Path::new("."))?,
                Path::new("downloads"),
                &env::var("CHECKSUM_SHA256")?,
            )?;
            Ok(())
        }
        #[cfg(not(windows))]
        [command @ ("check" | "publish")] => release(command == &"publish"),
        _ => bail!("Choose source-inputs, build, verify, check or publish"),
    }
}

#[cfg(not(windows))]
fn release(publishing: bool) -> Result<()> {
    use windows_packages::release::{
        check_landing, github, publish, release_id, validate_dispatch,
    };

    let (tag, sha) = validate_dispatch(
        |key| env::var(key).with_context(|| format!("Missing {key}")),
        publishing,
    )?;
    let root = Path::new(".");
    check_landing(root, &tag, &sha, &env::var("GITHUB_SHA")?)?;
    let mut api = github(env::var("GH_TOKEN")?);
    if publishing {
        let preview = Preview::from_source(root)?;
        ensure!(
            preview.tools == env::var("GITHUB_SHA")?,
            "Wrong tools checkout"
        );
        publish(
            &mut api,
            &preview,
            env::var("RELEASE_ID")?.parse()?,
            &env::var("CHECKSUM_SHA256")?,
            Path::new("downloads"),
        )
    } else {
        let id = release_id(&mut api, &tag, &sha, env::var("PUBLISH")? == "yes", None)?;
        println!("Validated {tag} at {sha} for release {id}");
        write_output(&[("release_id", &id.to_string())])
    }
}
