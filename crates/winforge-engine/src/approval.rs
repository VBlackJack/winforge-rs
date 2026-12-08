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

//! A short name for what a plan will do, so that two processes can agree that they mean the
//! same plan.
//!
//! The window that asks for administrator permission hands the selection to an elevated
//! copy of itself, which builds its own plan. The digest of the plan the person saw travels
//! on the command line: the elevated copy starts the run by itself only when the plan it
//! built has the same digest.

use std::fmt::Write;

use sha2::{Digest, Sha256};
use winforge_core::plan::Plan;

/// The lowercase hexadecimal SHA256 of what `plan` will do, in order.
///
/// Each operation contributes its application identifier, its kind, its source and the
/// identifier that source knows it by. The plan's own identifier, its creation time, its
/// environment and what it skips are left out: two builds of the same selection on the same
/// computer differ in the first two only, and the run is made of the operations.
/// `requires_elevation`, `per_user` and `offered` are left out on purpose too: the first two
/// come from the catalog compiled into this same executable, and `offered` is a version winget
/// may move between the two copies while the person approved the update of the application.
///
/// Every field is written as its length in bytes (a `u64`, little-endian) followed by its
/// bytes, and the operations are preceded by their count, so no two different plans can
/// write the same bytes whatever characters the fields hold. The kind and the source are
/// written as the names the variants carry in the code, which two copies of the same
/// executable agree on.
#[must_use]
pub fn plan_digest(plan: &Plan) -> String {
    let mut hasher = Sha256::new();
    hasher.update((plan.operations.len() as u64).to_le_bytes());
    for operation in &plan.operations {
        write_field(&mut hasher, operation.app_id.as_str());
        write_field(&mut hasher, &format!("{:?}", operation.kind));
        write_field(&mut hasher, &format!("{:?}", operation.source));
        write_field(&mut hasher, &operation.source_identifier);
    }
    let mut hex = String::with_capacity(64);
    for byte in hasher.finalize() {
        let _ = write!(hex, "{byte:02x}");
    }
    hex
}

fn write_field(hasher: &mut Sha256, field: &str) {
    hasher.update((field.len() as u64).to_le_bytes());
    hasher.update(field.as_bytes());
}

#[cfg(test)]
mod tests {
    use super::plan_digest;
    use winforge_core::app::Environment;
    use winforge_core::ids::{AppId, Priority};
    use winforge_core::plan::{Operation, OperationKind, OperationReason, Plan, PlanId};
    use winforge_core::source::SourceKind;

    /// The SHA256 of eight zero bytes: the count of an empty plan.
    const EMPTY_DIGEST: &str = "af5570f5a1810b7af78caf4bc70a660f0df51e42baf91d4de5b2328de0e83dfc";

    fn operation(id: &str, source: SourceKind, identifier: &str) -> Operation {
        Operation {
            app_id: AppId::new(id).unwrap(),
            app_name: id.to_owned(),
            kind: OperationKind::Install,
            offered: None,
            source,
            source_identifier: identifier.to_owned(),
            priority: Priority::new(50).unwrap(),
            requires_elevation: true,
            per_user: false,
            reason: OperationReason::Requested,
        }
    }

    fn plan(operations: Vec<Operation>) -> Plan {
        let created_at = jiff::Timestamp::now();
        Plan {
            id: PlanId::from_time(created_at),
            created_at,
            environment: Environment::PhysicalMachine,
            operations,
            skipped: Vec::new(),
        }
    }

    fn two() -> Vec<Operation> {
        vec![
            operation("alpha", SourceKind::Winget, "Vendor.Alpha"),
            operation("beta", SourceKind::Chocolatey, "beta"),
        ]
    }

    #[test]
    fn the_same_operations_give_the_same_digest_whenever_the_plan_was_built() {
        let first = plan_digest(&plan(two()));
        let second = plan_digest(&plan(two()));
        assert_eq!(first, second);
        assert_eq!(first.len(), 64);
        assert!(first.bytes().all(|byte| byte.is_ascii_hexdigit()));
        assert_eq!(first, first.to_lowercase());
    }

    #[test]
    fn the_empty_plan_has_a_fixed_digest() {
        assert_eq!(plan_digest(&plan(Vec::new())), EMPTY_DIGEST);
    }

    #[test]
    fn a_different_order_gives_a_different_digest() {
        let mut reordered = two();
        reordered.reverse();
        assert_ne!(plan_digest(&plan(two())), plan_digest(&plan(reordered)));
    }

    #[test]
    fn a_different_source_gives_a_different_digest() {
        let mut other = two();
        other[0].source = SourceKind::Store;
        assert_ne!(plan_digest(&plan(two())), plan_digest(&plan(other)));
        let mut other = two();
        other[1].source_identifier = "beta2".to_owned();
        assert_ne!(plan_digest(&plan(two())), plan_digest(&plan(other)));
        let mut other = two();
        other[0].kind = OperationKind::Update;
        assert_ne!(plan_digest(&plan(two())), plan_digest(&plan(other)));
    }

    #[test]
    fn an_added_operation_gives_a_different_digest() {
        let mut more = two();
        more.push(operation("gamma", SourceKind::Winget, "Vendor.Gamma"));
        assert_ne!(plan_digest(&plan(two())), plan_digest(&plan(more)));
    }

    #[test]
    fn fields_cannot_be_shifted_across_their_boundaries() {
        let first = vec![operation("ab", SourceKind::Winget, "c")];
        let second = vec![operation("a", SourceKind::Winget, "bc")];
        assert_ne!(plan_digest(&plan(first)), plan_digest(&plan(second)));
    }
}
