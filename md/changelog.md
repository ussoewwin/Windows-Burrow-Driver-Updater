# Changelog

All notable changes to **Windows Burrow Driver Updater** will be documented in this file.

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
