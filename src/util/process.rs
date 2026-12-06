use std::fmt::Write as _;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering};

use super::non_default_gpu::GpuPreference;

static SCOPE_SERIAL: AtomicU64 = AtomicU64::new(0);

/// Runs `argv` in a systemd scope of its own, off the UI thread. The scope gives the app a cgroup
/// of its own, which dmemcg-booster uses to hand device memory to the focused app. `setsid
/// --fork` returns at once, so the program outlives the launcher and never lingers as its zombie.
pub fn spawn_detached(argv: Vec<String>, gpu: GpuPreference, app_id: &str) {
    let unit = scopes_available().then(|| scope_unit_name(app_id));
    if unit.is_none() {
        log::info!("no user manager or no systemd-run; launching without scopes");
    }
    spawn(argv, gpu, unit);
}

/// Whether this session can start scopes at all. `setsid --fork` reports success as soon as it
/// forks, so a `systemd-run` failure further down is invisible and the app never starts: without
/// the user bus (no manager running) or without the binary, go straight to the unscoped launch
/// instead. Checked once; a session cannot gain a manager mid-run.
fn scopes_available() -> bool {
    static AVAILABLE: OnceLock<bool> = OnceLock::new();
    *AVAILABLE.get_or_init(|| {
        let bus = std::env::var_os("XDG_RUNTIME_DIR")
            .map(|dir| PathBuf::from(dir).join("bus").exists())
            .unwrap_or(false);
        let binary = Command::new("systemd-run")
            .arg("--version")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok();
        bus && binary
    })
}

/// The running systemd's major version, when scopes are available. From systemd 255,
/// `systemd-run --scope` expands `$` references in the command line unless told not to; older
/// releases do not know the flag, so it only goes out when accepted.
fn systemd_version() -> Option<u32> {
    static VERSION: OnceLock<Option<u32>> = OnceLock::new();
    *VERSION.get_or_init(|| {
        let output = Command::new("systemd-run").arg("--version").output().ok()?;
        let text = String::from_utf8_lossy(&output.stdout);
        text.split_whitespace().nth(1)?.parse().ok()
    })
}

/// Builds the scope unit name for one launch, `app-crownos-<app>-<pid>-<serial>`. Anything
/// systemd does not allow in a unit name becomes a dash.
fn scope_unit_name(app_id: &str) -> String {
    // systemd caps a unit name at 256 bytes including the ".scope" it appends; keep the id short
    // enough for the prefix, pid and serial. Sanitized characters are ASCII, so this is bytes.
    const APP_ID_CAP: usize = 200;
    let mut name = String::with_capacity(APP_ID_CAP + 32);
    name.push_str("app-crownos-");
    for ch in app_id.chars().take(APP_ID_CAP) {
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
                    .arg(format!("--unit={unit}"));
                if systemd_version().is_some_and(|version| version >= 255) {
                    command.arg("--expand-environment=no");
                }
                command.arg("--");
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

    #[test]
    fn the_scope_name_stays_within_systemds_limit() {
        let name = scope_unit_name(&"a".repeat(240));
        assert!(name.len() + ".scope".len() <= 256, "{name} is too long");
    }
}
