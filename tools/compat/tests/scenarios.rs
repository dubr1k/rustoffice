//! Все сценарии обязаны проходить на эталонах из Git.

use std::path::Path;

#[test]
fn scenarios_pass_on_committed_samples() {
    let samples = concat!(env!("CARGO_MANIFEST_DIR"), "/../../fixtures/synthetic");
    let mut failures = Vec::new();
    for run in ro_compat::run(Path::new(samples)) {
        for check in &run.outcome.checks {
            if let Some(failure) = &check.failure {
                failures.push(format!("{} {}: {failure}", run.outcome.id, check.name));
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
