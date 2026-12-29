use std::collections::HashMap;

use crownplugin_proto::{HitKey, SearchResults};

use crate::catalog::{AppEntry, DesktopId};

const APPS_SECTION: &str = "Applications";

/// What picking a row does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Hit {
    App(DesktopId),
    Plugin(HitKey),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RowIcon {
    App(DesktopId),
    /// A Lucide icon a plugin named.
    Symbol(String),
    Blank,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    pub hit: Hit,
    pub title: String,
    pub subtitle: String,
    pub icon: RowIcon,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Section {
    /// `plugin/provider`, or empty for the applications.
    pub source: String,
    pub name: String,
    pub rows: Vec<Row>,
}

/// Everything found for one query: the applications first, then each plugin provider in the
/// order its first answer arrived.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Results {
    pub query: String,
    pub sections: Vec<Section>,
    provider_order: HashMap<String, usize>,
}

impl Results {
    pub fn new(query: &str, apps: &[&AppEntry]) -> Self {
        let rows: Vec<Row> = apps
            .iter()
            .map(|app| Row {
                hit: Hit::App(app.id.clone()),
                title: app.name.clone(),
                subtitle: app.comment.clone().unwrap_or_default(),
                icon: RowIcon::App(app.id.clone()),
            })
            .collect();
        Self {
            query: query.to_owned(),
            provider_order: HashMap::new(),
            sections: (!rows.is_empty())
                .then(|| Section {
                    source: String::new(),
                    name: APPS_SECTION.to_owned(),
                    rows,
                })
                .into_iter()
                .collect(),
        }
    }

    /// Returns true for a changed section or a new provider. A first empty
    /// answer reserves the provider's place for later results.
    pub fn answer(&mut self, answer: SearchResults) -> bool {
        let Some(apply) = self.prepare_answer(answer) else {
            return false;
        };
        apply(self);
        true
    }

    /// Prepare an immediate in-place update. A stale or duplicate answer must
    /// leave the UI signal untouched.
    pub(crate) fn prepare_answer(
        &self,
        answer: SearchResults,
    ) -> Option<impl FnOnce(&mut Self) + use<>> {
        if answer.query != self.query {
            return None;
        }
        let source = format!("{}/{}", answer.plugin, answer.provider);
        let rows: Vec<Row> = answer
            .hits
            .into_iter()
            .map(|hit| Row {
                icon: hit.icon.map_or(RowIcon::Blank, RowIcon::Symbol),
                hit: Hit::Plugin(HitKey {
                    plugin: answer.plugin.clone(),
                    provider: answer.provider.clone(),
                    id: hit.id,
                }),
                title: hit.title,
                subtitle: hit.subtitle,
            })
            .collect();
        let next_rank = self.provider_order.len() + 1;
        let rank = self
            .provider_order
            .get(&source)
            .copied()
            .unwrap_or(next_rank);
        // Rank zero belongs to the applications, even when no app matches.
        let position = self.sections.binary_search_by_key(&rank, |section| {
            self.provider_order
                .get(&section.source)
                .copied()
                .unwrap_or_default()
        });
        let section = Section {
            source,
            name: answer.name,
            rows,
        };
        match position {
            Ok(index) if self.sections[index] == section => return None,
            Err(_) if section.rows.is_empty() && rank != next_rank => return None,
            _ => {}
        }
        Some(move |results: &mut Self| {
            if rank == next_rank {
                results.provider_order.insert(section.source.clone(), rank);
            }
            match (position, section.rows.is_empty()) {
                (Ok(index), true) => {
                    results.sections.remove(index);
                }
                (Ok(index), false) => results.sections[index] = section,
                (Err(index), false) => results.sections.insert(index, section),
                (Err(_), true) => {}
            }
        })
    }

    /// The sections cut down to what fits `budget` pixels, each header costing `header` and
    /// each row `row`. Every source gets its first row before any gets a second, so a long list
    /// of apps never crowds out a plugin's answer.
    pub fn fit(&self, budget: f32, header: f32, row: f32) -> Vec<Section> {
        self.fitted_sections(budget, header, row)
            .map(|(section, rows)| Section {
                source: section.source.clone(),
                name: section.name.clone(),
                rows: rows.to_vec(),
            })
            .collect()
    }

    pub(crate) fn fitted_sections(
        &self,
        budget: f32,
        header: f32,
        row: f32,
    ) -> impl Iterator<Item = (&Section, &[Row])> {
        let mut left = budget;
        let mut shown: Vec<usize> = Vec::with_capacity(self.sections.len());
        for _ in &self.sections {
            if left < header + row {
                break;
            }
            left -= header + row;
            shown.push(1);
        }
        let mut grew = true;
        while grew {
            grew = false;
            for (count, section) in shown.iter_mut().zip(&self.sections) {
                if left >= row && *count < section.rows.len() {
                    *count += 1;
                    left -= row;
                    grew = true;
                }
            }
        }
        shown
            .into_iter()
            .zip(&self.sections)
            .map(|(count, section)| (section, &section.rows[..count]))
    }
}

