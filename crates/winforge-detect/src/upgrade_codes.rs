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

//! Which products are alone in their Windows Installer product family.
//!
//! Reading the families is in the Windows module; this part is pure so that it is tested on
//! any host.

use std::collections::HashMap;

use winforge_core::detection::InstalledPackage;

use crate::uninstall::GUID_GROUPS;

/// The length of a packed GUID: the digits of its groups, with no braces and no hyphens.
const PACKED_GUID_LEN: usize = 32;
/// How many leading groups are written backwards whole in the packed form.
const REVERSED_GROUPS: usize = 3;
/// In the other groups, the number of digits that change places with each other.
const SWAPPED_DIGITS: usize = 2;

/// One product family as the registry lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Family {
    /// The upgrade code, in the packed form the registry names the family by.
    pub packed_upgrade_code: String,
    /// The product codes of its installed products, packed too.
    pub packed_product_codes: Vec<String>,
}

/// The products that are alone in their family.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LoneProducts {
    /// Upgrade code by product code, both braced and in upper case.
    upgrade_codes: HashMap<String, String>,
}

impl LoneProducts {
    /// Keeps a product only when its family lists no other and no other family lists it: with
    /// two candidates, an upgrade code would not say which one is meant. A name that cannot be
    /// unpacked still counts, as a member and as an owner.
    #[must_use]
    pub fn from_families(families: &[Family]) -> Self {
        let mut owners: HashMap<String, usize> = HashMap::new();
        for product in families
            .iter()
            .flat_map(|family| &family.packed_product_codes)
        {
            *owners.entry(product.to_ascii_uppercase()).or_default() += 1;
        }
        let upgrade_codes = families
            .iter()
            .filter_map(|family| {
                let [product] = family.packed_product_codes.as_slice() else {
                    return None;
                };
                if owners.get(&product.to_ascii_uppercase()) != Some(&1) {
                    return None;
                }
                Some((unpack(product)?, unpack(&family.packed_upgrade_code)?))
            })
            .collect();
        Self { upgrade_codes }
    }

    /// The upgrade code of `product_code`, when it is alone in its family. Case is ignored:
    /// real uninstall keys exist in lower case.
    #[must_use]
    pub fn upgrade_code_of(&self, product_code: &str) -> Option<&str> {
        self.upgrade_codes
            .get(&product_code.to_ascii_uppercase())
            .map(String::as_str)
    }
}

/// The braced, upper case form of a packed GUID, or `None` when `packed` is not one.
fn unpack(packed: &str) -> Option<String> {
    if packed.len() != PACKED_GUID_LEN || !packed.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let upper = packed.to_ascii_uppercase();
    let mut rest = upper.as_str();
    let mut groups = Vec::with_capacity(GUID_GROUPS.len());
    for (index, len) in GUID_GROUPS.into_iter().enumerate() {
        let (group, tail) = rest.split_at(len);
        rest = tail;
        let digits: Vec<char> = group.chars().collect();
        let unpacked: String = if index < REVERSED_GROUPS {
            digits.iter().rev().collect()
        } else {
            digits
                .chunks(SWAPPED_DIGITS)
                .flat_map(|pair| pair.iter().rev())
                .collect()
        };
        groups.push(unpacked);
    }
    Some(format!("{{{}}}", groups.join("-")))
}

/// Gives each package the upgrade code of its product code, and none to a package that has no
/// product code or is not alone in its family.
pub fn give_upgrade_codes(packages: &mut [InstalledPackage], lone: &LoneProducts) {
    for package in packages {
        package.upgrade_code = package
            .msi_product_code
            .as_deref()
            .and_then(|code| lone.upgrade_code_of(code))
            .map(str::to_owned);
    }
}

#[cfg(test)]
mod tests {
    use winforge_core::detection::{InstallScope, RegistryView};

    use super::*;
    use crate::uninstall::{RawEntry, build_package};

    const PRODUCT: &str = "{0A1B2C3D-4E5F-6789-ABCD-EF0123456789}";
    const PACKED_PRODUCT: &str = "D3C2B1A0F5E49876BADCFE1032547698";
    const UPGRADE: &str = "{11111111-2222-3333-4444-555555555555}";
    const PACKED_UPGRADE: &str = "11111111222233334444555555555555";
    const OTHER_PACKED_UPGRADE: &str = "66666666777788889999AAAAAAAAAAAA";
    const OTHER_PACKED_PRODUCT: &str = "BBBBBBBBCCCCDDDDEEEEFFFFFFFFFFFF";

