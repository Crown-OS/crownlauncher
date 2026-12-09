use std::process::{Command, Stdio};

use super::{non_default_gpu::GpuPreference, systemd_scope::scope_arguments};

/// Runs `argv` in a session and a systemd scope of its own, off the UI thread. `setsid --fork`
/// returns at once, so the program outlives the launcher and never lingers as its zombie.
pub fn spawn_detached(argv: Vec<String>, gpu: GpuPreference, app_id: &str) {
    let app_id = app_id.to_owned();
    let spawned = std::thread::Builder::new()
        .name("crownlauncher-spawn".into())
        .spawn(move || {
            let status = Command::new("setsid")
                .arg("--fork")
                .args(scope_arguments(&app_id))
                .args(&argv)
                .envs(gpu.environment().iter().map(|(key, value)| (key, value)))
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
            if let Err(error) = status {
                log::warn!("spawn {argv:?}: {error}");
            }
        });
    if let Err(error) = spawned {
        log::warn!("could not start the spawn thread: {error}");
    }
}