/// The highlighted row of the shown results, by position.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Selection(pub usize);

impl Selection {
    pub fn step(self, by: isize, rows: usize) -> Self {
        match rows {
            0 => Self(0),
            rows => Self(self.0.saturating_add_signed(by).min(rows - 1)),
        }
    }
}

#[cfg(test)]
mod tests {
    use crownplugin_proto::SearchHit;

    use super::*;

    fn answer(query: &str, provider: &str, titles: &[&str]) -> SearchResults {
        SearchResults {
            plugin: "dev.test".into(),
            provider: provider.into(),
            name: provider.to_uppercase(),
            query: query.into(),
            hits: titles
                .iter()
                .map(|title| SearchHit {
                    id: (*title).into(),
                    title: (*title).into(),
                    subtitle: String::new(),
                    icon: None,
                })
                .collect(),
        }
    }

    #[test]
    fn answers_to_another_query_are_ignored_and_repeats_change_nothing() {
        let mut results = Results::new("2+2", &[]);
        assert!(!results.answer(answer("2+", "calc", &["2"])));
        assert!(results.answer(answer("2+2", "calc", &["4"])));
        assert!(!results.answer(answer("2+2", "calc", &["4"])));
        assert_eq!(results.sections.len(), 1);
        assert!(results.answer(answer("2+2", "calc", &[])));
        assert!(
            results.sections.is_empty(),
            "an empty answer withdraws the section"
        );
    }

    #[test]
    fn a_renamed_provider_updates_its_header_without_reordering_results() {
        let mut results = Results::new("term", &[]);
        results.answer(answer("term", "local", &["Terminal"]));
        results.answer(answer("term", "remote", &["Terminal guide"]));
        let mut renamed = answer("term", "local", &["Terminal"]);
        renamed.name = "Installed".into();
        assert!(results.answer(renamed));
        let shown = results.fit(80.0, 20.0, 20.0);
        let headers: Vec<_> = shown.iter().map(|section| section.name.as_str()).collect();
        assert_eq!(headers, ["Installed", "REMOTE"]);
    }

    #[test]
    fn a_returning_provider_keeps_its_first_place_even_with_room_for_one_row() {
        for first in [&["First"][..], &[]] {
            let mut results = Results::new("term", &[]);
            results.answer(answer("term", "local", first));
            results.answer(answer("term", "remote", &["Guide"]));
            results.answer(answer("term", "local", &[]));
            assert!(!results.answer(answer("term", "local", &[])));
            assert_eq!(results.fit(40.0, 20.0, 20.0)[0].name, "REMOTE");
            assert!(results.answer(answer("term", "local", &["Terminal"])));
            let shown = results.fit(40.0, 20.0, 20.0);
            assert_eq!(shown.len(), 1);
            assert_eq!(shown[0].name, "LOCAL");
            assert_eq!(shown[0].rows[0].title, "Terminal");
        }
    }

    #[test]
    fn fitting_keeps_whole_headers_and_as_many_rows_as_there_is_room_for() {
        let mut results = Results::new("x", &[]);
        results.answer(answer("x", "a", &["1", "2", "3", "4"]));
        results.answer(answer("x", "b", &["5", "6"]));
        let counts = |budget| -> Vec<usize> {
            results
                .fit(budget, 20.0, 20.0)
                .iter()
                .map(|section| section.rows.len())
                .collect()
        };
        assert_eq!(
            counts(100.0),
            [2, 1],
            "both sources show before either grows"
        );
        assert_eq!(counts(200.0), [4, 2]);
        assert_eq!(counts(50.0), [1]);
        assert!(counts(30.0).is_empty());
    }

    #[test]
    fn fitting_a_long_answer_keeps_its_identity_and_the_hidden_rows() {
        let mut results = Results::new("term", &[]);
        results.answer(answer("term", "docs", &["one", "two", "three"]));
        let visible = results.fit(40.0, 20.0, 20.0);
        assert_eq!(visible.len(), 1);
        assert_eq!(visible[0].source, "dev.test/docs");
        assert_eq!(visible[0].name, "DOCS");
        assert_eq!(visible[0].rows, results.sections[0].rows[..1]);
        assert_eq!(results.fit(80.0, 20.0, 20.0), results.sections);
    }

    #[test]
    fn the_selection_stays_on_the_rows() {
        assert_eq!(Selection(0).step(-1, 3), Selection(0));
        assert_eq!(Selection(1).step(5, 3), Selection(2));
        assert_eq!(Selection(2).step(1, 0), Selection(0));
    }
}