    fn family(upgrade: &str, products: &[&str]) -> Family {
        Family {
            packed_upgrade_code: upgrade.to_owned(),
            packed_product_codes: products.iter().map(|code| (*code).to_owned()).collect(),
        }
    }

    fn lone(families: &[Family]) -> LoneProducts {
        LoneProducts::from_families(families)
    }

    fn package(key: &str, windows_installer: Option<u64>) -> InstalledPackage {
        let entry = RawEntry {
            display_name: Some("App".to_owned()),
            windows_installer,
            ..RawEntry::default()
        };
        build_package(key, entry, InstallScope::Machine, RegistryView::Bits64).unwrap()
    }

    #[test]
    fn a_packed_guid_is_unpacked_group_by_group() {
        assert_eq!(unpack(PACKED_PRODUCT).as_deref(), Some(PRODUCT));
        assert_eq!(
            unpack(&PACKED_PRODUCT.to_ascii_lowercase()).as_deref(),
            Some(PRODUCT)
        );
    }

    #[test]
    fn a_name_that_is_not_32_hex_digits_is_not_unpacked() {
        assert_eq!(unpack(""), None);
        assert_eq!(unpack(&PACKED_PRODUCT[1..]), None);
        assert_eq!(unpack(&format!("{PACKED_PRODUCT}0")), None);
        assert_eq!(unpack(&format!("G{}", &PACKED_PRODUCT[1..])), None);
        // Thirty two bytes, one character of which is two of them.
        assert_eq!(unpack(&format!("\u{e9}{}", &PACKED_PRODUCT[2..])), None);
    }

    #[test]
    fn a_product_alone_in_its_family_gets_its_upgrade_code() {
        let lone = lone(&[family(PACKED_UPGRADE, &[PACKED_PRODUCT])]);
        assert_eq!(lone.upgrade_code_of(PRODUCT), Some(UPGRADE));
    }

    #[test]
    fn two_products_of_one_family_get_no_upgrade_code() {
        let lone = lone(&[family(
            PACKED_UPGRADE,
            &[PACKED_PRODUCT, OTHER_PACKED_PRODUCT],
        )]);
        assert_eq!(lone, LoneProducts::default());
    }

    #[test]
    fn a_product_listed_by_two_families_gets_no_upgrade_code_whatever_its_case() {
        for second in [PACKED_PRODUCT, &PACKED_PRODUCT.to_ascii_lowercase()] {
            let lone = lone(&[
                family(PACKED_UPGRADE, &[PACKED_PRODUCT]),
                family(OTHER_PACKED_UPGRADE, &[second]),
            ]);
            assert_eq!(lone, LoneProducts::default(), "{second}");
        }
    }

    #[test]
    fn a_member_that_cannot_be_unpacked_still_counts() {
        let lone = lone(&[family(PACKED_UPGRADE, &[PACKED_PRODUCT, "unreadable"])]);
        assert_eq!(lone.upgrade_code_of(PRODUCT), None);
    }

    #[test]
    fn a_family_that_cannot_be_unpacked_still_owns_its_product() {
        let lone = lone(&[
            family(PACKED_UPGRADE, &[PACKED_PRODUCT]),
            family("unreadable", &[PACKED_PRODUCT]),
        ]);
        assert_eq!(lone.upgrade_code_of(PRODUCT), None);
    }

    #[test]
    fn the_lookup_of_a_product_code_ignores_its_case() {
        let lone = lone(&[family(PACKED_UPGRADE, &[PACKED_PRODUCT])]);
        assert_eq!(
            lone.upgrade_code_of(&PRODUCT.to_ascii_lowercase()),
            Some(UPGRADE)
        );
    }

    #[test]
    fn only_the_product_code_of_a_package_gives_it_an_upgrade_code() {
        let lone = lone(&[family(PACKED_UPGRADE, &[PACKED_PRODUCT])]);
        let mut packages = [
            package(PRODUCT, Some(1)),
            // Its key reads like the product code, and Windows Installer does not own it.
            package(PRODUCT, None),
            package("{00000000-0000-0000-0000-000000000000}", Some(1)),
        ];
        give_upgrade_codes(&mut packages, &lone);
        let codes: Vec<Option<&str>> = packages
            .iter()
            .map(|package| package.upgrade_code.as_deref())
            .collect();
        assert_eq!(codes, [Some(UPGRADE), None, None]);
    }
}
