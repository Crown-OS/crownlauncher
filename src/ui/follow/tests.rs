use crownplugin_proto::SearchHit;

use super::{Results, Runtime, SearchResults, update_results};

#[test]
fn only_changed_answers_refresh_the_visible_results() {
    let mut runtime = Runtime::new();
    let results = runtime.signal(Results::new("term", &[]));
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
    update_results(&mut runtime, results, answer.clone());
    assert_eq!(runtime.flush().map(|stats| stats.observers_run), Ok(1));
    update_results(&mut runtime, results, answer.clone());
    assert_eq!(runtime.flush().map(|stats| stats.observers_run), Ok(0));
    answer.query = "previous".into();
    answer.hits.clear();
    update_results(&mut runtime, results, answer.clone());
    assert_eq!(runtime.flush().map(|stats| stats.observers_run), Ok(0));
    assert_eq!(
        results.with(&mut runtime, |current| current.sections.len()),
        1
    );
    answer.query = "term".into();
    update_results(&mut runtime, results, answer);
    assert_eq!(runtime.flush().map(|stats| stats.observers_run), Ok(1));
    assert!(results.with(&mut runtime, |current| current.sections.is_empty()));
}
