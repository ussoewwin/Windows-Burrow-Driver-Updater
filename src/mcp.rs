use crate::backup;
use crate::catalog;
use crate::driver_scanner;
use crate::i18n;
use crate::installer;
use crate::models::{AppConfig, DriverInfo, DriverStatus};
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
        "instructions": "BurrowDriverUpdater MCP server. Inspect with get_status, get_system_summary, scan_drivers, check_driver_updates, list_runtimes, list_backups, list_restore_points, list_ghost_devices, list_error_devices, list_display_modes, check_missing_dlls and check_hvci. Act with install_driver_update, install_runtime, backup/restore/rollback/uninstall tools and the diagnostic repair tools. Operations that change drivers or services require administrator privileges; when the server is not elevated, they are executed through an elevated helper and a Windows UAC prompt appears."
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
            "idempotentHint": false,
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
            "Enumerate installed PnP device drivers (SetupAPI native scan). Returns installed version, date, provider, INF, device id, hardware ids, signature state and problem code. Optional filters reduce the result size.",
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
            "Return the full record of one installed device driver by device_id (hardware scan only; does not query updates).",
            schema(
                json!({"device_id": {"type": "string", "description": "Device instance id from scan_drivers."}}),
                &["device_id"],
            ),
            true,
            false,
        ),
        tool_def(
            "install_driver_update",
            "Download and install the pending update for one device (identified by device_id). Refreshes the update candidate first if needed, then installs it using the configured update sources. Requires administrator privileges (UAC prompt when not elevated).",
            schema(
                json!({"device_id": {"type": "string", "description": "Device instance id from scan_drivers / check_driver_updates."}}),
                &["device_id"],
            ),
            false,
            true,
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
            "Install or update one known runtime via winget. Specify runtime_id (from list_runtimes, e.g. vcredist_x64) or winget_id. Requires administrator privileges.",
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
            "List unplugged/ghost PnP device records (Status Unknown, not present).",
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
            "Export a hardware/driver profile JSON for offline driver updating via the Microsoft Update Catalog.",
            schema(
                json!({"output_path": {"type": "string", "description": "Optional output JSON path. Defaults to the Exports folder under the app data directory."}}),
                &[],
            ),
            false,
            false,
        ),
        tool_def(
            "import_offline_profile",
            "Read and summarize an offline hardware profile JSON exported by export_offline_profile.",
            schema(
                json!({"path": {"type": "string", "description": "Path to hardware_profile.json."}}),
                &["path"],
            ),
            true,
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
            "skipped_update_count": cfg.skipped_update_ids.len()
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
    let devices = tools::scan_ghost_devices()?;
    Ok(json!({"count": devices.len(), "devices": devices}))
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

fn tool_install_driver_update(args: &Value) -> Result<Value, String> {
    require_elevated()?;
    let device_id = require_str(args, "device_id")?;
    let cfg = utils::load_config();
    let drivers = driver_scanner::scan_local_drivers(&cfg)?;
    let mut target = drivers
        .into_iter()
        .find(|d| d.device_id.eq_ignore_ascii_case(device_id))
        .ok_or_else(|| format!("Device not found: {device_id}"))?;
    if target.update.is_none() {
        let cancel = Arc::new(AtomicBool::new(false));
        let mut one = vec![target.clone()];
        catalog::check_updates_for_drivers(&mut one, &cfg, &cancel, lang_for(&cfg), |_, _| {});
        target = one.remove(0);
    }
    if target.update.is_none() {
        return Err(format!(
            "No update candidate is available for device: {device_id}"
        ));
    }
    let cancel = Arc::new(AtomicBool::new(false));
    let message = installer::install_driver_update(&target, &cfg, &cancel, |_, _| {})?;
    Ok(json!({
        "device_id": device_id,
        "device_name": target.device_name,
        "update_version": target.update.as_ref().map(|u| u.version.clone()),
        "message": message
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
    Ok(json!({
        "runtime_id": target.id,
        "winget_id": target.winget_id,
        "name": target.name,
        "message": message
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
    Ok(json!({"device_id": device_id, "device_name": drv.device_name, "message": message}))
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
    Ok(json!({"device_id": device_id, "device_name": drv.device_name, "message": message}))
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
        }
        assert!(defs.len() >= 30);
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
