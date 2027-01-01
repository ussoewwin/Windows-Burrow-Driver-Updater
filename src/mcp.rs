use crate::backup;
use crate::catalog;
use crate::driver_scanner;
use crate::i18n;
use crate::installer;
use crate::models::{
    AppConfig, DriverInfo, DriverStatus, GameRuntime, HistoryAction, UpdateHistoryEntry,
};
use crate::runtimes;
use crate::tools;
use crate::utils;
use serde_json::{json, Value};
use std::fs;
use std::io::{self, BufRead, BufWriter, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::Arc;

const SERVER_NAME: &str = "burrow-driver-updater";
const DEFAULT_PROTOCOL_VERSION: &str = "2025-06-18";
const SUPPORTED_PROTOCOLS: [&str; 3] = ["2024-11-05", "2025-03-26", "2025-06-18"];

fn ensure_windows_env() {
    #[cfg(windows)]
    {
        // The Windows Update Agent (UUS) resolves its state directory from
        // %ProgramData%. If a parent host strips that variable, WUA creates a
        // literal "%ProgramData%\..." folder in the current directory instead.
        if std::env::var_os("ProgramData").is_none() {
            let drive = std::env::var("SystemDrive").unwrap_or_else(|_| "C:".to_string());
            std::env::set_var("ProgramData", format!(r"{drive}\ProgramData"));
        }
    }
}

/// Run the BurrowDriverUpdater MCP server over stdio (newline-delimited JSON-RPC 2.0).
pub fn run() -> i32 {
    ensure_windows_env();
    let stdin = io::stdin();
    let stdout = io::stdout();
    let mut out = BufWriter::new(stdout.lock());
    let reader = stdin.lock();

    for line in reader.lines() {
        let line = match line {
            Ok(line) => line,
            Err(_) => break,
        };
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let msg: Value = match serde_json::from_str(trimmed) {
            Ok(v) => v,
            Err(err) => {
                let resp = json!({
                    "jsonrpc": "2.0",
                    "id": Value::Null,
                    "error": {"code": -32700, "message": format!("Parse error: {err}")}
                });
                let _ = write_message(&mut out, &resp);
                continue;
            }
        };
        if let Some(resp) = handle_message(&msg) {
            if write_message(&mut out, &resp).is_err() {
                break;
            }
        }
    }
    0
}

fn write_message<W: Write>(out: &mut W, msg: &Value) -> io::Result<()> {
    serde_json::to_writer(&mut *out, msg)?;
    out.write_all(b"\n")?;
    out.flush()
}

/// Run a single elevated tool invocation on behalf of the non-elevated MCP server.
/// Args: <request.json> <response.json>
pub fn run_elevated_helper(args: &[String]) -> i32 {
    ensure_windows_env();
    if args.len() < 2 {
        return 2;
    }
    let req_path = &args[0];
    let resp_path = &args[1];
    let result = (|| -> Result<Value, String> {
        let text = fs::read_to_string(req_path)
            .map_err(|e| format!("Failed to read elevated helper request: {e}"))?;
        let req: Value = serde_json::from_str(&text)
            .map_err(|e| format!("Invalid elevated helper request JSON: {e}"))?;
        let tool = req
            .get("tool")
            .and_then(|v| v.as_str())
            .ok_or_else(|| "Missing tool name in elevated helper request".to_string())?;
        let arguments = req
            .get("arguments")
            .cloned()
            .unwrap_or_else(|| json!({}));
        validate_tool_arguments(tool, &arguments)?;
        dispatch_tool(tool, &arguments)
    })();

    let response = match result {
        Ok(value) => json!({"ok": true, "value": value}),
        Err(error) => json!({"ok": false, "error": error}),
    };
    match serde_json::to_string(&response) {
        Ok(text) => {
            if fs::write(resp_path, text).is_err() {
                return 1;
            }
            0
        }
        Err(_) => 1,
    }
}

fn handle_message(msg: &Value) -> Option<Value> {
    if let Some(items) = msg.as_array() {
        if items.is_empty() {
            return Some(json!({
                "jsonrpc": "2.0",
                "id": Value::Null,
                "error": {"code": -32600, "message": "Invalid Request: empty batch"}
            }));
        }
        let responses: Vec<Value> = items.iter().filter_map(handle_single).collect();
        if responses.is_empty() {
            None
        } else {
            Some(Value::Array(responses))
        }
    } else {
        handle_single(msg)
    }
}

fn handle_single(msg: &Value) -> Option<Value> {
    if !msg.is_object() || msg.get("jsonrpc").and_then(|v| v.as_str()) != Some("2.0") {
        return Some(json!({
            "jsonrpc": "2.0",
            "id": Value::Null,
            "error": {"code": -32600, "message": "Invalid Request"}
        }));
    }
    let id = msg.get("id").cloned();
    let method = msg.get("method").and_then(|v| v.as_str()).unwrap_or("");
    let params = msg.get("params").cloned().unwrap_or(Value::Null);

    if method.starts_with("notifications/") {
        return None;
    }

    let response: Result<Value, (i64, String)> = match method {
        "initialize" => Ok(initialize_result(&params)),
        "ping" => Ok(json!({})),
        "tools/list" => Ok(json!({"tools": tool_definitions()})),
        "tools/call" => {
            let name = params.get("name").and_then(|v| v.as_str()).unwrap_or("");
            let arguments = match params.get("arguments") {
                None | Some(Value::Null) => json!({}),
                Some(v) => v.clone(),
            };
            if !is_known_tool(name) {
                Err((-32602, format!("Unknown tool: {name}")))
            } else {
                match call_tool_entry(name, &arguments) {
                    Ok(value) => {
                        let text = serde_json::to_string_pretty(&value)
                            .unwrap_or_else(|_| value.to_string());
                        Ok(json!({
                            "content": [{"type": "text", "text": text}],
                            "isError": false
                        }))
                    }
                    Err(err) => Ok(json!({
                        "content": [{"type": "text", "text": err}],
                        "isError": true
                    })),
                }
            }
        }
        "resources/list" => Ok(json!({"resources": []})),
        "resources/templates/list" => Ok(json!({"resourceTemplates": []})),
        "prompts/list" => Ok(json!({"prompts": []})),
        "logging/setLevel" => Ok(json!({})),
        _ => Err((-32601, format!("Method not found: {method}"))),
    };

    let id = id?;
    Some(match response {
        Ok(result) => json!({"jsonrpc": "2.0", "id": id, "result": result}),
        Err((code, message)) => json!({
            "jsonrpc": "2.0",
            "id": id,
            "error": {"code": code, "message": message}
        }),
    })
}

fn initialize_result(params: &Value) -> Value {
    let requested = params
        .get("protocolVersion")
        .and_then(|v| v.as_str())
        .unwrap_or(DEFAULT_PROTOCOL_VERSION);
    let protocol = if SUPPORTED_PROTOCOLS.contains(&requested) {
        requested
    } else {
        DEFAULT_PROTOCOL_VERSION
    };
    json!({
        "protocolVersion": protocol,
        "capabilities": {"tools": {"listChanged": false}},
        "serverInfo": {
            "name": SERVER_NAME,
            "title": "BurrowDriverUpdater",
            "version": env!("CARGO_PKG_VERSION")
        },
        "instructions": "BurrowDriverUpdater MCP server. Inspect status/config with get_status (includes ignored IDs), hardware with get_system_summary / scan_drivers / get_driver_details, updates with check_driver_updates (sources: Windows Update, vendor official NVIDIA/AMD GPU plus the AMD Chipset Software package via device_id AMD\\CHIPSET_SOFTWARE\\PACKAGE, and Microsoft Update Catalog including non-AMD chipset System PCI controllers by HWID). Manage ignores with set_driver_ignored and set_ghost_device_ignored. Ghost maintenance: list_ghost_devices (shows active_count and per-device ignored flags), remove_ghost_device, remove_all_ghost_devices (non-ignored only). Diagnostics and repair tools cover error devices, audio, network, display, missing DLLs and HVCI. Backups/restore points and rollback/uninstall are available; uninstall/rollback/backup operations respect INF rules and skip the AMD package row. Offline workflow: export_offline_profile -> download_offline_packages (checks Catalog and vendor official sources, downloads CABs/packages only, does not install) -> install_offline_packages (elevated). Runtimes are listed with list_runtimes and installed with install_runtime via winget. install_driver_update, install_runtime, rollback_driver and uninstall_driver record entries to update_history.json (get_update_history) like the GUI. Read-only tools and config-only/download-only tools work without elevation; operations that change drivers, services, restore points or packages require administrator privileges and run through a UAC-approved --mcp-elevated helper when the server is not elevated."
    })
}

// ---------------------------------------------------------------------------
// Tool definitions
// ---------------------------------------------------------------------------

fn schema(props: Value, required: &[&str]) -> Value {
    let mut v = json!({
        "type": "object",
        "properties": props,
        "additionalProperties": false
    });
    if !required.is_empty() {
        v["required"] = json!(required);
    }
    v
}

fn empty_schema() -> Value {
    schema(json!({}), &[])
}

fn tool_def(
    name: &str,
    description: &str,
    input_schema: Value,
    read_only: bool,
    destructive: bool,
) -> Value {
    json!({
        "name": name,
        "description": description,
        "inputSchema": input_schema,
        "annotations": {
            "readOnlyHint": read_only,
            "destructiveHint": destructive,
            "idempotentHint": read_only,
            "openWorldHint": true
        }
    })
}

fn tool_definitions() -> Vec<Value> {
    vec![
        tool_def(
            "get_status",
            "Get BurrowDriverUpdater status: version, administrator elevation state, config file path and current settings (language, WHQL-only, update sources, backup/download directories, ignored counts).",
            empty_schema(),
            true,
            false,
        ),
        tool_def(
            "get_system_summary",
            "Collect a hardware/OS summary: OS name and version, CPU and core count, RAM total/used, GPUs, motherboard, BIOS, disks and network adapters.",
            empty_schema(),
            true,
            false,
        ),
        tool_def(
            "scan_drivers",
            "Enumerate installed PnP device drivers (SetupAPI native scan) plus the AMD Chipset Software package row (device_class Chipset, device_id AMD\\CHIPSET_SOFTWARE\\PACKAGE). Returns installed version, date, provider, INF, device id, hardware ids, signature state and problem code. Optional filters reduce the result size.",
            schema(
                json!({
                    "class_filter": {"type": "string", "description": "Case-insensitive substring match on device class (e.g. Display, Net, MEDIA)."},
                    "name_filter": {"type": "string", "description": "Case-insensitive substring match on device name, provider or device id."},
                    "signed_only": {"type": "boolean", "description": "Only return devices whose driver signature is valid."}
                }),
                &[],
            ),
            true,
            false,
        ),
        tool_def(
            "check_driver_updates",
            "Check for driver updates using Windows Update Agent, vendor official APIs (NVIDIA GPU, AMD GPU, AMD Chipset Software package) and Microsoft Update Catalog (including non-AMD chipset System PCI controllers matched by HWID). Can be slow because the catalog is searched per device. Returns update candidates with source and download URLs. Provide device_id to check only one device (use AMD\\CHIPSET_SOFTWARE\\PACKAGE for the AMD Chipset Software package).",
            schema(
                json!({
                    "device_id": {"type": "string", "description": "Check only this device id (as returned by scan_drivers)."},
                    "include_up_to_date": {"type": "boolean", "description": "Also return drivers without an update (default false)."},
                    "whql_only": {"type": "boolean", "description": "Override the whql_only setting for this check."},
                    "use_windows_update": {"type": "boolean", "description": "Override use_windows_update for this check."},
                    "use_ms_catalog": {"type": "boolean", "description": "Override use_ms_catalog for this check."},
                    "use_vendor_official": {"type": "boolean", "description": "Override use_vendor_official for this check."}
                }),
                &[],
            ),
            true,
            false,
        ),
        tool_def(
            "get_driver_details",
            "Return the full record of one installed device driver by device_id (also accepts the AMD Chipset Software package id AMD\\CHIPSET_SOFTWARE\\PACKAGE); hardware scan only, does not query updates.",
            schema(
                json!({"device_id": {"type": "string", "description": "Device instance id from scan_drivers."}}),
                &["device_id"],
            ),
            true,
            false,
        ),
        tool_def(
            "install_driver_update",
            "Download and install the pending update for one device or the AMD Chipset Software package (identified by device_id). Refreshes the update candidate first if needed, then installs it using the configured update sources. Records to update_history.json on success like the GUI and honors auto_restore_point config; never auto-reboots from MCP. Requires administrator privileges (UAC prompt when not elevated).",
            schema(
                json!({"device_id": {"type": "string", "description": "Device instance id from scan_drivers / check_driver_updates, or AMD\\CHIPSET_SOFTWARE\\PACKAGE."}}),
                &["device_id"],
            ),
            false,
            true,
        ),
        tool_def(
            "set_driver_ignored",
            "Set or clear the ignored state of a driver or package row in config.json (ignored_device_ids), matching the GUI Ignore / Unignore action. Does not query update sources and does not require elevation.",
            schema(
                json!({
                    "device_id": {"type": "string", "description": "Device instance id from scan_drivers (must currently exist)."},
                    "ignored": {"type": "boolean", "description": "true to exclude from update prompts, false to unignore."}
                }),
                &["device_id", "ignored"],
            ),
            false,
            false,
        ),
        tool_def(
            "list_runtimes",
            "Scan game/application runtimes (Visual C++, DirectX, .NET, JDK, Vulkan, OpenAL, PhysX) and report installed status and available updates.",
            empty_schema(),
            true,
            false,
        ),
        tool_def(
            "install_runtime",
            "Install or update one known runtime via winget. Specify runtime_id (from list_runtimes, e.g. vcredist_x64) or winget_id. Records to update_history.json on success like the GUI. Requires administrator privileges.",
            schema(
                json!({
                    "runtime_id": {"type": "string", "description": "Runtime id from list_runtimes."},
                    "winget_id": {"type": "string", "description": "Known runtime winget package id."}
                }),
                &[],
            ),
            false,
            true,
        ),
        tool_def(
            "get_update_history",
            "Read the persisted driver/runtime update history (update_history.json).",
            schema(
                json!({"limit": {"type": "integer", "minimum": 1, "description": "Maximum number of entries to return (default 50)."}}),
                &[],
            ),
            true,
            false,
        ),
        tool_def(
            "list_backups",
            "List saved driver backups in the configured backup directory.",
            empty_schema(),
            true,
            false,
        ),
        tool_def(
            "create_backup",
            "Export all third-party drivers to a new timestamped backup folder (pnputil /export-driver). Requires administrator privileges.",
            schema(
                json!({"note": {"type": "string", "description": "Optional note stored with the backup."}}),
                &[],
            ),
            false,
            false,
        ),
        tool_def(
            "restore_backup",
            "Restore drivers from a backup subfolder of the configured backup directory (pnputil /add-driver /install). Requires administrator privileges.",
            schema(
                json!({"backup_dir": {"type": "string", "description": "Backup folder path (must be inside the configured backup directory)."}}),
                &["backup_dir"],
            ),
            false,
            true,
        ),
        tool_def(
            "delete_backup",
            "Delete one backup subfolder inside the configured backup directory.",
            schema(
                json!({"backup_dir": {"type": "string", "description": "Backup folder path (must be inside the configured backup directory)."}}),
                &["backup_dir"],
            ),
            false,
            true,
        ),
        tool_def(
            "backup_single_driver",
            "Back up a single driver package (by INF) for one device. Requires administrator privileges.",
            schema(
                json!({"device_id": {"type": "string", "description": "Device instance id."}}),
                &["device_id"],
            ),
            false,
            false,
        ),
        tool_def(
            "rollback_driver",
            "Roll back one device to its previous driver using Windows DiRollbackDriver (falls back to a matching backup). Requires administrator privileges.",
            schema(
                json!({"device_id": {"type": "string", "description": "Device instance id."}}),
                &["device_id"],
            ),
            false,
            true,
        ),
        tool_def(
            "uninstall_driver",
            "Uninstall a device driver (auto-backs up oem*.inf first; otherwise removes the device instance). Requires administrator privileges.",
            schema(
                json!({"device_id": {"type": "string", "description": "Device instance id."}}),
                &["device_id"],
            ),
            false,
            true,
        ),
        tool_def(
            "create_restore_point",
            "Create a Windows System Restore Point. Requires administrator privileges.",
            schema(
                json!({"description": {"type": "string", "description": "Restore point description."}}),
                &[],
            ),
            false,
            false,
        ),
        tool_def(
            "list_restore_points",
            "List Windows System Restore Points.",
            empty_schema(),
            true,
            false,
        ),
        tool_def(
            "list_ghost_devices",
            "List unplugged/ghost PnP device records (Status Unknown, not present). Returns total count, active_count (non-ignored, matching the GUI tile), ignored_count and a per-device ignored flag for ignored_ghost_device_ids.",
            empty_schema(),
            true,
            false,
        ),
        tool_def(
            "remove_ghost_device",
            "Remove one ghost PnP device record (pnputil /remove-device). Requires administrator privileges.",
            schema(
                json!({"instance_id": {"type": "string", "description": "Ghost device instance id."}}),
                &["instance_id"],
            ),
            false,
            true,
        ),
        tool_def(
            "set_ghost_device_ignored",
            "Set or clear ignored_ghost_device_ids for one unplugged device in config.json, matching the GUI Ignore as Unplugged Device action. Does not delete records and does not require elevation.",
            schema(
                json!({
                    "instance_id": {"type": "string", "description": "Ghost device instance id from list_ghost_devices."},
                    "ignored": {"type": "boolean", "description": "true to exclude from active unplugged cleanup, false to unignore."}
                }),
                &["instance_id", "ignored"],
            ),
            false,
            false,
        ),
        tool_def(
            "remove_all_ghost_devices",
            "Remove ALL non-ignored ghost PnP device records (pnputil /remove-device), skipping devices in ignored_ghost_device_ids exactly like the GUI Clean All action. Requires administrator privileges.",
            empty_schema(),
            false,
            true,
        ),
        tool_def(
            "list_error_devices",
            "List devices with a non-zero ConfigManager error code and their meanings.",
            empty_schema(),
            true,
            false,
        ),
        tool_def(
            "repair_error_device",
            "Restart/re-enable one error device (pnputil). Requires administrator privileges.",
            schema(
                json!({"instance_id": {"type": "string", "description": "Device instance id."}}),
                &["instance_id"],
            ),
            false,
            false,
        ),
        tool_def(
            "rescan_pnp_devices",
            "Rescan all PnP hardware (pnputil /scan-devices). Requires administrator privileges.",
            empty_schema(),
            false,
            false,
        ),
        tool_def(
            "repair_audio",
            "Diagnose and repair Windows audio: restart Audiosrv/AudioEndpointBuilder, re-enable disabled audio devices and rescan PnP. Requires administrator privileges.",
            empty_schema(),
            false,
            false,
        ),
        tool_def(
            "repair_network",
            "Diagnose and repair networking: flush DNS cache, reset Winsock and TCP/IP, re-enable disabled physical adapters. Requires administrator privileges.",
            empty_schema(),
            false,
            false,
        ),
        tool_def(
            "list_display_modes",
            "Inspect display adapters, current resolution, refresh rate and driver version.",
            empty_schema(),
            true,
            false,
        ),
        tool_def(
            "fix_display",
            "Re-detect display/monitor devices and attempt display configuration repair. Requires administrator privileges.",
            empty_schema(),
            false,
            false,
        ),
        tool_def(
            "check_missing_dlls",
            "Check essential game runtime DLLs in System32/SysWOW64 and report missing files with their runtime package.",
            empty_schema(),
            true,
            false,
        ),
        tool_def(
            "check_hvci",
            "Run a driver scan and report drivers that may block Core Isolation / Memory Integrity (HVCI).",
            empty_schema(),
            true,
            false,
        ),
        tool_def(
            "remove_hvci_driver",
            "Back up and remove an HVCI-incompatible oem*.inf driver. Requires administrator privileges.",
            schema(
                json!({"inf_name": {"type": "string", "description": "Published driver INF name (oemXX.inf)."}}),
                &["inf_name"],
            ),
            false,
            true,
        ),
        tool_def(
            "export_driver_list",
            "Export the scanned driver list to JSON, CSV or TXT. Returns the output path.",
            schema(
                json!({
                    "format": {"type": "string", "enum": ["json", "csv", "txt"], "description": "Output format (default json)."},
                    "output_path": {"type": "string", "description": "Optional output file path. Defaults to the Exports folder under the app data directory."}
                }),
                &[],
            ),
            false,
            false,
        ),
        tool_def(
            "export_offline_profile",
            "Export a hardware/driver profile JSON for offline driver updating (includes the AMD Chipset Software package row when installed). Download packages on an online PC with download_offline_packages, then install offline with install_offline_packages.",
            schema(
                json!({"output_path": {"type": "string", "description": "Optional output JSON path. Defaults to the Exports folder under the app data directory."}}),
                &[],
            ),
            false,
            false,
        ),
        tool_def(
            "import_offline_profile",
            "Read and summarize an offline hardware profile JSON exported by export_offline_profile. Reads saved JSON only and does not query update sources; use download_offline_packages to check for updates and download packages.",
            schema(
                json!({"path": {"type": "string", "description": "Path to hardware_profile.json."}}),
                &["path"],
            ),
            true,
            false,
        ),
        tool_def(
            "download_offline_packages",
            "Step 2 of the offline workflow on an online PC: read a hardware profile JSON, check Microsoft Update Catalog and vendor official sources (Windows Update disabled for foreign profiles like the GUI), and download update packages (.cab expanded INF folders and vendor installers) to output_dir without installing them. Does not require elevation.",
            schema(
                json!({
                    "path": {"type": "string", "description": "Path to hardware_profile.json exported by export_offline_profile."},
                    "output_dir": {"type": "string", "description": "Destination folder for downloaded packages (default: OfflinePackages under download_dir)."}
                }),
                &["path"],
            ),
            false,
            false,
        ),
        tool_def(
            "install_offline_packages",
            "Install driver packages (INF folders and vendor .exe installers) from an offline download folder. Requires administrator privileges.",
            schema(
                json!({"folder": {"type": "string", "description": "Folder containing offline driver packages."}}),
                &["folder"],
            ),
            false,
            true,
        ),
    ]
}

fn is_known_tool(name: &str) -> bool {
    tool_definitions()
        .iter()
        .any(|t| t.get("name").and_then(|v| v.as_str()) == Some(name))
}

fn requires_elevation(name: &str) -> bool {
    matches!(
        name,
        "install_driver_update"
            | "install_runtime"
            | "create_backup"
            | "restore_backup"
            | "backup_single_driver"
            | "rollback_driver"
            | "uninstall_driver"
            | "create_restore_point"
            | "remove_ghost_device"
            | "repair_error_device"
            | "rescan_pnp_devices"
            | "repair_audio"
            | "repair_network"
            | "fix_display"
            | "remove_hvci_driver"
            | "remove_all_ghost_devices"
            | "install_offline_packages"
    )
}

// ---------------------------------------------------------------------------
// Argument helpers
// ---------------------------------------------------------------------------

fn arg_str<'a>(args: &'a Value, key: &str) -> Option<&'a str> {
    args.get(key).and_then(|v| v.as_str())
}

