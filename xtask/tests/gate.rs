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
            "cargo test --workspace",
            "cargo deny check",
            "typography guard",
        ]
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
