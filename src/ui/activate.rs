use crownui::prelude::Cx;

use super::{state::Launcher, visibility};
use crate::{catalog, plugins::PluginCommand, search::Hit};

/// Starts the app `id` and gets out of the way.
pub fn open_app(cx: &mut Cx, launcher: Launcher, id: &str) {
    let found = launcher
        .catalog
        .with(cx, |catalog| catalog.get(id).map(catalog::launch).is_some());
    if !found {
        log::warn!("{id} is not installed");
        return;
    }
    visibility::set(cx, launcher, false);
}

pub fn activate(cx: &mut Cx, launcher: Launcher, hit: &Hit) {
    match hit {
        Hit::App(id) => open_app(cx, launcher, id.as_str()),
        Hit::Directory(request) => {
            let gpu = launcher.catalog.with(cx, |catalog| {
                crate::search::directory::directory_provider(catalog).map(|app| app.gpu)
            });
            if let Some(gpu) = gpu
                && let Ok(argument) = request.clone().into_path().into_os_string().into_string()
            {
                let program = crownos_actions_core::desktop::OPEN_DIRECTORY.application;
                crate::util::process::spawn_detached(
                    vec![program.to_owned(), argument],
                    gpu,
                    program,
                );
                visibility::set(cx, launcher, false);
            }
        }
        Hit::Settings(page) => {
            let launched = launcher.catalog.with(cx, |catalog| {
                let Some(app) = catalog.get("crownos-settings") else {
                    return false;
                };
                if !app
                    .settings_pages
                    .iter()
                    .any(|(available, ..)| available == page)
                {
                    return false;
                }
                let program = crownos_actions_core::settings::OPEN_PAGE.application;
                crate::util::process::spawn_detached(
                    vec![program.to_owned(), page.slug().to_owned()],
                    app.gpu,
                    program,
                );
                true
            });
            if launched {
                visibility::set(cx, launcher, false);
            }
        }
        Hit::Plugin(key) => {
            launcher.send(cx, PluginCommand::Activate(key.clone()));
            visibility::set(cx, launcher, false);
        }
    }
}
