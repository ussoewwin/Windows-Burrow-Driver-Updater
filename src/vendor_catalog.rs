use crate::models::{DriverInfo, DriverUpdateCandidate, UpdateSource};
use crate::utils::{compare_versions, normalize_driver_date};
use regex::Regex;
use reqwest::blocking::Client;
use serde::Deserialize;
use std::cmp::Ordering;

/// Extract ordered HWID search queries for a third-party device:
/// 1. Specific HWID without REV (e.g. PCI\VEN_10EC&DEV_8922&SUBSYS_...)
/// 2. Base Vendor+Device ID (e.g. PCI\VEN_10EC&DEV_8922, USB\VID_0BDA&PID_B85B, HDAUDIO\FUNC_01&VEN_10EC&DEV_0897)
/// This dramatically improves third-party hardware matching over exact-only lookup.
pub fn build_fallback_hwid_queries(hwids: &[String]) -> Vec<String> {
    let mut queries = Vec::new();
    let pci_base_re = Regex::new(r"(?i)^(PCI\\VEN_[0-9A-F]{4}&DEV_[0-9A-F]{4})").unwrap();
    let usb_base_re = Regex::new(r"(?i)^(USB\\VID_[0-9A-F]{4}&PID_[0-9A-F]{4})").unwrap();
    let hid_base_re = Regex::new(r"(?i)^(HID\\VID_[0-9A-F]{4}&PID_[0-9A-F]{4})").unwrap();
    let hda_base_re =
        Regex::new(r"(?i)^(HDAUDIO\\FUNC_[0-9A-F]{2}&VEN_[0-9A-F]{4}&DEV_[0-9A-F]{4})").unwrap();
    let bth_base_re = Regex::new(r"(?i)^(BTHENUM\\\{[0-9A-F\-]+\}|BTH\\MS_BTH[A-Z0-9_]+)").unwrap();

    // Pass 1: Specific HWID (up to SUBSYS, strip &REV_xx)
    for h in hwids {
        let u = h.trim().to_ascii_uppercase();
        if u.starts_with("PCI\\VEN_")
            || u.starts_with("USB\\VID_")
            || u.starts_with("HID\\VID_")
            || u.starts_with("HDAUDIO\\")
            || (u.starts_with("SCSI\\") && u.len() >= 29)
        {
            let cleaned = strip_rev_suffix(&u);
            if !cleaned.is_empty() && !queries.contains(&cleaned) {
                queries.push(cleaned);
                break;
            }
        }
    }

    // Pass 2: Base VEN_&DEV_ / VID_&PID_ (matches official vendor generic packages)
    // NOTE: Do NOT strip SUBSYS for HDAUDIO\ devices (e.g. Realtek UAD) because their INF files
    // strictly bind to OEM SUBSYS IDs; cross-OEM packages cannot be applied by pnputil.
    for h in hwids {
        let u = h.trim().to_ascii_uppercase();
        if u.starts_with("HDAUDIO\\") {
            continue;
        }
        for re in [&pci_base_re, &usb_base_re, &hid_base_re, &hda_base_re, &bth_base_re] {
            if let Some(cap) = re.captures(&u).and_then(|c| c.get(1)) {
                let base = cap.as_str().to_string();
                if !queries.contains(&base) {
                    queries.push(base);
                }
            }
        }
    }

    // Pass 3: ACPI / HID / other vendor hardware IDs if nothing extracted yet
    if queries.is_empty() {
        for h in hwids {
            let u = h.trim().to_ascii_uppercase();
            if (u.starts_with("ACPI\\VEN_")
                || u.starts_with("HID\\VID_")
                || u.starts_with("SCSI\\")
                || u.starts_with("NVME\\"))
                && u.len() <= 60
            {
                let cleaned = strip_rev_suffix(&u);
                if !queries.contains(&cleaned) {
                    queries.push(cleaned);
                    break;
                }
            }
        }
    }

    queries.truncate(2);
    queries
}

fn strip_rev_suffix(hwid: &str) -> String {
    if let Some(pos) = hwid.find("&REV_") {
        hwid[..pos].to_string()
    } else {
        hwid.to_string()
    }
}

/// Query third-party vendor official APIs directly (currently NVIDIA Official AjaxDriverService).
pub fn query_vendor_official_update(
    client: &Client,
    drv: &DriverInfo,
    whql_only: bool,
) -> Option<DriverUpdateCandidate> {
    let is_nvidia_gpu = drv.device_class.eq_ignore_ascii_case("Display")
        && (drv.provider.to_ascii_uppercase().contains("NVIDIA")
            || drv
                .hardware_ids
                .iter()
                .any(|h| h.to_ascii_uppercase().contains("VEN_10DE")));

    if is_nvidia_gpu {
        return query_nvidia_official_driver(client, drv, whql_only);
    }

    if is_amd_gpu(drv) {
        return query_amd_official_driver(client, drv, whql_only);
    }

    None
}