fn require_str<'a>(args: &'a Value, key: &str) -> Result<&'a str, String> {
    arg_str(args, key)
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .ok_or_else(|| format!("Missing required argument: {key}"))
}

fn arg_bool(args: &Value, key: &str, default: bool) -> bool {
    args.get(key)
        .and_then(|v| v.as_bool())
        .unwrap_or(default)
}

fn require_elevated() -> Result<(), String> {
    if utils::is_elevated() {
        Ok(())
    } else {
        Err("Administrator privileges are required for this operation.".to_string())
    }
}

fn lang_for(cfg: &AppConfig) -> i18n::Lang {
    i18n::lang_index(&cfg.language)
}

// ---------------------------------------------------------------------------
// Tool dispatch
// ---------------------------------------------------------------------------

fn call_tool_entry(name: &str, args: &Value) -> Result<Value, String> {
    validate_tool_arguments(name, args)?;
    if requires_elevation(name) && !utils::is_elevated() {
        return call_elevated_helper(name, args);
    }
    dispatch_tool(name, args)
}

/// Validate tool arguments against the JSON schema exposed by tools/list.
fn validate_tool_arguments(name: &str, args: &Value) -> Result<(), String> {
    let defs = tool_definitions();
    let def = defs
        .iter()
        .find(|d| d.get("name").and_then(|v| v.as_str()) == Some(name))
        .ok_or_else(|| format!("Unknown tool: {name}"))?;
    let schema = def
        .get("inputSchema")
        .ok_or_else(|| "Tool schema is missing".to_string())?;
    let Some(obj) = args.as_object() else {
        return Err("Tool arguments must be a JSON object".to_string());
    };
    if let Some(required) = schema.get("required").and_then(|v| v.as_array()) {
        for key in required.iter().filter_map(|v| v.as_str()) {
            if !obj.contains_key(key) {
                return Err(format!("Missing required argument: {key}"));
            }
        }
    }
    let props = schema.get("properties").and_then(|v| v.as_object());
    for (key, value) in obj {
        let Some(prop) = props.and_then(|p| p.get(key)) else {
            return Err(format!("Unknown argument: {key}"));
        };
        let expected = prop.get("type").and_then(|v| v.as_str()).unwrap_or("");
        let type_ok = match expected {
            "string" => value.is_string(),
            "boolean" => value.is_boolean(),
            "integer" => value.is_i64() || value.is_u64(),
            _ => true,
        };
        if !type_ok {
            return Err(format!("Argument `{key}` must be of type {expected}"));
        }
        if let Some(min) = prop.get("minimum").and_then(|v| v.as_i64()) {
            let below = match (value.as_i64(), value.as_u64()) {
                (Some(n), _) => n < min,
                (None, Some(n)) => (n as i64) < min,
                _ => false,
            };
            if below {
                return Err(format!("Argument `{key}` must be >= {min}"));
            }
        }
        if let Some(allowed) = prop.get("enum").and_then(|v| v.as_array()) {
            if !allowed.iter().any(|a| a == value) {
                return Err(format!("Argument `{key}` is not an allowed value"));
            }
        }
    }
    Ok(())
}

