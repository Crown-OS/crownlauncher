//! Transient systemd scopes for launched apps. Each app gets a cgroup of its own, so the
//! compositor's dmemcg integration can give device memory to the focused app.

use std::{
    path::Path,
    process::{Command, Stdio},
    sync::{
        OnceLock,
        atomic::{AtomicU64, Ordering},
    },
};

/// The first systemd release that knows `--expand-environment`.
const EXPAND_ENVIRONMENT_SINCE: u32 = 254;
/// systemd refuses unit names longer than this, the suffix included.
const UNIT_NAME_LIMIT: usize = 256;
const UNIT_PREFIX: &str = "app-crownos-";
const UNIT_SUFFIX: &str = ".scope";

static LAUNCH_SERIAL: AtomicU64 = AtomicU64::new(0);

/// The `systemd-run` arguments that start a command in a new scope for `app_id`. Put them in
/// front of the command. Empty when the session has no systemd user manager.
pub fn scope_arguments(app_id: &str) -> Vec<String> {
    let Some(systemd_version) = user_manager_version() else {
        return Vec::new();
    };
    let mut arguments: Vec<String> = ["systemd-run", "--user", "--scope", "--quiet", "--collect"]
        .map(String::from)
        .into();
    arguments.push(format!("--unit={}", unit_name(app_id)));
    if systemd_version >= EXPAND_ENVIRONMENT_SINCE {
        arguments.push("--expand-environment=no".into());
    }
    arguments.push("--".into());
    arguments
}

/// The `systemd-run` version, when the user bus is there to reach the manager. `setsid --fork`
/// hides a `systemd-run` that fails, and the app then does not start, so this is checked before
/// the first launch. A session does not get a user manager later.
fn user_manager_version() -> Option<u32> {
    static VERSION: OnceLock<Option<u32>> = OnceLock::new();
    *VERSION.get_or_init(|| {
        let runtime_directory = std::env::var_os("XDG_RUNTIME_DIR")?;
        if !Path::new(&runtime_directory).join("bus").exists() {
            return None;
        }
        let output = Command::new("systemd-run")
            .arg("--version")
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .output()
            .ok()?;
        output
            .status
            .success()
            .then(|| parse_version(&String::from_utf8_lossy(&output.stdout)).unwrap_or(0))
    })
}

/// The major version from `systemd 258 (258.2-1-arch)`.
fn parse_version(version_output: &str) -> Option<u32> {
    let version = version_output.split_whitespace().nth(1)?;
    let major = version
        .split(|character: char| !character.is_ascii_digit())
        .next()?;
    major.parse().ok()
}

/// `app-crownos-<app-id>-<pid>-<serial>`. Characters that systemd does not allow in a unit name
/// become `-`, and the app id is cut so that the name stays in the systemd limit.
fn unit_name(app_id: &str) -> String {
    let serial = LAUNCH_SERIAL.fetch_add(1, Ordering::Relaxed);
    let unique_part = format!("-{}-{serial}", std::process::id());
    let app_id_limit = UNIT_NAME_LIMIT - UNIT_PREFIX.len() - unique_part.len() - UNIT_SUFFIX.len();
    let sanitized_app_id: String = app_id
        .chars()
        .take(app_id_limit)
        .map(|character| match character {
            'a'..='z' | 'A'..='Z' | '0'..='9' | ':' | '_' | '.' | '-' => character,
            _ => '-',
        })
        .collect();
    format!("{UNIT_PREFIX}{sanitized_app_id}{unique_part}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_unit_name_carries_the_sanitized_app_id() {
        assert!(unit_name("org.mozilla.firefox").starts_with("app-crownos-org.mozilla.firefox-"));
        assert!(unit_name("io/crown os/files").starts_with("app-crownos-io-crown-os-files-"));
    }

    #[test]
    fn unit_names_do_not_repeat() {
        assert_ne!(unit_name("xterm"), unit_name("xterm"));
    }

    #[test]
    fn the_unit_name_stays_in_the_systemd_limit() {
        let name = unit_name(&"é".repeat(300));
        assert!(
            name.len() + UNIT_SUFFIX.len() <= UNIT_NAME_LIMIT,
            "{name} is too long"
        );
    }

    #[test]
    fn the_major_version_comes_from_the_version_line() {
        assert_eq!(parse_version("systemd 258 (258.2-1-arch)\n+PAM"), Some(258));
        assert_eq!(parse_version("systemd 259~rc1 (259~rc1-1)"), Some(259));
        assert_eq!(parse_version(""), None);
    }
}