#[derive(Deserialize)]
struct NvidiaAjaxResp {
    #[serde(rename = "IDS")]
    ids: Option<Vec<NvidiaDriverEntry>>,
}

#[derive(Deserialize)]
struct NvidiaDriverEntry {
    #[serde(rename = "downloadInfo")]
    download_info: Option<NvidiaDownloadInfo>,
}

#[derive(Deserialize)]
struct NvidiaDownloadInfo {
    #[serde(rename = "Version")]
    version: Option<String>,
    #[serde(rename = "ReleaseDateTime")]
    release_date: Option<String>,
    #[serde(rename = "DownloadURL")]
    download_url: Option<String>,
    #[serde(rename = "DownloadURLFileSize")]
    file_size: Option<String>,
    #[serde(rename = "Name")]
    name: Option<String>,
}

/// Query NVIDIA's official driver service for the latest DCH driver (Windows 10/11 64-bit),
/// selecting the matching product family (GeForce Game Ready vs RTX/Quadro Workstation vs Data Center).
fn query_nvidia_official_driver(
    client: &Client,
    drv: &DriverInfo,
    whql_only: bool,
) -> Option<DriverUpdateCandidate> {
    let name_low = drv.device_name.to_ascii_lowercase();
    let (psid, pfid) = if name_low.contains("quadro")
        || name_low.contains("rtx a")
        || name_low.contains("rtx pro")
        || name_low.contains("ada generation")
        || name_low.contains("nvs")
    {
        // NVIDIA RTX / Quadro Workstation (Desktop & Notebook unified DCH)
        (130, 1016)
    } else if name_low.contains("tesla")
        || name_low.contains("a100")
        || name_low.contains("h100")
        || name_low.contains("l40")
    {
        // NVIDIA Data Center / Tesla
        (127, 996)
    } else {
        // NVIDIA GeForce Game Ready (Desktop & Notebook unified DCH)
        (131, 1067)
    };

    // isWHQL=1 limits results to WHQL builds; isWHQL=0 lifts that limit. beta stays 0 because beta=1 returns an empty list.
    let (beta_flag, whql_flag) = if whql_only { (0, 1) } else { (0, 0) };
    let url = format!(
        "https://gfwsl.geforce.com/services_toolkit/services/com/nvidia/services/AjaxDriverService.php?func=DriverManualLookup&psid={psid}&pfid={pfid}&osID=135&languageCode=1041&beta={beta_flag}&isWHQL={whql_flag}&dltype=-1&dch=1&upCRD=0&qnf=0&sort1=0&numberOfResults=1"
    );
    let resp = client.get(&url).send().ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let parsed: NvidiaAjaxResp = resp.json().ok()?;
    let info = parsed
        .ids?
        .into_iter()
        .next()?
        .download_info?;

    let nv_ver = info.version?.trim().to_string(); // e.g. "621.40"
    let dl_url = info.download_url?.trim().to_string();
    if nv_ver.is_empty() || dl_url.is_empty() {
        return None;
    }

    // Convert Windows NVIDIA driver version (e.g. "32.0.15.6636") to NVIDIA short version ("566.36") for accurate comparison
    let installed_nv_short = windows_ver_to_nvidia_short(&drv.driver_version);
    if compare_versions(&nv_ver, &installed_nv_short) != Ordering::Greater {
        return None;
    }

    let date_raw = info.release_date.unwrap_or_default();
    let date_norm = normalize_driver_date(date_raw.split_whitespace().next().unwrap_or(&date_raw));
    let clean_title = info
        .name
        .map(|n| n.replace("%20", " "))
        .unwrap_or_else(|| format!("NVIDIA GeForce Game Ready Driver {nv_ver}"));

    Some(DriverUpdateCandidate {
        title: clean_title,
        version: nv_ver,
        date: date_norm,
        size_str: info.file_size.unwrap_or_else(|| "約 700 MB".to_string()),
        update_id: format!("nvidia-whql-{}", drv.device_id),
        source: UpdateSource::VendorOfficial("NVIDIA".to_string()),
        download_urls: vec![dl_url],
        whql_signed: whql_only,
    })
}