fn dispatch_tool(name: &str, args: &Value) -> Result<Value, String> {
    match name {
        "get_status" => tool_get_status(),
        "get_system_summary" => tool_get_system_summary(),
        "scan_drivers" => tool_scan_drivers(args),
        "check_driver_updates" => tool_check_driver_updates(args),
        "get_driver_details" => tool_get_driver_details(args),
        "install_driver_update" => tool_install_driver_update(args),
        "set_driver_ignored" => tool_set_driver_ignored(args),
        "list_runtimes" => tool_list_runtimes(),
        "install_runtime" => tool_install_runtime(args),
        "get_update_history" => tool_get_update_history(args),
        "list_backups" => tool_list_backups(),
        "create_backup" => tool_create_backup(args),
        "restore_backup" => tool_restore_backup(args),
        "delete_backup" => tool_delete_backup(args),
        "backup_single_driver" => tool_backup_single_driver(args),
        "rollback_driver" => tool_rollback_driver(args),
        "uninstall_driver" => tool_uninstall_driver(args),
        "create_restore_point" => tool_create_restore_point(args),
        "list_restore_points" => tool_list_restore_points(),
        "list_ghost_devices" => tool_list_ghost_devices(),
        "remove_ghost_device" => tool_remove_ghost_device(args),
        "set_ghost_device_ignored" => tool_set_ghost_device_ignored(args),
        "remove_all_ghost_devices" => tool_remove_all_ghost_devices(),
        "list_error_devices" => tool_list_error_devices(),
        "repair_error_device" => tool_repair_error_device(args),
        "rescan_pnp_devices" => tool_rescan_pnp_devices(),
        "repair_audio" => tool_repair_audio(),
        "repair_network" => tool_repair_network(),
        "list_display_modes" => tool_list_display_modes(),
        "fix_display" => tool_fix_display(),
        "check_missing_dlls" => tool_check_missing_dlls(),
        "check_hvci" => tool_check_hvci(),
        "remove_hvci_driver" => tool_remove_hvci_driver(args),
        "export_driver_list" => tool_export_driver_list(args),
        "export_offline_profile" => tool_export_offline_profile(args),
        "import_offline_profile" => tool_import_offline_profile(args),
        "download_offline_packages" => tool_download_offline_packages(args),
        "install_offline_packages" => tool_install_offline_packages(args),
        _ => Err(format!("Unknown tool: {name}")),
    }
}

