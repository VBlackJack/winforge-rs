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

//! Every detection rule of the shipped catalog, evaluated against this computer.
//!
//! The unit tests of the two crates check the rules in isolation, against fixtures. This
//! one checks the thing nobody else does: that the catalog as shipped and the detector as
//! built agree. A rule that cannot be evaluated is the failure mode this project singled
//! out as the worst, because it answers "not installed" about software that is there and
//! the engine then installs it again.
//!
//! So the invariant is narrow and strict: every rule is either conclusive or says why it
//! is not, and none fails.

#![cfg(windows)]

use std::collections::BTreeMap;

use winforge_core::catalog::embedded::shipped_catalog;
use winforge_core::detection::{DetectionOutcome, Inventory};
use winforge_detect::WindowsInventory;
use winsafe::{HACCESSTOKEN, TokenInfo, co};

/// Whether this process holds an elevated token, read the way `winforge-engine` reads it.
/// Duplicated here because the engine depends on this crate.
fn elevated() -> bool {
    matches!(
        HACCESSTOKEN::GetCurrentProcessToken()
            .GetTokenInformation(co::TOKEN_INFORMATION_CLASS::Elevation),
        Ok(TokenInfo::Elevation(elevation)) if elevation.TokenIsElevated()
    )
}

#[test]
fn every_shipped_rule_is_conclusive_or_says_why_not() {
    let catalog = match shipped_catalog() {
        Ok(catalog) => catalog,
        Err(error) => panic!("the shipped catalog does not load: {error}"),
    };
    assert!(
        catalog.len() >= 190,
        "the shipped catalog holds {} applications, which is far fewer than expected",
        catalog.len()
    );

    let inventory = WindowsInventory::new();
    let mut present = Vec::new();
    let mut absent = 0_usize;
    let mut unsupported: BTreeMap<String, usize> = BTreeMap::new();
    let mut failed = Vec::new();
    let mut errored = Vec::new();

    for application in catalog.applications() {
        match inventory.evaluate(&application.detection) {
            Ok(DetectionOutcome::Present { version }) => {
                let version = version.map_or_else(|| "no version".to_owned(), |v| v.to_string());
                present.push(format!("{} ({version})", application.id));
            }
            Ok(DetectionOutcome::Absent) => absent += 1,
            Ok(DetectionOutcome::Unsupported { reason }) => {
                // Grouped by reason: the unimplemented rule kinds, and the Store packages
                // that could not tell.
                *unsupported.entry(format!("{reason:?}")).or_default() += 1;
            }
            Ok(DetectionOutcome::Failed { reason }) => {
                failed.push(format!("{}: {reason}", application.id));
            }
            Err(error) => errored.push(format!("{}: {error}", application.id)),
        }
    }

    println!("present: {}", present.len());
    for entry in &present {
        println!("  {entry}");
    }
    println!("absent: {absent}");
    for (reason, count) in &unsupported {
        println!("unsupported ({count}): {reason}");
    }

    assert!(
        errored.is_empty(),
        "the inventory could not be used for {} application(s): {}",
        errored.len(),
        errored.join("; ")
    );
    assert!(
        failed.is_empty(),
        "{} rule(s) of the shipped catalog cannot be evaluated on this computer, which \
         would report installed software as absent: {}",
        failed.len(),
        failed.join("; ")
    );

    // 1 detection by command, declared unimplemented rather than answered. No catalog file
    // declares a windows_feature detection rule today (one declares windows_feature as a
    // source, which is not a detection). If this number moves, either the catalog changed or
    // one of them was implemented; both deserve a look.
    //
    // 32 rather than 31 since 2026-12-03: microsoft-teams moved to a Store package rule.
    // Its file rule named classic Teams, a retired product, so it answered "absent" for an
    // installed application. One more declared gap, one fewer wrong answer.
    //
    // 17 rather than 32 since 2026-12-04: 15 of the 16 command rules were converted to file
    // and registry rules, because detection by command was refused (it would run programs
    // resolved from the PATH in the elevated process, and the PATH is not evidence that an
    // application is installed). The one that remains is openai-codex: it is vendored by npm,
    // its 323 MB tree carries no version resource and a second staging tree exists, so a
    // presence-only rule would be fragile. The catalog changed on purpose; this is not a
    // threshold to lower.
    //
    // 15 rather than 17 since 2026-12-04: wsl2 and windows-sandbox moved from the
    // unimplemented windows_feature rule to file rules (read from `catalog validate`).
    //
    // 1 rather than 15 since 2026-12-08, for the rule kinds that stay unimplemented: Store
    // package rules are read from the package API now. They can still answer "cannot tell",
    // and how many do depends on this run, not on the catalog: a name missing from the user
    // list is only absent when the provisioned list, which needs administrator rights, could
    // be read too. So the Store count is bounded by the catalog and not pinned, except
    // that it is pinned to 0 when the process is elevated, and every
    // other reason must still be exactly the one command rule.
    let store_rules = catalog
        .applications()
        .filter(|application| {
            matches!(
                application.detection,
                winforge_core::detection::DetectionRule::StoreApp { .. }
            )
        })
        .count();
    let unsupported_store = unsupported.get("StoreApp").copied().unwrap_or(0);
    assert!(
        unsupported_store <= store_rules,
        "{unsupported_store} Store package rules cannot tell, but the catalog holds {store_rules}"
    );
    if elevated() {
        assert_eq!(
            unsupported_store, 0,
            "elevated, both package lists are readable, so no Store rule may be unable to tell"
        );
    }
    let unsupported_other: usize = unsupported
        .iter()
        .filter(|(reason, _)| reason.as_str() != "StoreApp")
        .map(|(_, count)| count)
        .sum();
    assert_eq!(
        unsupported_other, 1,
        "expected 1 rule to be unimplemented besides the Store packages, found {unsupported_other}"
    );
    let unsupported_total = unsupported_store + unsupported_other;

    assert_eq!(
        present.len() + absent + unsupported_total,
        catalog.len(),
        "every application must fall in exactly one bucket"
    );
}