/// Convert Windows DCH version (e.g. "32.0.15.6636") -> NVIDIA short version ("566.36").
fn windows_ver_to_nvidia_short(win_ver: &str) -> String {
    let parts: Vec<&str> = win_ver.split('.').collect();
    if parts.len() == 4 {
        let p2 = parts[2];
        let p3 = parts[3];
        if let (Some(last_digit), true) = (p2.chars().last(), p3.len() == 4) {
            return format!("{}{}.{}", last_digit, &p3[0..2], &p3[2..4]);
        }
    }
    win_ver.to_string()
}

fn is_amd_gpu(drv: &DriverInfo) -> bool {
    if !drv.device_class.eq_ignore_ascii_case("Display") {
        return false;
    }
    let prov = drv.provider.to_ascii_uppercase();
    prov.contains("AMD")
        || prov.contains("ADVANCED MICRO DEVICES")
        || drv
            .hardware_ids
            .iter()
            .any(|h| h.to_ascii_uppercase().contains("VEN_1002"))
}

/// Legacy GCN/RDNA1-era discrete cards (RX 400/500, R7/R9, Vega, FirePro, Radeon PRO WX)
/// use a separate driver branch and are not covered by the main Adrenalin release notes.
fn is_legacy_amd_gpu_name(device_name: &str) -> bool {
    let n = device_name.to_ascii_uppercase().replace("(TM)", " ");
    if n.contains("VEGA") || n.contains("FIREPRO") || n.contains("RADEON PRO WX") {
        return true;
    }
    let legacy_rx = Regex::new(r"\bRX\s*[45]\d{2}\b").unwrap();
    let legacy_r = Regex::new(r"\bRADEON\b.*\bR[579]\b").unwrap();
    legacy_rx.is_match(&n) || legacy_r.is_match(&n)
}

struct AmdLatestRelease {
    release: String,
    date: String,
    driver_versions: Vec<String>,
    download_url: Option<String>,
    whql: bool,
}

fn fetch_text(client: &Client, url: &str) -> Option<String> {
    let resp = client.get(url).send().ok()?;
    if !resp.status().is_success() {
        return None;
    }
    resp.text().ok()
}