fn ps_quote(s: &str) -> String {
    s.replace('\'', "''")
}

fn call_elevated_helper(name: &str, args: &Value) -> Result<Value, String> {
    let exe = std::env::current_exe()
        .map_err(|e| format!("Failed to resolve current executable: {e}"))?;
    let dir = std::env::temp_dir().join("BurrowDriverUpdaterMcp");
    fs::create_dir_all(&dir)
        .map_err(|e| format!("Failed to create temporary directory: {e}"))?;
    let nonce = format!(
        "{}_{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0)
    );
    let req_path = dir.join(format!("request_{nonce}.json"));
    let resp_path = dir.join(format!("response_{nonce}.json"));
    let request = json!({"tool": name, "arguments": args});
    fs::write(
        &req_path,
        serde_json::to_vec(&request).map_err(|e| e.to_string())?,
    )
    .map_err(|e| format!("Failed to write elevated request: {e}"))?;

    let argument_list = format!(
        "--mcp-elevated \"{}\" \"{}\"",
        req_path.display(),
        resp_path.display()
    );
    let script = format!(
        "$ErrorActionPreference='Stop'; try {{ Start-Process -FilePath '{}' -ArgumentList '{}' -Verb RunAs -Wait | Out-Null; exit 0 }} catch {{ Write-Error $_.Exception.Message; exit 1 }}",
        ps_quote(&exe.display().to_string()),
        ps_quote(&argument_list),
    );

    let run_result = utils::run_powershell(&script);
    let _ = fs::remove_file(&req_path);

    match run_result {
        Ok((true, _, _)) => {
            let text = fs::read_to_string(&resp_path).map_err(|e| {
                format!(
                    "Elevated helper did not return a result (the UAC prompt may have been cancelled): {e}"
                )
            })?;
            let _ = fs::remove_file(&resp_path);
            let value: Value = serde_json::from_str(&text)
                .map_err(|e| format!("Invalid elevated helper response: {e}"))?;
            if value.get("ok").and_then(|v| v.as_bool()) == Some(true) {
                Ok(value.get("value").cloned().unwrap_or(Value::Null))
            } else {
                Err(value
                    .get("error")
                    .and_then(|v| v.as_str())
                    .unwrap_or("Elevated helper reported an unknown error")
                    .to_string())
            }
        }
        Ok((false, out, err)) => {
            let _ = fs::remove_file(&resp_path);
            let detail = format!("{err} {out}").trim().to_string();
            Err(format!(
                "Administrator approval failed or was cancelled (UAC): {detail}"
            ))
        }
        Err(e) => {
            let _ = fs::remove_file(&resp_path);
            Err(format!("Failed to launch elevated helper: {e}"))
        }
    }
}

// ---------------------------------------------------------------------------
// Read-only tools
// ---------------------------------------------------------------------------

fn tool_get_status() -> Result<Value, String> {
    let cfg = utils::load_config();
    let mut ignored_device_ids: Vec<String> = cfg.ignored_device_ids.iter().cloned().collect();
    ignored_device_ids.sort();
    let mut ignored_ghost_device_ids: Vec<String> =
        cfg.ignored_ghost_device_ids.iter().cloned().collect();
    ignored_ghost_device_ids.sort();
    Ok(json!({
        "server": SERVER_NAME,
        "version": env!("CARGO_PKG_VERSION"),
        "elevated": utils::is_elevated(),
        "config_path": utils::config_path().display().to_string(),
        "config": {
            "language": cfg.language,
            "whql_only": cfg.whql_only,
            "use_windows_update": cfg.use_windows_update,
            "use_ms_catalog": cfg.use_ms_catalog,
            "use_vendor_official": cfg.use_vendor_official,
            "auto_restore_point": cfg.auto_restore_point,
            "auto_backup_before_update": cfg.auto_backup_before_update,
            "auto_reboot_after_update": cfg.auto_reboot_after_update,
            "backup_dir": cfg.backup_dir.display().to_string(),
            "download_dir": cfg.download_dir.display().to_string(),
            "ignored_device_count": cfg.ignored_device_ids.len(),
            "ignored_ghost_device_count": cfg.ignored_ghost_device_ids.len(),
            "skipped_update_count": cfg.skipped_update_ids.len(),
            "ignored_device_ids": ignored_device_ids,
            "ignored_ghost_device_ids": ignored_ghost_device_ids
        }
    }))
}

fn tool_get_system_summary() -> Result<Value, String> {
    serde_json::to_value(tools::collect_system_summary()).map_err(|e| e.to_string())
}

