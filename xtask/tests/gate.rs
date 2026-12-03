/*
 * Copyright 2026 Julien Bombled
 *
 * Licensed under the Apache License, Version 2.0 (the "License");
 * you may not use this file except in compliance with the License.
 * You may obtain a copy of the License at
 *
 *     http://www.apache.org/licenses/LICENSE-2.0
 *
 * Unless required by applicable law or agreed to in writing, software
 * distributed under the License is distributed on an "AS IS" BASIS,
 * WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
 * See the License for the specific language governing permissions and
 * limitations under the License.
 */

use xtask::gate::{Action, plan};

#[test]
fn the_gate_runs_in_the_documented_order() {
    let names: Vec<&str> = plan(false).iter().map(|step| step.name).collect();
    assert_eq!(
        names,
        [
            "cargo fmt --all --check",
            "cargo clippy --workspace --all-targets -- -D warnings",
            "cargo test --workspace --exclude winforge-gui",
            "cargo test -p winforge-gui -- --test-threads=1",
            "cargo deny check",
            "typography guard",
        ]
    );
}

#[test]
fn the_interface_tests_are_run_on_one_thread_and_nothing_else_is() {
    // Not a style choice: the interface test binary crashes about one run in six when its
    // tests share threads, and the reason is below this project. See the comment in
    // gate.rs and the entry in docs/roadmap.md.
    let single_threaded: Vec<&str> = plan(false)
        .iter()
        .filter_map(|step| match &step.action {
            Action::Cargo(arguments) if arguments.contains(&"--test-threads=1") => Some(step.name),
            _ => None,
        })
        .collect();
    assert_eq!(
        single_threaded,
        ["cargo test -p winforge-gui -- --test-threads=1"]
    );

    let excludes_the_interface = plan(false).iter().any(|step| match &step.action {
        Action::Cargo(arguments) => {
            arguments.contains(&"--workspace") && arguments.contains(&"winforge-gui")
        }
        _ => false,
    });
    assert!(
        excludes_the_interface,
        "the workspace test step must leave the interface out, or its tests run twice and \
         the flaky run comes back"
    );
}

#[test]
fn only_ci_requires_cargo_deny() {
    let required = |ci| {
        plan(ci)
            .into_iter()
            .find_map(|step| match step.action {
                Action::Deny { required } => Some(required),
                _ => None,
            })
            .expect("the plan has a deny step")
    };
    assert!(!required(false));
    assert!(required(true));
}
