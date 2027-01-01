# Changelog

All notable changes to **Windows Burrow Driver Updater** will be documented in this file.

---

## v1.0.5 (2027-01-01)

MCP server fixes and expansion to 38 tools, chipset update detection for AMD and other vendors, update-history reliability, project rename and UI polish after the published v1.0.4 release binary.

- **Release Notes**: [v1.0.5 Release Notes](https://github.com/ussoewwin/Windows-Burrow-Driver-Updater/releases/tag/v1.0.5)

### Highlights
- **MCP Argument Validation Fixes**: Every `tools/call` now validates its arguments against the `tools/list` JSON Schemas before dispatch (`validate_tool_arguments`), rejecting non-object arguments, missing `required` fields, unknown properties, wrong types (`string`/`boolean`/`integer`), values below `minimum` and disallowed `enum` values. Failures return tool errors (`isError: true`) with a specific message instead of running the tool with bad arguments; the same validation now runs inside `--mcp-elevated` helpers too.
- **MCP Case-Insensitive ID Matching Fixes**: `device_id` filters and lookups use `eq_ignore_ascii_case` in `check_driver_updates`, `get_driver_details`, `install_driver_update` and `find_driver_by_id` (used by `backup_single_driver`, `rollback_driver`, `uninstall_driver`), and `install_runtime` matches `winget_id` case-insensitively.
- **MCP Surface Expanded from 34 to 38 Tools**: Added `set_driver_ignored` (`device_id`, `ignored`; non-elevated config update, validates the device exists), `set_ghost_device_ignored` (`instance_id`, `ignored`; non-elevated), `remove_all_ghost_devices` (skips `ignored_ghost_device_ids` like GUI Clean All; requires admin/UAC) and `download_offline_packages` (`path`, optional `output_dir`; completes the offline step between `export_offline_profile` and `install_offline_packages` by checking Catalog + vendor official sources with Windows Update disabled and downloading packages only, without elevation).
- **MCP Chipset Row Support**: `scan_drivers`, `get_driver_details`, `check_driver_updates` and `install_driver_update` support the AMD Chipset Software package row (`device_class` `Chipset`, `device_id` `AMD\CHIPSET_SOFTWARE\PACKAGE`).
- **MCP History and Output Parity with GUI**: `install_driver_update` (also honors `auto_restore_point` before install), `install_runtime`, `rollback_driver` and `uninstall_driver` now write GUI-shaped entries to `update_history.json` on success and return a `history_recorded` flag. `get_status` includes sorted `ignored_device_ids` and `ignored_ghost_device_ids` arrays; `list_ghost_devices` returns `active_count`, `ignored_count` and a per-device `ignored` flag.
- **MCP Metadata and Guard Alignment**: Renamed `serverInfo` (`name` `driver-updater` → `burrow-driver-updater`, `title` `BurrowDriverUpdater`), updated `initialize` `instructions` and tool descriptions to describe the current sources, chipset row, ignore tools, offline workflow and history behavior, aligned `idempotentHint` with `readOnlyHint`, and verified `requires_elevation` covers all 17 privileged tools. Package bundle rows are excluded from per-device backup/rollback/uninstall/restart actions in the GUI context menu and guarded in `src/backup.rs` and MCP `find_driver_by_id`.
- **AMD Chipset Software Package Updates**: Added a dedicated package check comparing the installed `DisplayVersion` from the uninstall registry against AMD's official `VersionInfo.xml` (`Version` plus SHA-256 `Checksum`). Downloads must have the `MZ` PE header and match the official SHA-256 (with `Referer: https://www.amd.com/`) and run with `/S`. Installation waits for child installer processes to finish and verifies the installed registry version, fixing the false `exit code: Some(2)` failure where AMD's outer wrapper exited early while the inner installer completed successfully.
- **Non-AMD Chipset HWID Matching**: Added `src/chipset_catalog.rs` so Intel, VIA, SiS and ASMedia System-class PCI controllers are matched by Hardware ID against Microsoft Update Catalog even when bound to Microsoft generic INFs (`pci.inf` / `machine.inf`), while keeping AMD's package path and all non-target skip rules unchanged.
- **Update History Modal and Cross-Process Sync**: The history modal reloads `update_history.json` on open, history writes append onto the current file rather than a stale in-memory list so GUI and MCP do not overwrite each other, and unfinished AMD chipset installs that finish in the background are reconciled from verified pre/post versions (deduplicated).
- **Project Rename to BurrowDriverUpdater**: Renamed project, crate, executable and manifest to `BurrowDriverUpdater` after the published v1.0.4 binary. App data now lives under `%LOCALAPPDATA%\BurrowDriverUpdater` (`config.json`, `update_history.json` and default backup/download folders; `load_config` reads this path directly without auto-copying old `%LOCALAPPDATA%\DriverUpdater` files), elevated helper files use `BurrowDriverUpdaterMcp`, and the default restore point description uses `BurrowDriverUpdater`. The v1.0.5 release asset is `BurrowDriverUpdater.exe` (replacing the older `DriverUpdater.exe` asset).
- **UI, Font and Layout Fixes after Published v1.0.4 Binary**: Fixed KPI card clipping and CJK font selection, sidebar app-name wrapping, CJK font consistency, Rescan button styling and close glyph, dark styling for remaining widgets, and flattened ghost-row layout and IDs. Refreshed README screenshots (`png/01.png`–`png/06.png`) and added/updated README MCP documentation and the 38-tool list.
- **Version 1.0.5 and Verification**: Updated `Cargo.toml` (`1.0.5`) and `app.manifest` (`1.0.5.0`); `cargo test` 26 passed / 0 failed with zero compiler warnings; release binary `BurrowDriverUpdater.exe` (`11,701,760` bytes).

---

## v1.0.4 (2026-12-21)

Built-in Model Context Protocol (MCP) server for agent control.

- **Release Notes**: [v1.0.4 Release Notes](https://github.com/ussoewwin/Windows-Burrow-Driver-Updater/releases/tag/v1.0.4)

### Highlights
- **Built-in MCP Server (`--mcp`)**: Added a stdio JSON-RPC 2.0 Model Context Protocol server (`src/mcp.rs`) supporting `initialize`, `tools/list`, `tools/call`, `ping`, resource/prompt list stubs and structured tool error results.
- **34 Agent Tools**: Status and system (`get_status`, `get_system_summary`), drivers (`scan_drivers`, `get_driver_details`, `check_driver_updates`, `install_driver_update`), runtimes (`list_runtimes`, `install_runtime`), history, backups and restore points, diagnostics and repair (ghost devices, error devices, audio, network, display, missing DLLs, HVCI), and export/offline profile tools.
- **Elevation Model**: Changed `app.manifest` to `asInvoker`; the GUI requests administrator elevation at startup via UAC, while `--mcp` runs with the host's privileges and executes privileged tool calls through a UAC-approved `--mcp-elevated` helper process that returns JSON results.
- **Documentation**: Added an MCP Server section to README covering client configuration, the 34-tool surface and the elevation model.

---

## v1.0.3 (2026-12-17)

AMD driver update installation reliability, toast banner layout, and UI freeze fixes.

- **Release Notes**: [v1.0.3 Release Notes](https://github.com/ussoewwin/Windows-Burrow-Driver-Updater/releases/tag/v1.0.3)

### Fixes & Improvements
- **AMD Driver Download Referer**: Added the `Referer: https://www.amd.com/` header for `drivers.amd.com` downloads so AMD returns the actual installer (`application/octet-stream`, PE `MZ`) instead of the "Download Not Complete" HTML page with HTTP 200.
- **AMD Silent Install Arguments**: Run AMD official installers with `-INSTALL` instead of the generic NSIS-style switches.
- **Executable Validation**: Verify downloaded `.exe` files start with the `MZ` PE signature before execution and return a clear error when an HTML/error page was saved instead.
- **Toast Banner Layout**: Constrained the toast banner width and truncated long messages to a single line (full text on hover) so long error paths no longer expand the egui panel width and shift the Scan/Results layout off-screen.
- **UI Freeze During Display Driver Installation**: Replaced continuous busy-state repainting with event-driven repaints via `EventSender` (wakes egui on every worker event; continuous repaint only during active scans), so OpenGL `SwapBuffers` is not called while the active display driver is being replaced.

---

## v1.0.2 (2026-12-16)

Localization completeness, version metadata alignment, and AMD official driver detection.

- **Release Notes**: [v1.0.2 Release Notes](https://github.com/ussoewwin/Windows-Burrow-Driver-Updater/releases/tag/v1.0.2)

### Fixes & Improvements
- **Complete 6-Language Localization**: Filled all missing Simplified Chinese, Traditional Chinese, French, and Spanish translations so all 6 languages cover the same 201 UI keys, and localized hardcoded tool subtitles, system info labels, settings paths, driver detail fields, progress titles, and toast messages.
- **Language-Independent Busy State**: Replaced title-prefix string checks with explicit `scan_active` / `batch_install_active` state flags so localized titles no longer affect scan or batch-update behavior.
- **Version Metadata Alignment**: Unified `Cargo.toml`, `Cargo.lock`, `app.manifest`, window title, sidebar version display, and executable version resources to 1.0.1.
- **AMD Official Driver Detection**: Added AMD vendor official lookup from the latest AMD Software: Adrenalin Edition release notes and drivers page with branch-aware driver-store version comparison, WHQL filtering, and exclusion of legacy Polaris/Vega/RX 400-500 series GPUs.

---

## v1.0.1 (2026-12-01)

Bug fixes and accuracy improvements across hardware scanning, driver rollback, offline packaging, runtime detection, and vendor API lookup.

- **Release Notes**: [v1.0.1 Release Notes](https://github.com/ussoewwin/Windows-Burrow-Driver-Updater/releases/tag/v1.0.1)

### Fixes & Improvements
- **Real Signature & Device Error Code Detection**: Retrieve actual PnP `problem_code` via `CM_Get_DevNode_Status` and verify driver digital signatures in parallel with SetupAPI enumeration so HVCI unsigned checks and device details reflect real system state.
- **Native Driver Rollback & Safe Fallback**: Implemented Windows `newdev.dll` (`DiRollbackDriver`) rollback and restricted fallback restoration strictly to backups matching the target device.
- **Offline Update Package Workflow**: Added non-blocking background enumeration in Step 1 when un-scanned, enabled Vendor Official `.exe` downloads (`silent_args.txt`) in Step 2, and updated Step 3 to install both INF drivers and vendor `.exe` packages.
- **WHQL-Only Setting Integration**: Connected `whql_only` configuration to NVIDIA Official API (`isWHQL=1/0`, `beta=0`) and Microsoft Update Catalog filtering.
- **JDK 21 / 25 Detection Accuracy**: Restricted JDK detection to `JDK` / `Development Kit` entries (excluding JRE) with matching major version `21` or `25`.
- **HVCI Diagnostics List Refresh**: Automatically remove uninstalled `oem*.inf` drivers from the HVCI issue list upon completion.
- **Settings UI Readability**: Improved checkbox label contrast (`TEXT_PRIMARY`) in the Settings view.
- **x86-Only Catalog Package Exclusion**: Filtered out 32-bit/x86-only packages lacking `x64` / `amd64` / `64-bit` identifiers from Microsoft Update Catalog results.
- **NVIDIA Product Family Lookup**: Dynamically select GeForce Game Ready, RTX / Quadro Workstation, or Data Center / Tesla endpoints based on the detected GPU instead of a fixed ID.
- **Single-Click Scan Responsiveness**: Prevented the silent startup ghost-device scan (`GhostDevicesLoaded`) from clearing active scan state and scheduled an immediate UI repaint on busy transitions so clicking **Scan** starts reliably on the first click.

---

## v1.0.0 (2026-11-30)

Initial public release of **Windows Burrow Driver Updater** — a fast, ad-free, open-source Windows device driver & runtime updater built in Rust.

- **Release Notes**: [v1.0.0 Release Notes](https://github.com/ussoewwin/Windows-Burrow-Driver-Updater/releases/tag/v1.0.0)

### Highlights
- Native Windows `SetupAPI` PnP hardware discovery with 3-source update matching (Windows Update COM, Vendor Official APIs, Microsoft Update Catalog 2-stage HWID lookup) and safe WHQL installation via `pnputil`.
- Game & application runtime management via official Microsoft `winget` (Visual C++, DirectX, .NET 8/9, JDK, Vulkan, OpenAL, PhysX).
- Per-device `•••` context menu (Details, device-specific quick repair, Roll Back, Uninstall, Single-driver Backup, Ignore/Unignore, Export List in TXT/CSV/JSON).
- Persistent **Driver Update History** timeline modal (`update_history.json`).
- 10 built-in diagnostics, repair, and maintenance utilities (Audio, PnP Device Errors, Unplugged Device Cleanup with dedicated ignore list, Network Stack, Display, Game DLLs, Driver Backup & System Restore Points, HVCI Compatibility, Offline Update Package, Hardware Overview).
- 6-language UI (English, Japanese, Simplified Chinese, Traditional Chinese, French, Spanish) with embedded `requireAdministrator` UAC manifest.