fn tool_scan_drivers(args: &Value) -> Result<Value, String> {
    let cfg = utils::load_config();
    let drivers = driver_scanner::scan_local_drivers(&cfg)?;
    let total = drivers.len();
    let class_filter = arg_str(args, "class_filter").map(|s| s.to_lowercase());
    let name_filter = arg_str(args, "name_filter").map(|s| s.to_lowercase());
    let signed_only = arg_bool(args, "signed_only", false);
    let filtered: Vec<DriverInfo> = drivers
        .into_iter()
        .filter(|d| {
            if signed_only && !d.is_signed {
                return false;
            }
            if let Some(f) = &class_filter {
                if !d.device_class.to_lowercase().contains(f) {
                    return false;
                }
            }
            if let Some(f) = &name_filter {
                let hit = d.device_name.to_lowercase().contains(f)
                    || d.provider.to_lowercase().contains(f)
                    || d.device_id.to_lowercase().contains(f);
                if !hit {
                    return false;
                }
            }
            true
        })
        .collect();
    Ok(json!({"total": total, "count": filtered.len(), "drivers": filtered}))
}

fn tool_check_driver_updates(args: &Value) -> Result<Value, String> {
    let mut cfg = utils::load_config();
    if let Some(v) = args.get("whql_only").and_then(|v| v.as_bool()) {
        cfg.whql_only = v;
    }
    if let Some(v) = args.get("use_windows_update").and_then(|v| v.as_bool()) {
        cfg.use_windows_update = v;
    }
    if let Some(v) = args.get("use_ms_catalog").and_then(|v| v.as_bool()) {
        cfg.use_ms_catalog = v;
    }
    if let Some(v) = args.get("use_vendor_official").and_then(|v| v.as_bool()) {
        cfg.use_vendor_official = v;
    }
    let mut drivers = driver_scanner::scan_local_drivers(&cfg)?;
    if let Some(device_id) = arg_str(args, "device_id").map(str::trim) {
        drivers.retain(|d| d.device_id.eq_ignore_ascii_case(device_id));
        if drivers.is_empty() {
            return Err(format!("Device not found: {device_id}"));
        }
    }
    let cancel = Arc::new(AtomicBool::new(false));
    catalog::check_updates_for_drivers(&mut drivers, &cfg, &cancel, lang_for(&cfg), |_, _| {});
    let outdated: Vec<DriverInfo> = drivers
        .iter()
        .filter(|d| matches!(d.status, DriverStatus::Outdated | DriverStatus::Failed(_)))
        .cloned()
        .collect();
    let include_all = arg_bool(args, "include_up_to_date", false);
    let listed: Vec<DriverInfo> = if include_all {
        drivers.clone()
    } else {
        outdated.clone()
    };
    Ok(json!({
        "total_checked": drivers.len(),
        "outdated_count": outdated.len(),
        "drivers": listed
    }))
}

fn tool_get_driver_details(args: &Value) -> Result<Value, String> {
    let device_id = require_str(args, "device_id")?;
    let cfg = utils::load_config();
    let drivers = driver_scanner::scan_local_drivers(&cfg)?;
    drivers
        .into_iter()
        .find(|d| d.device_id.eq_ignore_ascii_case(device_id))
        .map(|d| serde_json::to_value(d).map_err(|e| e.to_string()))
        .unwrap_or_else(|| Err(format!("Device not found: {device_id}")))
}

fn tool_list_runtimes() -> Result<Value, String> {
    let cfg = utils::load_config();
    let list = runtimes::scan_game_runtimes(lang_for(&cfg));
    Ok(json!({"count": list.len(), "runtimes": list}))
}

fn tool_get_update_history(args: &Value) -> Result<Value, String> {
    let entries = utils::load_update_history();
    let total = entries.len();
    let limit = args
        .get("limit")
        .and_then(|v| v.as_u64())
        .map(|v| v as usize)
        .unwrap_or(50)
        .max(1);
    let list: Vec<_> = entries.into_iter().take(limit).collect();
    Ok(json!({"total": total, "entries": list}))
}

fn tool_list_backups() -> Result<Value, String> {
    let cfg = utils::load_config();
    let backups = backup::list_driver_backups(&cfg.backup_dir);
    Ok(json!({
        "backup_dir": cfg.backup_dir.display().to_string(),
        "count": backups.len(),
        "backups": backups
    }))
}

fn tool_list_restore_points() -> Result<Value, String> {
    let points = backup::list_system_restore_points();
    Ok(json!({"count": points.len(), "restore_points": points}))
}

fn tool_list_ghost_devices() -> Result<Value, String> {
    let cfg = utils::load_config();
    let devices = tools::scan_ghost_devices()?;
    let count = devices.len();
    let active_count = devices
        .iter()
        .filter(|g| !cfg.ignored_ghost_device_ids.contains(&g.instance_id))
        .count();
    let ignored_count = count - active_count;
    let mut list = Vec::with_capacity(count);
    for g in &devices {
        let mut v = serde_json::to_value(g).map_err(|e| e.to_string())?;
        if let Some(map) = v.as_object_mut() {
            map.insert(
                "ignored".to_string(),
                Value::Bool(cfg.ignored_ghost_device_ids.contains(&g.instance_id)),
            );
        }
        list.push(v);
    }
    Ok(json!({
        "count": count,
        "active_count": active_count,
        "ignored_count": ignored_count,
        "devices": list
    }))
}

fn tool_list_error_devices() -> Result<Value, String> {
    let devices = tools::scan_error_devices()?;
    Ok(json!({"count": devices.len(), "devices": devices}))
}

fn tool_list_display_modes() -> Result<Value, String> {
    let modes = tools::scan_display_modes();
    Ok(json!({"count": modes.len(), "modes": modes}))
}

fn tool_check_missing_dlls() -> Result<Value, String> {
    let items = tools::scan_missing_game_dlls();
    let missing = items.iter().filter(|i| !i.present).count();
    Ok(json!({"missing_count": missing, "items": items}))
}

fn tool_check_hvci() -> Result<Value, String> {
    let cfg = utils::load_config();
    let drivers = driver_scanner::scan_local_drivers(&cfg)?;
    let issues = tools::check_hvci_compatibility(&drivers);
    Ok(json!({
        "scanned_drivers": drivers.len(),
        "issue_count": issues.len(),
        "issues": issues
    }))
}

fn tool_import_offline_profile(args: &Value) -> Result<Value, String> {
    let path = require_str(args, "path")?;
    let profile = tools::import_offline_profile(Path::new(path))?;
    let outdated = profile
        .drivers
        .iter()
        .filter(|d| matches!(d.status, DriverStatus::Outdated | DriverStatus::Failed(_)))
        .count();
    Ok(json!({
        "created_at": profile.created_at,
        "computer_name": profile.computer_name,
        "os_version": profile.os_version,
        "driver_count": profile.drivers.len(),
        "outdated_count": outdated
    }))
}

// ---------------------------------------------------------------------------
// Action tools
// ---------------------------------------------------------------------------

fn now_history_stamps() -> (String, String) {
    let now = chrono::Local::now();
    (
        now.format("%Y-%m-%d %H:%M:%S").to_string(),
        now.format("%Y-%m-%d").to_string(),
    )
}

fn build_driver_update_history(
    driver: &DriverInfo,
    message: &str,
    lang: i18n::Lang,
) -> UpdateHistoryEntry {
    let (timestamp, date_group) = now_history_stamps();
    let (new_version, source) = if let Some(u) = &driver.update {
        (u.version.clone(), u.source.label(lang))
    } else {
        (driver.driver_version.clone(), "Windows Update".to_string())
    };
    UpdateHistoryEntry {
        timestamp,
        date_group,
        item_name: driver.device_name.clone(),
        category_icon: driver.category_icon().to_string(),
        action: HistoryAction::Update,
        old_version: driver.driver_version.clone(),
        new_version,
        source,
        success: true,
        detail: message.to_string(),
    }
}

fn build_runtime_history(rt: &GameRuntime, message: &str) -> UpdateHistoryEntry {
    let (timestamp, date_group) = now_history_stamps();
    UpdateHistoryEntry {
        timestamp,
        date_group,
        item_name: rt.name.clone(),
        category_icon: "🎮".to_string(),
        action: HistoryAction::Install,
        old_version: rt
            .installed_version
            .clone()
            .unwrap_or_else(|| "—".to_string()),
        new_version: rt.latest_hint.clone(),
        source: "Winget".to_string(),
        success: true,
        detail: message.to_string(),
    }
}