fn parse_amd_latest(drivers_html: &str, notes_html: &str) -> Option<AmdLatestRelease> {
    let file_re = Regex::new(
        r"amd-software-adrenalin-edition-(\d+(?:\.\d+)+)-minimalsetup-(\d{2})(\d{2})(\d{2})_web\.exe",
    )
    .ok()?;
    let caps = file_re.captures(drivers_html)?;
    let release = caps.get(1)?.as_str().to_string();
    let date = format!("20{}/{}/{}", &caps[2], &caps[3], &caps[4]);

    let ver_re = Regex::new(r"Windows Driver Store Version ([0-9]+(?:\.[0-9]+){3})").ok()?;
    let mut driver_versions: Vec<String> = Vec::new();
    for c in ver_re.captures_iter(notes_html) {
        if let Some(m) = c.get(1) {
            let v = m.as_str().to_string();
            if !driver_versions.contains(&v) {
                driver_versions.push(v);
            }
        }
    }
    if driver_versions.is_empty() {
        return None;
    }

    let dl_re = Regex::new(r#"https://drivers\.amd\.com/[^"'<>\s]+\.exe"#).ok()?;
    let download_url = dl_re.find(notes_html).map(|m| m.as_str().to_string());
    let whql = !notes_html.contains("Optional Driver");
    Some(AmdLatestRelease {
        release,
        date,
        driver_versions,
        download_url,
        whql,
    })
}

fn fetch_amd_latest_release(client: &Client) -> Option<AmdLatestRelease> {
    let drivers_html = fetch_text(client, "https://www.amd.com/en/support/download/drivers.html")?;
    let file_re = Regex::new(
        r"amd-software-adrenalin-edition-(\d+(?:\.\d+)+)-minimalsetup-(\d{2})(\d{2})(\d{2})_web\.exe",
    )
    .ok()?;
    let caps = file_re.captures(&drivers_html)?;
    let release = caps.get(1)?.as_str().to_string();
    let notes_url = format!(
        "https://www.amd.com/en/resources/support-articles/release-notes/RN-RAD-WIN-{}.html",
        release.replace('.', "-")
    );
    let notes_html = fetch_text(client, &notes_url)?;
    parse_amd_latest(&drivers_html, &notes_html)
}

/// Pick the driver-store version from the latest Adrenalin package that is newer than the
/// installed driver. The package ships multiple branches (e.g. 26.11.2 contains both
/// 32.0.32029.2010 and 32.0.21045.29003); an installed version that equals any shipped
/// version is already current for its branch, and otherwise the lowest strictly-newer
/// version is chosen so a device stays on its own branch.
fn select_amd_candidate_version(installed: &str, versions: &[String]) -> Option<String> {
    if versions
        .iter()
        .any(|v| compare_versions(v, installed) == Ordering::Equal)
    {
        return None;
    }
    let mut target: Option<&String> = None;
    for v in versions {
        if compare_versions(v, installed) != Ordering::Greater {
            continue;
        }
        target = match target {
            None => Some(v),
            Some(prev) => {
                if compare_versions(v, prev) == Ordering::Less {
                    Some(v)
                } else {
                    Some(prev)
                }
            }
        };
    }
    target.cloned()
}

fn query_amd_official_driver(
    client: &Client,
    drv: &DriverInfo,
    whql_only: bool,
) -> Option<DriverUpdateCandidate> {
    if is_legacy_amd_gpu_name(&drv.device_name) {
        return None;
    }
    let installed = drv.driver_version.trim();
    if installed.is_empty() {
        return None;
    }
    let latest = fetch_amd_latest_release(client)?;
    if whql_only && !latest.whql {
        return None;
    }
    let target_ver = select_amd_candidate_version(installed, &latest.driver_versions)?;
    Some(DriverUpdateCandidate {
        title: format!("AMD Software: Adrenalin Edition {}", latest.release),
        version: target_ver,
        date: latest.date,
        size_str: "—".to_string(),
        update_id: format!("amd-adrenalin-{}-{}", latest.release, drv.device_id),
        source: UpdateSource::VendorOfficial("AMD".to_string()),
        download_urls: latest.download_url.into_iter().collect(),
        whql_signed: latest.whql,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn latest_versions() -> Vec<String> {
        vec!["32.0.32029.2010".to_string(), "32.0.21045.29003".to_string()]
    }

    #[test]
    fn amd_installed_matching_latest_branch_is_current() {
        let versions = latest_versions();
        assert_eq!(select_amd_candidate_version("32.0.21045.29003", &versions), None);
        assert_eq!(select_amd_candidate_version("32.0.32029.2010", &versions), None);
    }

    #[test]
    fn amd_older_version_selects_same_branch_target() {
        let versions = latest_versions();
        assert_eq!(
            select_amd_candidate_version("32.0.21045.26001", &versions).as_deref(),
            Some("32.0.21045.29003")
        );
        assert_eq!(
            select_amd_candidate_version("32.0.21044.64", &versions).as_deref(),
            Some("32.0.21045.29003")
        );
        assert_eq!(
            select_amd_candidate_version("32.0.32015.16001", &versions).as_deref(),
            Some("32.0.32029.2010")
        );
    }

    #[test]
    fn amd_parse_latest_reads_release_date_versions_and_url() {
        let drivers_html = r#"<a href="https://drivers.amd.com/drivers/installer/26.20/whql/amd-software-adrenalin-edition-26.11.2-minimalsetup-261118_web.exe">x</a>"#;
        let notes_html = r#"AMD Software: Adrenalin Edition 26.11.2 Driver Version 26.20.29.02 for Windows 10 and Windows 11 (Windows Driver Store Version 32.0.32029.2010). AMD Software: Adrenalin Edition 26.11.2 Driver Version 25.10.45.29 for Windows 10 and Windows 11 (Windows Driver Store Version 32.0.21045.29003). <a href="https://drivers.amd.com/drivers/whql-amd-software-adrenalin-edition-26.11.2-win11-c.exe">"#;
        let latest = parse_amd_latest(drivers_html, notes_html).unwrap();
        assert_eq!(latest.release, "26.11.2");
        assert_eq!(latest.date, "2026/11/18");
        assert_eq!(latest.driver_versions, latest_versions());
        assert_eq!(
            latest.download_url.as_deref(),
            Some("https://drivers.amd.com/drivers/whql-amd-software-adrenalin-edition-26.11.2-win11-c.exe")
        );
        assert!(latest.whql);
    }

    #[test]
    fn amd_legacy_names_are_excluded() {
        assert!(is_legacy_amd_gpu_name("AMD Radeon RX 580 Series"));
        assert!(is_legacy_amd_gpu_name("AMD Radeon(TM) Vega 8 Graphics"));
        assert!(!is_legacy_amd_gpu_name("AMD Radeon(TM) Graphics"));
        assert!(!is_legacy_amd_gpu_name("AMD Radeon RX 7900 XTX"));
        assert!(!is_legacy_amd_gpu_name("AMD Radeon RX 5700 XT"));
    }
}
