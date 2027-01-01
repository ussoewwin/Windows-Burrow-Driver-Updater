//! Dedicated non-AMD chipset detection rules (Intel, VIA, SiS, ASMedia).
//!
//! References IObit Driver Booster's measured inclusion rules:
//! - `RqstFilter.ini` `[MATCHING]` matches PCI hardware by `PCI\VEN_$$$$&DEV_$$$$`
//!   (base Vendor+Device ID; existing `build_fallback_hwid_queries` already queries
//!   this base key in addition to the REV-stripped specific key).
//! - `InstConf.ini` `[ImportantDevice]` sets `PCI=1`: PCI devices are important and
//!   are NOT excluded just because they currently use a Microsoft generic INF
//!   (`pci.inf` / `machine.inf`, provider = Microsoft, class = System).
//!
//! AMD is intentionally excluded here so AMD's own dedicated chipset package path
//! stays completely separate and its Microsoft-system skip behavior is unchanged.

/// Non-AMD chipset silicon vendor prefixes (`PCI\VEN_xxxx&DEV_`).
/// Explicitly excludes AMD (`VEN_1022`) because AMD uses its own package check.
const NON_AMD_CHIPSET_PCI_VEN_PREFIXES: &[&str] = &[
    "PCI\\VEN_8086&DEV_", // Intel (LPC, host bridge, SMBus, PMC, PCI bridges)
    "PCI\\VEN_1106&DEV_", // VIA
    "PCI\\VEN_1039&DEV_", // SiS
    "PCI\\VEN_1B21&DEV_", // ASMedia
];

/// Whether this device is a non-AMD chipset System-class PCI controller that
/// should be matched by Hardware ID against Microsoft Update Catalog like IObit
/// treats important PCI devices.
pub fn is_non_amd_chipset_system_pci_device(
    device_class: &str,
    hardware_ids: &[String],
) -> bool {
    if !device_class.eq_ignore_ascii_case("System") {
        return false;
    }
    hardware_ids.iter().any(|h| {
        let u = h.trim().to_ascii_uppercase();
        if u.starts_with("PCI\\VEN_1022&DEV_") {
            return false;
        }
        NON_AMD_CHIPSET_PCI_VEN_PREFIXES
            .iter()
            .any(|p| u.starts_with(p))
    })
}

/// Exact replacement predicate for the MS Catalog generic-Microsoft-system skip.
/// For every non-matching device it returns the byte-identical result of
/// `is_generic_microsoft_system_device`; only non-AMD chipset System-class PCI
/// controllers are allowed through despite using a Microsoft generic INF.
pub fn should_skip_ms_catalog_for_generic_ms_device(
    device_class: &str,
    provider: &str,
    hardware_ids: &[String],
) -> bool {
    crate::catalog::is_generic_microsoft_system_device(device_class, provider)
        && !is_non_amd_chipset_system_pci_device(device_class, hardware_ids)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn strs(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn intel_chipset_system_pci_is_not_skipped_despite_microsoft_provider() {
        let ids = strs(&[
            "PCI\\VEN_8086&DEV_7A8C&SUBSYS_33281B21&REV_01",
            "PCI\\VEN_8086&DEV_7A8C",
        ]);
        assert!(is_non_amd_chipset_system_pci_device("System", &ids));
        assert!(!should_skip_ms_catalog_for_generic_ms_device(
            "System", "Microsoft", &ids
        ));

        // Existing query builder still produces IObit's base VEN&DEV query key.
        let queries = crate::vendor_catalog::build_fallback_hwid_queries(&ids);
        assert!(queries.iter().any(|q| q == "PCI\\VEN_8086&DEV_7A8C"));

        // Other non-AMD chipset vendors are covered too.
        for ven in ["1106", "1039", "1B21"] {
            let vids = strs(&[&format!("PCI\\VEN_{ven}&DEV_1234&REV_01")]);
            assert!(is_non_amd_chipset_system_pci_device("System", &vids));
            assert!(!should_skip_ms_catalog_for_generic_ms_device(
                "System", "Microsoft", &vids
            ));
        }
    }

    #[test]
    fn non_target_devices_keep_exact_legacy_skip_behavior() {
        let amd_bridge = strs(&["PCI\\VEN_1022&DEV_14DA&SUBSYS_14DA1022"]);
        assert!(!is_non_amd_chipset_system_pci_device("System", &amd_bridge));
        assert!(should_skip_ms_catalog_for_generic_ms_device(
            "System",
            "Microsoft",
            &amd_bridge
        ));

        let intel_cpu = strs(&["ACPI\\AUTHENTICAMD_-_FAMILY_6"]);
        assert!(should_skip_ms_catalog_for_generic_ms_device(
            "Processor",
            "Microsoft",
            &intel_cpu
        ));

        let intel_disk = strs(&["PCI\\VEN_8086&DEV_A282"]);
        assert!(should_skip_ms_catalog_for_generic_ms_device(
            "DiskDrive",
            "Microsoft",
            &intel_disk
        ));

        // Non-PCI system device must remain skipped identically.
        let other_system = strs(&["ROOT\\SYSTEM\\0001"]);
        assert!(should_skip_ms_catalog_for_generic_ms_device(
            "System",
            "Microsoft",
            &other_system
        ));

        // Intel System controller already bound to vendor driver behaves as before.
        assert!(!should_skip_ms_catalog_for_generic_ms_device(
            "System", "Intel", &intel_disk
        ));
    }

    #[test]
    fn non_amd_chipset_requires_system_class_and_matching_hwid() {
        let intel_net = strs(&["PCI\\VEN_8086&DEV_15F3"]);
        assert!(!is_non_amd_chipset_system_pci_device("Net", &intel_net));
        assert_eq!(
            should_skip_ms_catalog_for_generic_ms_device("Net", "Microsoft", &intel_net),
            crate::catalog::is_generic_microsoft_system_device("Net", "Microsoft")
        );
        assert!(!is_non_amd_chipset_system_pci_device("System", &[]));
    }
}