fn build_device_action_history(
    drv: &DriverInfo,
    action: HistoryAction,
    new_version: &str,
    message: &str,
) -> UpdateHistoryEntry {
    let (timestamp, date_group) = now_history_stamps();
    UpdateHistoryEntry {
        timestamp,
        date_group,
        item_name: drv.device_name.clone(),
        category_icon: drv.category_icon().to_string(),
        action,
        old_version: drv.driver_version.clone(),
        new_version: new_version.to_string(),
        source: "Local".to_string(),
        success: true,
        detail: message.to_string(),
    }
}

fn tool_install_driver_update(args: &Value) -> Result<Value, String> {
    require_elevated()?;
    let device_id = require_str(args, "device_id")?;
    let cfg = utils::load_config();
    let lang = lang_for(&cfg);
    let drivers = driver_scanner::scan_local_drivers(&cfg)?;
    let mut target = drivers
        .into_iter()
        .find(|d| d.device_id.eq_ignore_ascii_case(device_id))
        .ok_or_else(|| format!("Device not found: {device_id}"))?;
    if target.update.is_none() {
        let cancel = Arc::new(AtomicBool::new(false));
        let mut one = vec![target.clone()];
        catalog::check_updates_for_drivers(&mut one, &cfg, &cancel, lang, |_, _| {});
        target = one.remove(0);
    }
    if target.update.is_none() {
        return Err(format!(
            "No update candidate is available for device: {device_id}"
        ));
    }
    // Match GUI single-device install behavior before running the installer.
    if cfg.auto_restore_point {
        let _ = backup::create_system_restore_point(i18n::t(lang, "RestorePointAutoName"));
    }
    let cancel = Arc::new(AtomicBool::new(false));
    let message = installer::install_driver_update(&target, &cfg, &cancel, |_, _| {})?;
    let history_recorded =
        utils::append_update_history(build_driver_update_history(&target, &message, lang)).is_ok();
    Ok(json!({
        "device_id": device_id,
        "device_name": target.device_name,
        "update_version": target.update.as_ref().map(|u| u.version.clone()),
        "message": message,
        "history_recorded": history_recorded
    }))
}

fn apply_driver_ignored(cfg: &mut AppConfig, device_id: &str, ignored: bool) {
    let clean = device_id.trim();
    cfg.ignored_device_ids
        .retain(|existing| !existing.eq_ignore_ascii_case(clean));
    if ignored {
        cfg.ignored_device_ids.insert(clean.to_string());
    }
}

fn apply_ghost_ignored(cfg: &mut AppConfig, instance_id: &str, ignored: bool) {
    let clean = instance_id.trim();
    cfg.ignored_ghost_device_ids
        .retain(|existing| !existing.eq_ignore_ascii_case(clean));
    if ignored {
        cfg.ignored_ghost_device_ids.insert(clean.to_string());
    }
}

fn tool_set_driver_ignored(args: &Value) -> Result<Value, String> {
    let device_id = require_str(args, "device_id")?;
    let ignored = args
        .get("ignored")
        .and_then(|v| v.as_bool())
        .ok_or_else(|| "Missing required argument: ignored".to_string())?;
    let mut cfg = utils::load_config();
    // Validate against scanned devices so typos do not pollute the ignore list.
    let exists = driver_scanner::scan_local_drivers(&cfg)?
        .into_iter()
        .any(|d| d.device_id.eq_ignore_ascii_case(device_id));
    if !exists {
        return Err(format!("Device not found: {device_id}"));
    }
    apply_driver_ignored(&mut cfg, device_id, ignored);
    utils::save_config(&cfg)?;
    Ok(json!({
        "device_id": device_id,
        "ignored": ignored,
        "ignored_device_count": cfg.ignored_device_ids.len()
    }))
}

fn tool_set_ghost_device_ignored(args: &Value) -> Result<Value, String> {
    let instance_id = require_str(args, "instance_id")?;
    let ignored = args
        .get("ignored")
        .and_then(|v| v.as_bool())
        .ok_or_else(|| "Missing required argument: ignored".to_string())?;
    let mut cfg = utils::load_config();
    apply_ghost_ignored(&mut cfg, instance_id, ignored);
    utils::save_config(&cfg)?;
    Ok(json!({
        "instance_id": instance_id,
        "ignored": ignored,
        "ignored_ghost_device_count": cfg.ignored_ghost_device_ids.len()
    }))
}

fn tool_install_runtime(args: &Value) -> Result<Value, String> {
    let runtime_id = arg_str(args, "runtime_id");
    let winget_id = arg_str(args, "winget_id");
    if runtime_id.is_none() && winget_id.is_none() {
        return Err("Provide a known runtime_id or winget_id (see list_runtimes)".to_string());
    }
    let cfg = utils::load_config();
    let list = runtimes::scan_game_runtimes(lang_for(&cfg));
    let target = if let Some(id) = runtime_id {
        list.iter().find(|r| r.id == id).cloned()
    } else if let Some(winget) = winget_id {
        list.iter()
            .find(|r| r.winget_id.eq_ignore_ascii_case(winget))
            .cloned()
    } else {
        None
    }
    .ok_or_else(|| {
        "Provide a known runtime_id or winget_id (see list_runtimes)".to_string()
    })?;
    require_elevated()?;
    let message = runtimes::install_or_update_runtime(&target.winget_id)?;
    let history_recorded = utils::append_update_history(build_runtime_history(&target, &message)).is_ok();
    Ok(json!({
        "runtime_id": target.id,
        "winget_id": target.winget_id,
        "name": target.name,
        "message": message,
        "history_recorded": history_recorded
    }))
}

fn tool_create_backup(args: &Value) -> Result<Value, String> {
    require_elevated()?;
    let cfg = utils::load_config();
    let note = arg_str(args, "note").unwrap_or("MCP backup");
    let entry = backup::create_driver_backup(&cfg.backup_dir, note)?;
    Ok(serde_json::to_value(entry).map_err(|e| e.to_string())?)
}

fn resolve_backup_subdir(cfg: &AppConfig, raw: &str) -> Result<PathBuf, String> {
    let given = PathBuf::from(raw);
    let given = if given.is_absolute() {
        given
    } else {
        cfg.backup_dir.join(given)
    };
    let root = fs::canonicalize(&cfg.backup_dir)
        .map_err(|e| format!("Backup directory is not accessible: {e}"))?;
    let target =
        fs::canonicalize(&given).map_err(|e| format!("Backup folder not found: {e}"))?;
    if target == root || !target.starts_with(&root) {
        return Err(
            "backup_dir must be a subfolder of the configured backup directory".to_string(),
        );
    }
    Ok(target)
}

fn tool_restore_backup(args: &Value) -> Result<Value, String> {
    require_elevated()?;
    let raw = require_str(args, "backup_dir")?;
    let cfg = utils::load_config();
    let dir = resolve_backup_subdir(&cfg, raw)?;
    let message = backup::restore_driver_backup(&dir)?;
    Ok(json!({"backup_dir": dir.display().to_string(), "message": message}))
}

fn tool_delete_backup(args: &Value) -> Result<Value, String> {
    let raw = require_str(args, "backup_dir")?;
    let cfg = utils::load_config();
    let dir = resolve_backup_subdir(&cfg, raw)?;
    backup::delete_driver_backup(&dir)?;
    Ok(json!({"deleted": dir.display().to_string()}))
}

fn find_driver_by_id(device_id: &str) -> Result<DriverInfo, String> {
    if crate::vendor_catalog::is_amd_chipset_package(device_id) {
        return Err(format!(
            "Package bundle entry does not support per-device backup, rollback or uninstall: {device_id}"
        ));
    }
    let cfg = utils::load_config();
    let drivers = driver_scanner::scan_local_drivers(&cfg)?;
    drivers
        .into_iter()
        .find(|d| d.device_id.eq_ignore_ascii_case(device_id.trim()))
        .ok_or_else(|| format!("Device not found: {device_id}"))
}

fn tool_backup_single_driver(args: &Value) -> Result<Value, String> {
    require_elevated()?;
    let device_id = require_str(args, "device_id")?;
    let cfg = utils::load_config();
    let drv = find_driver_by_id(device_id)?;
    let message = backup::backup_single_driver(&drv.inf_name, &drv.device_name, &cfg.backup_dir)?;
    Ok(json!({"device_id": device_id, "message": message}))
}

