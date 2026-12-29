use crownplugin_proto::SearchHit;

use super::{Results, Runtime, SearchResults, Selection, update_results, visible_rows};

#[test]
fn only_changed_answers_refresh_the_visible_results() {
    let mut runtime = Runtime::new();
    let results = runtime.signal(Results::new("term", &[]));
    let selection = runtime.signal(Selection::default());
    runtime.effect(move |runtime| {
        results.with(runtime, |current| current.sections.len());
    });
    assert!(runtime.flush().is_ok());
    let mut answer = SearchResults {
        query: "term".into(),
        plugin: "dev.test".into(),
        provider: "local".into(),
        name: "Installed".into(),
        hits: vec![SearchHit {
            id: "terminal".into(),
            title: "Terminal".into(),
            subtitle: String::new(),
            icon: None,
        }],
    };
    update_results(&mut runtime, results, selection, answer.clone());
    assert_eq!(runtime.flush().map(|stats| stats.observers_run), Ok(1));
    update_results(&mut runtime, results, selection, answer.clone());
    assert_eq!(runtime.flush().map(|stats| stats.observers_run), Ok(0));
    answer.query = "previous".into();
    answer.hits.clear();
    update_results(&mut runtime, results, selection, answer.clone());
    assert_eq!(runtime.flush().map(|stats| stats.observers_run), Ok(0));
    assert_eq!(
        results.with(&mut runtime, |current| current.sections.len()),
        1
    );
    answer.query = "term".into();
    update_results(&mut runtime, results, selection, answer);
    assert_eq!(runtime.flush().map(|stats| stats.observers_run), Ok(1));
    assert!(results.with(&mut runtime, |current| current.sections.is_empty()));
}

fn provider_answer(provider: &str, ids: &[&str]) -> SearchResults {
    SearchResults {
        query: "term".into(),
        plugin: "dev.test".into(),
        provider: provider.into(),
        name: provider.into(),
        hits: ids
            .iter()
            .map(|&id| SearchHit {
                id: id.into(),
                title: id.into(),
                subtitle: String::new(),
                icon: None,
            })
            .collect(),
    }
}

#[test]
fn a_late_answer_keeps_the_highlight_on_the_same_command() {
    let mut runtime = Runtime::new();
    let results = runtime.signal(Results::new("term", &[]));
    let selection = runtime.signal(Selection::default());
    let answer = |runtime: &mut Runtime, provider, ids: &[&str]| {
        update_results(runtime, results, selection, provider_answer(provider, ids));
    };
    answer(&mut runtime, "first", &[]);
    answer(&mut runtime, "second", &["b0", "b1"]);
    selection.update(&mut runtime, |row| *row = row.step(1, 2));
    answer(&mut runtime, "first", &["a0"]);
    assert_eq!(selection.get(&mut runtime), Selection(2));
    let selected = selection.get(&mut runtime);
    assert!(results.with(&mut runtime, |current| {
        visible_rows(current)
            .nth(selected.0)
            .is_some_and(|row| row.title == "b1")
    }));
    answer(&mut runtime, "second", &["b1", "b0"]);
    assert_eq!(selection.get(&mut runtime), Selection(1));
    answer(&mut runtime, "second", &["b0"]);
    assert_eq!(selection.get(&mut runtime), Selection(0));
}

#[test]
fn a_command_that_no_longer_fits_cannot_stay_selected() {
    let mut runtime = Runtime::new();
    let mut initial = Results::new("term", &[]);
    initial.answer(provider_answer("first", &[]));
    initial.answer(provider_answer(
        "second",
        &["0", "1", "2", "3", "4", "5", "6"],
    ));
    let last = visible_rows(&initial).count() - 1;
    let selection = runtime.signal(Selection(last));
    let results = runtime.signal(initial);
    update_results(
        &mut runtime,
        results,
        selection,
        provider_answer("first", &["new"]),
    );
    assert!(results.with(&mut runtime, |current| {
        visible_rows(current).count() <= last && current.sections[1].rows.len() == 7
    }));
    assert_eq!(selection.get(&mut runtime), Selection(0));
}
