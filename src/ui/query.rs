use crownui::prelude::{Cx, Vector};

use super::state::Launcher;
use crate::{
    plugins::PluginCommand,
    search::{Query, Results, Selection, directory::is_directory_query},
};

/// The most apps a search lists, so a plugin's answer stays in view. An empty query lists
/// every installed app instead.
const APP_RESULTS: usize = 12;

/// Changes the query and searches again: the apps at once, the plugins as they answer.
pub fn edit(cx: &mut Cx, launcher: Launcher, change: impl FnOnce(&mut String)) {
    let before = launcher.query.get(cx);
    launcher.query.update(cx, change);
    let query = launcher.query.get(cx);
    if query == before {
        return;
    }
    list_apps(cx, launcher);
    if !is_directory_query(&query) {
        launcher.send(cx, PluginCommand::Search(query));
    }
}

/// Lists the apps matching the query afresh, dropping any plugin answers, with the top row
/// selected.
pub fn list_apps(cx: &mut Cx, launcher: Launcher) {
    let query = launcher.query.get(cx);
    let all = !launcher.searching(cx);
    let limit = if all { usize::MAX } else { APP_RESULTS };
    let found = launcher.catalog.with(cx, |catalog| {
        if is_directory_query(&query) {
            return Results::for_directory(&query, catalog);
        }
        let needle = Query::new(&query);
        let apps = catalog.search(&needle, limit);
        let mut results = Results::new(&query, &apps);
        if !all && let Some(settings) = catalog.get("crownos-settings") {
            results.add_settings(&needle, settings);
        }
        results
    });
    let rows = if all {
        found.sections.first().map_or(0, |apps| apps.rows.len())
    } else {
        0
    };
    launcher.results.set(cx, found);
    launcher.selection.set(cx, Selection::default());
    launcher.list_count.set(cx, rows);
    launcher.list_revision.update(cx, |revision| *revision += 1);
    launcher.list_scroll.scroll_to_offset(cx, Vector::ZERO);
}