fn tool_rollback_driver(args: &Value) -> Result<Value, String> {
    require_elevated()?;
    let device_id = require_str(args, "device_id")?;
    let cfg = utils::load_config();
    let drv = find_driver_by_id(device_id)?;
    let message = backup::rollback_device_driver(&drv.device_id, &drv.device_name, &cfg.backup_dir)?;
    let history_recorded = utils::append_update_history(build_device_action_history(
        &drv,
        HistoryAction::Rollback,
        "Previous",
        &message,
    ))
    .is_ok();
    Ok(json!({"device_id": device_id, "device_name": drv.device_name, "message": message, "history_recorded": history_recorded}))
}

fn tool_uninstall_driver(args: &Value) -> Result<Value, String> {
    require_elevated()?;
    let device_id = require_str(args, "device_id")?;
    let cfg = utils::load_config();
    let drv = find_driver_by_id(device_id)?;
    let message = backup::uninstall_device_driver(
        &drv.device_id,
        &drv.inf_name,
        &drv.device_name,
        &cfg.backup_dir,
    )?;
    let history_recorded = utils::append_update_history(build_device_action_history(
        &drv,
        HistoryAction::Uninstall,
        "Removed",
        &message,
    ))
    .is_ok();
    Ok(json!({"device_id": device_id, "device_name": drv.device_name, "message": message, "history_recorded": history_recorded}))
}

fn tool_create_restore_point(args: &Value) -> Result<Value, String> {
    require_elevated()?;
    let description = arg_str(args, "description").unwrap_or("BurrowDriverUpdater Restore Point");
    let message = backup::create_system_restore_point(description)?;
    Ok(json!({"description": description, "message": message}))
}

fn tool_remove_ghost_device(args: &Value) -> Result<Value, String> {
    require_elevated()?;
    let instance_id = require_str(args, "instance_id")?;
    let message = tools::remove_ghost_device(instance_id)?;
    Ok(json!({"instance_id": instance_id, "message": message}))
}

fn tool_remove_all_ghost_devices() -> Result<Value, String> {
    require_elevated()?;
    let cfg = utils::load_config();
    let all = tools::scan_ghost_devices()?;
    let active: Vec<crate::models::GhostDevice> = all
        .into_iter()
        .filter(|g| !cfg.ignored_ghost_device_ids.contains(&g.instance_id))
        .collect();
    let candidates = active.len();
    let ignored_skipped = cfg.ignored_ghost_device_ids.len();
    let (removed, failed) = tools::remove_all_ghost_devices(&active);
    Ok(json!({
        "candidates": candidates,
        "removed": removed,
        "failed": failed,
        "ignored_skipped": ignored_skipped
    }))
}

fn tool_repair_error_device(args: &Value) -> Result<Value, String> {
    require_elevated()?;
    let instance_id = require_str(args, "instance_id")?;
    let message = tools::repair_single_error_device(instance_id)?;
    Ok(json!({"instance_id": instance_id, "message": message}))
}

fn tool_rescan_pnp_devices() -> Result<Value, String> {
    require_elevated()?;
    let message = tools::rescan_all_pnp_devices()?;
    Ok(json!({"message": message}))
}

fn tool_repair_audio() -> Result<Value, String> {
    require_elevated()?;
    let steps = tools::diagnose_and_fix_audio();
    Ok(json!({"steps": steps}))
}

fn tool_repair_network() -> Result<Value, String> {
    require_elevated()?;
    let steps = tools::diagnose_and_fix_network();
    Ok(json!({"steps": steps}))
}

fn tool_fix_display() -> Result<Value, String> {
    require_elevated()?;
    let message = tools::fix_resolution_issues()?;
    Ok(json!({"message": message}))
}

fn tool_remove_hvci_driver(args: &Value) -> Result<Value, String> {
    require_elevated()?;
    let inf_name = require_str(args, "inf_name")?;
    let cfg = utils::load_config();
    let message = tools::uninstall_incompatible_driver(inf_name, &cfg.backup_dir)?;
    Ok(json!({"inf_name": inf_name, "message": message}))
}

fn exports_dir(cfg: &AppConfig) -> PathBuf {
    cfg.download_dir
        .parent()
        .map(|p| p.join("Exports"))
        .unwrap_or_else(|| cfg.download_dir.join("Exports"))
}

fn tool_export_driver_list(args: &Value) -> Result<Value, String> {
    let cfg = utils::load_config();
    let format = arg_str(args, "format")
        .unwrap_or("json")
        .trim_start_matches('.')
        .to_lowercase();
    if !matches!(format.as_str(), "json" | "csv" | "txt") {
        return Err("format must be one of: json, csv, txt".to_string());
    }
    let path = if let Some(p) = arg_str(args, "output_path") {
        PathBuf::from(p)
    } else {
        exports_dir(&cfg).join(format!(
            "driver_list_{}.{}",
            chrono::Local::now().format("%Y%m%d_%H%M%S"),
            format
        ))
    };
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("Failed to create output folder: {e}"))?;
    }
    let drivers = driver_scanner::scan_local_drivers(&cfg)?;
    let message = backup::export_driver_list(&drivers, &path)?;
    Ok(json!({
        "path": path.display().to_string(),
        "driver_count": drivers.len(),
        "message": message
    }))
}

fn tool_export_offline_profile(args: &Value) -> Result<Value, String> {
    let cfg = utils::load_config();
    let path = if let Some(p) = arg_str(args, "output_path") {
        PathBuf::from(p)
    } else {
        exports_dir(&cfg).join(format!(
            "hardware_profile_{}.json",
            chrono::Local::now().format("%Y%m%d_%H%M%S")
        ))
    };
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("Failed to create output folder: {e}"))?;
    }
    let drivers = driver_scanner::scan_local_drivers(&cfg)?;
    let message = tools::export_offline_profile(&drivers, &path)?;
    Ok(json!({
        "path": path.display().to_string(),
        "driver_count": drivers.len(),
        "message": message
    }))
}

fn tool_download_offline_packages(args: &Value) -> Result<Value, String> {
    let raw_path = require_str(args, "path")?;
    let cfg = utils::load_config();
    let out_dir = match arg_str(args, "output_dir").map(str::trim).filter(|s| !s.is_empty()) {
        Some(p) => PathBuf::from(p),
        None => cfg.download_dir.join("OfflinePackages"),
    };
    fs::create_dir_all(&out_dir).map_err(|e| format!("Failed to create output folder: {e}"))?;

    let mut prof = tools::import_offline_profile(Path::new(raw_path))?;
    let mut offline_cfg = cfg.clone();
    // Match GUI offline Step 2: local Windows Update does not know foreign hardware.
    offline_cfg.use_windows_update = false;
    let cancel = Arc::new(AtomicBool::new(false));
    catalog::check_updates_for_drivers(
        &mut prof.drivers,
        &offline_cfg,
        &cancel,
        lang_for(&cfg),
        |_, _| {},
    );

    let outdated_count = prof.drivers.iter().filter(|d| d.update.is_some()).count();
    let mut downloaded_count = 0usize;
    let mut failed_count = 0usize;
    let mut items = Vec::new();
    for d in &prof.drivers {
        if d.update.is_none() {
            continue;
        }
        let version = d.update.as_ref().map(|u| u.version.clone()).unwrap_or_default();
        match installer::download_driver_package_only(d, &out_dir, &cancel) {
            Ok(path) => {
                downloaded_count += 1;
                items.push(json!({
                    "device_name": d.device_name,
                    "version": version,
                    "success": true,
                    "output": path.display().to_string()
                }));
            }
            Err(e) => {
                failed_count += 1;
                items.push(json!({
                    "device_name": d.device_name,
                    "version": version,
                    "success": false,
                    "error": e
                }));
            }
        }
    }

    Ok(json!({
        "created_at": prof.created_at,
        "computer_name": prof.computer_name,
        "driver_count": prof.drivers.len(),
        "outdated_count": outdated_count,
        "downloaded_count": downloaded_count,
        "failed_count": failed_count,
        "output_dir": out_dir.display().to_string(),
        "items": items
    }))
}

