#[cfg(target_os = "linux")]
mod decoder;
#[cfg(target_os = "linux")]
mod linux_child;
#[cfg(any(test, target_os = "linux"))]
mod media;
#[cfg(target_os = "linux")]
mod processes;
#[cfg(any(test, target_os = "linux"))]
mod replay;
#[cfg(any(test, target_os = "linux"))]
mod transport;

#[cfg(test)]
mod enrollment;
#[cfg(test)]
mod replay_tests;

fn main() -> std::process::ExitCode {
    #[cfg(target_os = "linux")]
    return processes::main();

    #[cfg(not(target_os = "linux"))]
    {
        eprintln!(
            "usage: run-staged-processes [-h] --fixture-dir FIXTURE_DIR\nrun-staged-processes: error: this subprocess harness requires Linux"
        );
        std::process::ExitCode::from(2)
    }
}
