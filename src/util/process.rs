use std::fmt::Write as _;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};

use super::non_default_gpu::GpuPreference;

static SCOPE_SERIAL: AtomicU64 = AtomicU64::new(0);

/// Runs `argv` in a systemd scope of its own, off the UI thread. The scope gives the app a cgroup
/// of its own, which dmemcg-booster uses to hand device memory to the focused app. `setsid
/// --fork` returns at once, so the program outlives the launcher and never lingers as its zombie.
pub fn spawn_detached(argv: Vec<String>, gpu: GpuPreference, app_id: &str) {
    spawn(argv, gpu, Some(scope_unit_name(app_id)));
}

/// Builds the scope unit name for one launch, `app-crownos-<app>-<pid>-<serial>`. Anything
/// systemd does not allow in a unit name becomes a dash.
fn scope_unit_name(app_id: &str) -> String {
    let mut name = String::with_capacity(app_id.len() + 32);
    name.push_str("app-crownos-");
    for ch in app_id.chars() {
        if ch.is_ascii_alphanumeric() || matches!(ch, '_' | '.' | '-') {
            name.push(ch);
        } else {
            name.push('-');
        }
    }
    let serial = SCOPE_SERIAL.fetch_add(1, Ordering::Relaxed);
    let _ = write!(name, "-{}-{serial}", std::process::id());
    name
}

fn spawn(argv: Vec<String>, gpu: GpuPreference, unit: Option<String>) {
    let spawned = std::thread::Builder::new()
        .name("crownlauncher-spawn".into())
        .spawn(move || {
            let mut command = Command::new("setsid");
            command.arg("--fork");
            if let Some(unit) = &unit {
                command
                    .arg("systemd-run")
                    .arg("--user")
                    .arg("--scope")
                    .arg("--quiet")
                    .arg("--collect")
                    .arg(format!("--unit={unit}"))
                    .arg("--");
            }
            command
                .args(&argv)
                .envs(gpu.environment().iter().map(|(key, value)| (key, value)))
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null());
            match command.status() {
                Ok(status) if unit.is_none() || status.success() => {}
                Ok(status) => {
                    log::warn!("systemd-run {argv:?}: {status}; starting without a scope");
                    spawn(argv, gpu, None);
                }
                Err(error) if unit.is_some() => {
                    log::warn!("systemd-run {argv:?}: {error}; starting without a scope");
                    spawn(argv, gpu, None);
                }
                Err(error) => {
                    log::warn!("spawn {argv:?}: {error}");
                }
            }
        });
    if let Err(error) = spawned {
        log::warn!("could not start the spawn thread: {error}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_scope_name_carries_the_sanitized_app_id() {
        let name = scope_unit_name("org.mozilla.firefox");
        assert!(name.starts_with("app-crownos-org.mozilla.firefox-"));
        let name = scope_unit_name("io/crown os/files");
        assert!(name.starts_with("app-crownos-io-crown-os-files-"));
    }

    #[test]
    fn scope_names_do_not_repeat() {
        assert_ne!(scope_unit_name("xterm"), scope_unit_name("xterm"));
    }
}