fn tool_install_offline_packages(args: &Value) -> Result<Value, String> {
    require_elevated()?;
    let folder = require_str(args, "folder")?;
    let path = Path::new(folder);
    if !path.is_dir() {
        return Err(format!("Folder not found: {folder}"));
    }
    let message = installer::install_offline_packages(path)?;
    Ok(json!({"folder": folder, "message": message}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tool_definitions_have_unique_names_and_valid_schemas() {
        let defs = tool_definitions();
        let mut names = std::collections::HashSet::new();
        for d in &defs {
            let name = d.get("name").and_then(|v| v.as_str()).unwrap();
            assert!(names.insert(name.to_string()), "duplicate tool name: {name}");
            assert!(d.get("description").and_then(|v| v.as_str()).is_some());
            let schema = d.get("inputSchema").unwrap();
            assert_eq!(schema.get("type").and_then(|v| v.as_str()), Some("object"));
            let ann = d.get("annotations").unwrap();
            let ro = ann.get("readOnlyHint").and_then(|v| v.as_bool()).unwrap();
            assert_eq!(ann.get("idempotentHint").and_then(|v| v.as_bool()), Some(ro));
            if requires_elevation(name) {
                assert!(!ro, "elevated tool {name} must not be marked readOnly");
            }
        }
        assert_eq!(defs.len(), 38);
    }

    #[test]
    fn requires_elevation_matches_privileged_tool_set() {
        let expected: std::collections::HashSet<&str> = [
            "install_driver_update",
            "install_runtime",
            "create_backup",
            "restore_backup",
            "backup_single_driver",
            "rollback_driver",
            "uninstall_driver",
            "create_restore_point",
            "remove_ghost_device",
            "remove_all_ghost_devices",
            "repair_error_device",
            "rescan_pnp_devices",
            "repair_audio",
            "repair_network",
            "fix_display",
            "remove_hvci_driver",
            "install_offline_packages",
        ]
        .into_iter()
        .collect();
        let defs = tool_definitions();
        let actual: std::collections::HashSet<&str> = defs
            .iter()
            .filter_map(|d| d.get("name").and_then(|v| v.as_str()))
            .filter(|n| requires_elevation(n))
            .collect();
        assert_eq!(actual, expected);
    }

    #[test]
    fn new_tool_schemas_validate_required_and_typed_args() {
        assert!(validate_tool_arguments(
            "set_driver_ignored",
            &json!({"device_id": "PCI\\X", "ignored": true})
        )
        .is_ok());
        assert!(validate_tool_arguments("set_driver_ignored", &json!({"device_id": "PCI\\X"})).is_err());
        assert!(validate_tool_arguments(
            "set_driver_ignored",
            &json!({"device_id": "PCI\\X", "ignored": "yes"})
        )
        .is_err());

        assert!(validate_tool_arguments(
            "set_ghost_device_ignored",
            &json!({"instance_id": "USB\\X", "ignored": false})
        )
        .is_ok());
        assert!(validate_tool_arguments("set_ghost_device_ignored", &json!({"ignored": true})).is_err());

        assert!(validate_tool_arguments("remove_all_ghost_devices", &json!({})).is_ok());
        assert!(validate_tool_arguments("remove_all_ghost_devices", &json!({"all": true})).is_err());

        assert!(validate_tool_arguments("download_offline_packages", &json!({"path": "a.json"})).is_ok());
        assert!(validate_tool_arguments("download_offline_packages", &json!({})).is_err());
        assert!(validate_tool_arguments(
            "download_offline_packages",
            &json!({"path": "a.json", "output_dir": 123})
        )
        .is_err());
    }

    #[test]
    fn history_builders_match_gui_entry_shapes() {
        use crate::models::{DriverUpdateCandidate, RuntimeStatus, UpdateSource};
        let mut drv = DriverInfo {
            device_name: "Test Device".to_string(),
            device_class: "System".to_string(),
            manufacturer: "Intel".to_string(),
            provider: "Intel".to_string(),
            driver_version: "10.1.37.5".to_string(),
            driver_date: "1968/07/17".to_string(),
            inf_name: "oem1.inf".to_string(),
            device_id: r"PCI\VEN_8086&DEV_7A8C".to_string(),
            hardware_ids: vec![r"PCI\VEN_8086&DEV_7A8C".to_string()],
            is_signed: true,
            problem_code: 0,
            status: DriverStatus::Outdated,
            update: Some(DriverUpdateCandidate {
                title: "INTEL - System - 10.1.37.7".to_string(),
                version: "10.1.37.7".to_string(),
                date: "1968/07/17".to_string(),
                size_str: "19 KB".to_string(),
                update_id: "abc".to_string(),
                source: UpdateSource::MicrosoftCatalog,
                download_urls: Vec::new(),
                whql_signed: true,
                sha256: String::new(),
            }),
        };
        let upd = build_driver_update_history(&drv, "done", 0);
        assert_eq!(upd.action, HistoryAction::Update);
        assert_eq!(upd.old_version, "10.1.37.5");
        assert_eq!(upd.new_version, "10.1.37.7");
        assert_eq!(upd.source, "MS Update Catalog");
        assert!(upd.success);

        let rb = build_device_action_history(&drv, HistoryAction::Rollback, "Previous", "rb ok");
        assert_eq!(rb.action, HistoryAction::Rollback);
        assert_eq!(rb.new_version, "Previous");
        assert_eq!(rb.source, "Local");

        drv.update = None;
        let un = build_device_action_history(&drv, HistoryAction::Uninstall, "Removed", "un ok");
        assert_eq!(un.action, HistoryAction::Uninstall);
        assert_eq!(un.new_version, "Removed");

        let rt = GameRuntime {
            id: "dotnet8_desktop".to_string(),
            name: "Microsoft .NET 8 Desktop Runtime (x64)".to_string(),
            winget_id: "Microsoft.DotNet.DesktopRuntime.8".to_string(),
            category: "Runtime".to_string(),
            installed_version: None,
            latest_hint: "8.0.0".to_string(),
            status: RuntimeStatus::NotInstalled,
            description: "desc".to_string(),
        };
        let rth = build_runtime_history(&rt, "installed");
        assert_eq!(rth.action, HistoryAction::Install);
        assert_eq!(rth.old_version, "—");
        assert_eq!(rth.source, "Winget");
        assert_eq!(rth.category_icon, "🎮");
    }

    #[test]
    fn apply_ignored_helpers_replace_case_duplicates() {
        let mut cfg = AppConfig::default();
        apply_driver_ignored(&mut cfg, "PCI\\ven_8086", true);
        apply_driver_ignored(&mut cfg, "pci\\VEN_8086", true);
        assert_eq!(cfg.ignored_device_ids.len(), 1);
        apply_driver_ignored(&mut cfg, "PCI\\VEN_8086", false);
        assert!(cfg.ignored_device_ids.is_empty());

        apply_ghost_ignored(&mut cfg, "USB\\vid_1234", true);
        apply_ghost_ignored(&mut cfg, "usb\\VID_1234", false);
        assert!(cfg.ignored_ghost_device_ids.is_empty());
    }

    #[test]
    fn initialize_negotiates_supported_protocol() {
        let r = initialize_result(&json!({"protocolVersion": "2025-03-26"}));
        assert_eq!(r["protocolVersion"], "2025-03-26");
        assert_eq!(r["serverInfo"]["name"], SERVER_NAME);
        assert!(r["capabilities"]["tools"].is_object());
    }

    #[test]
    fn tools_call_unknown_tool_returns_error() {
        let args = json!({"device_id": "x"});
        assert!(dispatch_tool("no_such_tool", &args).is_err());
    }

    #[test]
    fn validate_tool_arguments_rejects_unknown_and_wrong_typed_args() {
        assert!(validate_tool_arguments("get_status", &json!({"extra": 1})).is_err());
        assert!(validate_tool_arguments("scan_drivers", &json!({"signed_only": "yes"})).is_err());
        assert!(validate_tool_arguments("scan_drivers", &json!({"signed_only": true})).is_ok());
        assert!(validate_tool_arguments("get_update_history", &json!({"limit": 0})).is_err());
        assert!(validate_tool_arguments("get_update_history", &json!({"limit": 10})).is_ok());
        assert!(validate_tool_arguments("get_driver_details", &json!({})).is_err());
        assert!(validate_tool_arguments("get_driver_details", &json!({"device_id": "x"})).is_ok());
    }

    #[test]
    fn empty_batch_and_bad_jsonrpc_version_return_invalid_request() {
        let empty = handle_message(&json!([])).unwrap();
        assert_eq!(empty["error"]["code"], -32600);
        let bad = handle_message(&json!({"jsonrpc": "1.0", "id": 1, "method": "ping"})).unwrap();
        assert_eq!(bad["error"]["code"], -32600);
    }

    #[test]
    fn status_tool_reports_server_and_config() {
        let v = tool_get_status().unwrap();
        assert_eq!(v["server"], SERVER_NAME);
        assert!(v["config"].is_object());
    }
}
