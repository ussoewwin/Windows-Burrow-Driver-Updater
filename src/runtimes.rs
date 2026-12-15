use crate::i18n::{t, Lang};
use crate::models::{GameRuntime, RuntimeStatus};
use crate::utils::run_hidden_command;
use winreg::enums::*;
use winreg::RegKey;

struct RuntimeDef {
    id: &'static str,
    name: &'static str,
    winget_id: &'static str,
    category_key: &'static str,
    match_keywords: &'static [&'static str],
    description_key: &'static str,
}

const RUNTIME_CATALOG: &[RuntimeDef] = &[
    RuntimeDef {
        id: "vcredist_x64",
        name: "Microsoft Visual C++ 2015-2022 Redistributable (x64)",
        winget_id: "Microsoft.VCRedist.2015+.x64",
        category_key: "RtCatCpp",
        match_keywords: &["visual c++ 2015", "visual c++ 2022", "x64"],
        description_key: "RtDescVcRedistX64",
    },
    RuntimeDef {
        id: "vcredist_x86",
        name: "Microsoft Visual C++ 2015-2022 Redistributable (x86)",
        winget_id: "Microsoft.VCRedist.2015+.x86",
        category_key: "RtCatCpp",
        match_keywords: &["visual c++ 2015", "visual c++ 2022", "x86"],
        description_key: "RtDescVcRedistX86",
    },
    RuntimeDef {
        id: "directx",
        name: "Microsoft DirectX End-User Runtime",
        winget_id: "Microsoft.DirectX",
        category_key: "RtCatGraphics",
        match_keywords: &["directx"],
        description_key: "RtDescDirectx",
    },
    RuntimeDef {
        id: "dotnet8_desktop",
        name: "Microsoft .NET 8 Desktop Runtime (x64)",
        winget_id: "Microsoft.DotNet.DesktopRuntime.8",
        category_key: "RtCatDotnet",
        match_keywords: &[".net windows desktop runtime - 8", ".net desktop runtime 8"],
        description_key: "RtDescDotnet8",
    },
    RuntimeDef {
        id: "dotnet9_desktop",
        name: "Microsoft .NET 9 Desktop Runtime (x64)",
        winget_id: "Microsoft.DotNet.DesktopRuntime.9",
        category_key: "RtCatDotnet",
        match_keywords: &[".net windows desktop runtime - 9", ".net desktop runtime 9"],
        description_key: "RtDescDotnet9",
    },
    RuntimeDef {
        id: "vcredist_2013_x64",
        name: "Microsoft Visual C++ 2013 Redistributable (x64)",
        winget_id: "Microsoft.VCRedist.2013.x64",
        category_key: "RtCatCpp",
        match_keywords: &["visual c++ 2013", "x64"],
        description_key: "RtDescVcRedist2013X64",
    },
    RuntimeDef {
        id: "vcredist_2013_x86",
        name: "Microsoft Visual C++ 2013 Redistributable (x86)",
        winget_id: "Microsoft.VCRedist.2013.x86",
        category_key: "RtCatCpp",
        match_keywords: &["visual c++ 2013", "x86"],
        description_key: "RtDescVcRedist2013X86",
    },
    RuntimeDef {
        id: "jdk_25",
        name: "Java Development Kit 25 (64-bit)",
        winget_id: "Oracle.JDK.25",
        category_key: "RtCatJava",
        match_keywords: &["jdk 25", "development kit 25", "java 25", "temurin 25", "openjdk 25"],
        description_key: "RtDescJdk25",
    },
    RuntimeDef {
        id: "jdk_21",
        name: "Java Development Kit 21 LTS (Temurin)",
        winget_id: "EclipseAdoptium.Temurin.21.JDK",
        category_key: "RtCatJava",
        match_keywords: &["jdk 21", "temurin 21", "openjdk 21"],
        description_key: "RtDescJdk21",
    },
    RuntimeDef {
        id: "vulkan",
        name: "Vulkan Runtime Libraries",
        winget_id: "KhronosGroup.VulkanSDK",
        category_key: "RtCatGraphics",
        match_keywords: &["vulkan run time", "vulkan runtime", "vulkan sdk"],
        description_key: "RtDescVulkan",
    },
    RuntimeDef {
        id: "openal",
        name: "OpenAL Audio Runtime",
        winget_id: "CreativeTechnology.OpenAL",
        category_key: "RtCatAudio",
        match_keywords: &["openal"],
        description_key: "RtDescOpenal",
    },
    RuntimeDef {
        id: "physx",
        name: "NVIDIA PhysX System Software",
        winget_id: "Nvidia.PhysX",
        category_key: "RtCatPhysics",
        match_keywords: &["physx"],
        description_key: "RtDescPhysx",
    },
];

/// Scan installed game runtimes via Windows Registry + winget upgrade check.
pub fn scan_game_runtimes(lang: Lang) -> Vec<GameRuntime> {
    let installed_apps = read_installed_programs_from_registry();
    let winget_upgrades = query_winget_upgrades();

    RUNTIME_CATALOG
        .iter()
        .map(|def| {
            let found = find_matching_installed(&installed_apps, def.id, def.match_keywords);
            let upgrade_ver = winget_upgrades
                .iter()
                .find(|(id, _)| id.eq_ignore_ascii_case(def.winget_id))
                .map(|(_, ver)| ver.clone());

            let (installed_version, status, latest_hint) = match (found, upgrade_ver) {
                (Some(ver), Some(avail)) => (
                    Some(ver),
                    RuntimeStatus::UpdateAvailable,
                    avail,
                ),
                (Some(ver), None) => (
                    Some(ver.clone()),
                    RuntimeStatus::Installed,
                    ver,
                ),
                (None, _) => (
                    None,
                    RuntimeStatus::NotInstalled,
                    "未インストール".to_string(),
                ),
            };

            GameRuntime {
                id: def.id.to_string(),
                name: def.name.to_string(),
                winget_id: def.winget_id.to_string(),
                category: t(lang, def.category_key).to_string(),
                installed_version,
                latest_hint,
                status,
                description: t(lang, def.description_key).to_string(),
            }
        })
        .collect()
}

