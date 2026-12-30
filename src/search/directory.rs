use std::path::Path;

use crownos_actions_core::desktop::{OPEN_DIRECTORY, OpenDirectory};

use super::{Hit, Results, Row, RowIcon, Section};
use crate::catalog::{AppEntry, Catalog};

pub(crate) fn is_directory_query(query: &str) -> bool {
    Path::new(query).is_absolute()
}

pub(crate) fn directory_provider(catalog: &Catalog) -> Option<&AppEntry> {
    catalog
        .get(OPEN_DIRECTORY.application)
        .filter(|app| !app.terminal && app.exec.as_deref() == Some("crownos-files %U"))
}

impl Results {
    pub(crate) fn for_directory(query: &str, catalog: &Catalog) -> Self {
        let mut results = Self::new(query, &[]);
        if let Some(app) = directory_provider(catalog)
            && let Some(request) = OpenDirectory::new(query.into())
        {
            results.sections.push(Section {
                source: "files".into(),
                name: app.name.clone(),
                rows: vec![Row {
                    hit: Hit::Directory(request),
                    title: OPEN_DIRECTORY.title.into(),
                    subtitle: query.into(),
                    icon: RowIcon::App(app.id.clone()),
                }],
            });
        }
        results
    }
}