/// Install or upgrade a game runtime via winget silently (ad-free, official source).
pub fn install_or_update_runtime(winget_id: &str) -> Result<String, String> {
    let (ok, stdout, stderr) = run_hidden_command(
        "winget.exe",
        &[
            "install",
            "--id",
            winget_id,
            "--exact",
            "--silent",
            "--accept-package-agreements",
            "--accept-source-agreements",
            "--disable-interactivity",
        ],
    )?;

    if ok || stdout.contains("既にインストールされています") || stdout.contains("already installed") || stdout.contains("No applicable upgrade") {
        Ok("インストール / 更新が完了しました".to_string())
    } else {
        // Try upgrade explicitly if install returned non-zero
        let (ok2, stdout2, stderr2) = run_hidden_command(
            "winget.exe",
            &[
                "upgrade",
                "--id",
                winget_id,
                "--exact",
                "--silent",
                "--accept-package-agreements",
                "--accept-source-agreements",
                "--disable-interactivity",
            ],
        )?;
        if ok2 || stdout2.contains("No available upgrade") || stdout2.contains("利用可能なアップグレードが見つかりません") {
            Ok("最新バージョンです".to_string())
        } else {
            Err(format!("winget 更新エラー: {} {}", stderr.trim(), stderr2.trim()))
        }
    }
}

fn read_installed_programs_from_registry() -> Vec<(String, String)> {
    let mut apps = Vec::new();
    let paths = [
        (HKEY_LOCAL_MACHINE, r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall"),
        (HKEY_LOCAL_MACHINE, r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall"),
        (HKEY_CURRENT_USER, r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall"),
    ];

    for (root, subkey) in paths {
        let hklm = RegKey::predef(root);
        if let Ok(key) = hklm.open_subkey(subkey) {
            for name in key.enum_keys().flatten() {
                if let Ok(app_key) = key.open_subkey(&name) {
                    let display_name: String = app_key.get_value("DisplayName").unwrap_or_default();
                    let display_ver: String = app_key.get_value("DisplayVersion").unwrap_or_default();
                    if !display_name.is_empty() {
                        apps.push((display_name, display_ver));
                    }
                }
            }
        }
    }
    apps
}

fn find_matching_installed(apps: &[(String, String)], id: &str, keywords: &[&str]) -> Option<String> {
    if id == "directx" {
        // DirectX End-User Runtime check via System32\d3dx9_43.dll
        if std::path::Path::new(r"C:\Windows\System32\d3dx9_43.dll").exists() {
            return Some("9.29.1974".to_string());
        }
    }

    for (name, ver) in apps {
        let lower = name.to_lowercase();
        let matched = match id {
            "vcredist_x64" => lower.contains("visual c++") && (lower.contains("2015") || lower.contains("2022")) && lower.contains("x64"),
            "vcredist_x86" => lower.contains("visual c++") && (lower.contains("2015") || lower.contains("2022")) && lower.contains("x86"),
            // Oracle: "Java(TM) SE Development Kit 25.0.1 (64-bit)", Temurin: "Eclipse Temurin JDK with Hotspot 21.0.5+11 (x64)"
            // → match on "JDK / Development Kit" (never JRE) plus the major version from DisplayVersion or the name.
            "jdk_21" | "jdk_25" => {
                let major = if id == "jdk_25" { "25" } else { "21" };
                let is_jdk = (lower.contains("jdk") || lower.contains("development kit"))
                    && !lower.contains("jre");
                let ver_major = ver.split('.').next().unwrap_or("");
                let name_has_major = lower.contains(&format!(" {major}."))
                    || lower.contains(&format!(" {major} "))
                    || lower.ends_with(&format!(" {major}"));
                is_jdk && (ver_major == major || name_has_major)
            }
            _ => keywords.iter().any(|k| lower.contains(k)),
        };
        if matched {
            return Some(if ver.is_empty() {
                "インストール済み".to_string()
            } else {
                ver.clone()
            });
        }
    }
    None
}

fn query_winget_upgrades() -> Vec<(String, String)> {
    let mut upgrades = Vec::new();
    let Ok((ok, stdout, _)) = run_hidden_command(
        "winget.exe",
        &["upgrade", "--accept-source-agreements", "--disable-interactivity"],
    ) else {
        return upgrades;
    };
    if !ok && stdout.is_empty() {
        return upgrades;
    }

    for line in stdout.lines() {
        for def in RUNTIME_CATALOG {
            if line.contains(def.winget_id) {
                let parts: Vec<&str> = line.split_whitespace().collect();
                if let Some(pos) = parts.iter().position(|p| *p == def.winget_id) {
                    // Format: Name | Id | Version | Available | Source
                    if let Some(avail) = parts.get(pos + 2) {
                        upgrades.push((def.winget_id.to_string(), (*avail).to_string()));
                    }
                }
            }
        }
    }
    upgrades
}
