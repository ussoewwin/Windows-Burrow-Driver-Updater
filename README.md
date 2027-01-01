<p align="center">
  <img src="logo.png" alt="Windows Burrow Driver Updater" width="200" height="200" />
</p>

<h1 align="center">Windows Burrow Driver Updater</h1>

<p align="center">
  <strong>A fast, ad-free, open-source Windows device driver & runtime updater built in Rust.</strong>
</p>

<p align="center">
  <img src="https://img.shields.io/badge/Language-Rust-0EA5E9?style=flat-square&logo=rust&logoColor=white" alt="Rust" />
  <img src="https://img.shields.io/badge/Platform-Windows%2010%20%2F%2011%20(x64)-10B981?style=flat-square&logo=windows&logoColor=white" alt="Windows 10/11" />
  <img src="https://img.shields.io/badge/UI-Native%20egui%20(6%20Languages)-6366F1?style=flat-square" alt="egui 6 Languages" />
  <img src="https://img.shields.io/badge/License-MIT-F59E0B?style=flat-square" alt="MIT License" />
</p>

<p align="center">
  <a href="md/changelog.md"><strong>📋 Changelog</strong></a> &nbsp;•&nbsp;
  <a href="https://github.com/ussoewwin/Windows-Burrow-Driver-Updater/releases"><strong>🚀 Releases</strong></a>
</p>

---

## Overview

**Windows Burrow Driver Updater** is a lightweight, standalone native Windows utility written in Rust that detects installed hardware drivers, checks multiple official update sources, installs WHQL-signed driver packages safely, and provides built-in system diagnostics and repair tools — with **zero ads, zero telemetry, zero bundled software, and zero nag screens**.

---

## Usage Guide

### 1. Launch & Home Dashboard

Run `BurrowDriverUpdater.exe` (Administrator privileges are requested automatically via the embedded UAC manifest so driver installation, backup/restore, and repair tools work immediately).

<p align="center">
  <img src="png/01.png" alt="Home Dashboard" width="500" />
</p>

- **Top KPI Cards**: Shows detected driver count, available updates, verified Game DLL/Runtime status, and unplugged (ghost) PnP devices at a glance.
- **Left Sidebar**: Switch between **Scan / Update**, **Tools**, and **Settings**, view a live hardware snapshot (CPU / GPU / RAM), and confirm Administrator status.
- **View Update History** (top-right title bar): Open the chronological **Driver Update History** timeline modal from any screen to inspect past driver/runtime installations, rollbacks, and uninstallations (`%LOCALAPPDATA%\BurrowDriverUpdater\update_history.json`).
- Click the central emblem or **Scan** button to start scanning.

---

### 2. Multi-Source Driver Scan

<p align="center">
  <img src="png/02.png" alt="Scanning Progress" width="500" />
</p>

- Enumerates local PnP devices via Windows `SetupAPI` and checks updates across **Windows Update COM**, **Vendor Official APIs**, and **Microsoft Update Catalog** (2-stage HWID lookup with retry backoff).
- Real-time percentage and active query status are displayed on screen. Click **Stop** at any time to cancel a running scan.

---

### 3. Scan Results & Game Runtimes

<p align="center">
  <img src="png/03.png" alt="Scan Results and Game Runtimes" width="500" />
</p>

- Displays the total number of detected device drivers and game components, along with a direct **View Update History** link and **Rescan** button.
- Outdated drivers appear at the top with **Update Now** (batch update) or individual **Update** buttons.
- Under **Game Support**, missing or outdated runtimes (Visual C++ 2013/2015–2022, DirectX, .NET 8/9 Desktop Runtime, JDK, Vulkan, OpenAL, PhysX) can be installed or updated in one click via official Microsoft `winget` packages.
- Use the search icon (`🔍`) to filter drivers and runtimes by device name, provider, class, or INF filename.

---

### 4. Installed Drivers & Per-Device Actions (`•••`)

<p align="center">
  <img src="png/04.png" alt="Installed Drivers and Context Menu" width="500" />
</p>

Clicking the **`•••`** button on any driver row opens the per-device action menu:

| Action | Description |
|---|---|
| **Details** | Displays full driver metadata (Class, Provider, Version, Date, INF name, Digital Signature, Device ID, and Hardware IDs). |
| **Quick Repair** | Context-aware repair action matched to the device type (**Fix Network**, **Fix Audio**, **Fix Display**, or **Restart Device**). |
| **Roll Back** | Reverts the device driver to the previously installed version. |
| **Uninstall** | Removes the selected device driver package. |
| **Backup** | Exports a single-driver INF backup to your local backup directory. |
| **Ignore / Unignore Device** | Excludes the device from future update prompts (persisted in `config.json`). |
| **Export List** | Saves the full detected driver inventory as **TXT**, **CSV**, or **JSON**. |

---

### 5. Diagnostics, Repair & Maintenance Tools

<p align="center">
  <img src="png/05.png" alt="Diagnostics and Maintenance Tools" width="500" />
</p>

Open the **Tools** tab in the left sidebar to access 10 built-in utilities:

- **System Diagnostics & Repair**:
  - **Audio Service Repair**: Restarts and reconfigures `Audiosrv` / `AudioEndpointBuilder` and re-enables disabled audio endpoints.
  - **PnP Device Error Diagnostics**: Lists devices with non-zero `ConfigManagerErrorCode` and offers per-device re-enable/repair or full PnP rescan.
  - **Unplugged Device Cleanup**: Detects non-present stale PnP device records with one-click cleanup, a 6-option context menu per device, and a dedicated **Ignore as Unplugged Device** exclusion list.
  - **Network Stack Repair**: Flushes DNS, resets Winsock & TCP/IP, and re-enables disabled physical network adapters.
  - **Display Configuration Check**: Inspects display adapters, resolutions, and refresh rates and rescans display PnP nodes.
  - **Game Runtime DLL Check**: Verifies actual DLL presence in `System32` / `SysWOW64` and repairs missing packages.
- **Maintenance & Advanced Utilities**:
  - **Driver Backup & Restore**: Exports all third-party drivers (`pnputil /export-driver *`), restores saved backups, and creates/lists Windows System Restore Points (`srclient.dll`).
  - **Core Isolation (HVCI) Compatibility Check**: Detects unsigned or legacy drivers that block Memory Integrity and safely removes them after backup.
  - **Offline Update Package**: 3-step workflow (export `hardware_profile.json` offline → download WHQL packages online → batch install offline).
  - **Hardware Overview**: Displays OS, CPU, RAM, GPU, Motherboard, BIOS, Storage, and Physical Network Adapters.

---

### 6. Settings

<p align="center">
  <img src="png/06.png" alt="Settings" width="500" />
</p>

- **Language**: Switch instantaneously between Japanese, English, Simplified Chinese, Traditional Chinese, French, and Spanish.
- **Scan & Update Sources**: Enable or disable Windows Update Agent, Microsoft Update Catalog, Vendor Official APIs, and the **WHQL digitally signed drivers only** filter.
- **Safety & Backup**: Configure automatic System Restore Point creation (**disabled by default**), automatic driver backup before batch updates, and optional auto-reboot after updates complete.
- **Ignored Devices**: View the count of ignored devices and clear the ignore list in one click.

---

## Key Features

### 1. Native Hardware Discovery & Multi-Source Update Engine
- **Fast Native PnP Enumeration**: Uses Windows `SetupAPI` (`SetupDiGetClassDevsW` / `SetupDiEnumDeviceInfo`) with direct registry metadata lookup (`HKLM\SYSTEM\CurrentControlSet\Control\Class`), falling back automatically to CIM if needed.
- **3-Source Driver Matching**:
  - **Windows Update Agent (Native COM)**: Direct `IUpdateSession` / `IWindowsDriverUpdate` integration with strict Hardware ID matching.
  - **Vendor Official APIs**: Direct WHQL lookup for supported third-party hardware (NVIDIA GPU official driver service, AMD GPU official Adrenalin release feed, and **AMD Chipset Software** package updates via AMD's official chipset `VersionInfo.xml` manifest with SHA-256 verification).
  - **Microsoft Update Catalog**: Deterministic, deduplicated unique-HWID 2-stage fallback search (Specific HWID → Base `PCI\VEN_&DEV_` / `USB\VID_&PID_` / `HDAUDIO\FUNC_01&VEN_&DEV_` / `HID\VID_&PID_`) with polite concurrency and exponential backoff retry. Non-AMD chipset System-class PCI controllers (Intel, VIA, SiS, ASMedia) are matched by HWID even when currently bound to Microsoft generic INFs (`pci.inf` / `machine.inf`), while AMD chipsets use the separate **AMD Chipset Software** package check above.
- **Safe Silent Installation**: Downloads `.cab` / official packages, extracts via `expand.exe`, and installs cleanly via `pnputil.exe /add-driver ... /subdirs /install`.
- **Full User Control**: Per-device ignore list, optional post-update auto-reboot, and configurable System Restore Point creation (**disabled by default**, toggleable in Settings).

### 2. Game & Application Runtime Management
- Detects installed versions via the Windows Registry and updates cleanly through official **Microsoft `winget`** repositories:
  - Visual C++ Redistributable 2013 & 2015–2022 (x64 / x86)
  - DirectX End-User Runtime
  - .NET 8 / 9 Desktop Runtime (x64)
  - Java Development Kit 21 LTS / 25 (x64)
  - Vulkan Runtime, OpenAL, and NVIDIA PhysX

### 3. System Diagnostics, Repair & Maintenance Tools
- **Driver Backup & Restore**: Full timestamped third-party driver export (`pnputil /export-driver *`) with one-click restore, plus native Windows System Restore Point creation (`srclient.dll` `SRSetRestorePointW`).
- **Audio Service Repair**: Reconfigures and restarts `AudioEndpointBuilder` & `Audiosrv`, re-enables disabled audio endpoints, and triggers PnP rescan.
- **PnP Device Error Diagnostics**: Scans all devices reporting non-zero `ConfigManagerErrorCode` (Codes 1, 10, 12, 18, 19, 22, 28, 31, 39, 43, 45, 52, etc.) with per-device restart/re-enable actions.
- **Unplugged (Ghost) Device Cleanup**: Detects non-present stale PnP device records and removes them individually or in bulk.
- **Network Stack Repair**: Flushes DNS cache, resets Winsock catalog & TCP/IP stack, and re-enables disabled physical network adapters.
- **Display Configuration Check**: Inspects display adapters, active resolution, refresh rate, and rescans Monitor/Display PnP nodes.
- **Game Runtime DLL Check**: Verifies actual presence of critical DLLs (`d3dx9_43.dll`, `xinput1_3.dll`, `msvcp140.dll`, `vcruntime140.dll`, `vulkan-1.dll`, `OpenAL32.dll`, etc.) in `System32` / `SysWOW64` and repairs missing runtimes.
- **Core Isolation (HVCI) Compatibility Check**: Identifies unsigned or legacy third-party drivers blocking Memory Integrity and safely removes `oem*.inf` packages after automatic backup.
- **Offline Update Package Workflow**: Export a hardware profile JSON on an offline PC → download all required WHQL packages on an online PC → install offline via `pnputil`.
- **Hardware Overview**: Displays OS, CPU, RAM, GPU, Motherboard, BIOS, Storage, and Physical Network Adapters.

### 4. Multi-Language Support (6 Languages)
Switch languages instantly from **Settings** (persisted automatically):
- English
- 日本語 (Japanese)
- 简体中文 (Simplified Chinese)
- 繁體中文 (Traditional Chinese)
- Français (French)
- Español (Spanish)

---

## Architecture

```text
src/
├── main.rs            # Native GUI entrypoint & embedded icon loader
├── models.rs          # Core data structures & persistent AppConfig
├── driver_scanner.rs  # Native Windows SetupAPI PnP driver enumeration + CIM fallback
├── catalog.rs         # WUA COM + deduplicated MS Update Catalog engine with retry backoff
├── chipset_catalog.rs # Non-AMD chipset System PCI detection rules (HWID Catalog lookup)
├── vendor_catalog.rs  # 2-stage HWID normalization & vendor official API lookup
├── installer.rs       # .cab download/extraction, pnputil silent install & WUA installer
├── runtimes.rs        # Registry runtime detection & official winget updater
├── backup.rs          # pnputil driver backup/restore & native srclient.dll restore points
├── tools.rs           # Audio, Network, PnP Error, Ghost, Display, DLL, HVCI & Offline tools
├── i18n.rs            # 6-language localization tables
├── mcp.rs             # Built-in stdio MCP server for agent control (38 tools)
├── utils.rs           # Hidden process runner, elevation check, version & date normalization
└── ui/
    ├── mod.rs         # Application state & async worker event loop
    ├── theme.rs       # Deep Slate & Electric Cyan theme + CJK font loader
    └── views.rs       # Dashboard, Update List, 2-column Tools Grid & Settings views
```

---

## MCP Server (Agent Control)

### Overview

`BurrowDriverUpdater.exe` includes a built-in **Model Context Protocol (MCP)** server over stdio so agents can inspect and operate the updater programmatically. It exposes 38 tools covering driver scanning, update checks and installation, runtime management, backups and restore points, diagnostics and repair, HVCI checks, exports and offline driver packages. The server runs as a standalone process and reads the same `%LOCALAPPDATA%\BurrowDriverUpdater` configuration and update history as the GUI.

```text
BurrowDriverUpdater.exe --mcp
```

The server speaks newline-delimited JSON-RPC 2.0 (`initialize`, `tools/list`, `tools/call`, `ping`) — one JSON object per line on stdin/stdout, no `Content-Length` framing. Every tool returns its result as JSON text content in `result.content[0].text`; tool-level failures return `isError: true` with a message instead of crashing the server. Tool arguments are validated against the JSON Schema returned by `tools/list` (unknown arguments, wrong types, missing required fields, `minimum` and `enum` constraints are rejected).

### Client configuration

```json
{
  "mcpServers": {
    "burrow-driver-updater": {
      "command": "C:\\path\\to\\BurrowDriverUpdater.exe",
      "args": ["--mcp"]
    }
  }
}
```

### Usage

1. Add the server to an MCP client using the configuration above (or spawn `BurrowDriverUpdater.exe --mcp` directly and speak newline-delimited JSON-RPC over stdin/stdout).
2. Send `initialize`, then `notifications/initialized`:

```json
{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"my-agent","version":"1.0"}}}
{"jsonrpc":"2.0","method":"notifications/initialized"}
{"jsonrpc":"2.0","id":2,"method":"tools/list"}
```

3. Call a tool with `tools/call`. Read-only tools work without elevation:

```json
{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"get_status","arguments":{}}}
{"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"scan_drivers","arguments":{"class_filter":"Display","signed_only":true}}}
{"jsonrpc":"2.0","id":5,"method":"tools/call","params":{"name":"check_driver_updates","arguments":{"device_id":"PCI\\VEN_10DE&DEV_2D04&SUBSYS_53511462&REV_A1\\DC8CD6E5FC2DB04800"}}}
```

4. Privileged tools such as `install_driver_update` prompt for UAC approval when the server is not elevated (see **Elevation model** below).
5. Parse `result.content[0].text` as JSON. When `result.isError` is `true`, the text is an error message (for example a missing argument or a device that was not found). Device IDs are matched case-insensitively.

### Available tools (38)

- **Status & system**: `get_status`, `get_system_summary`
- **Drivers**: `scan_drivers`, `get_driver_details`, `check_driver_updates`, `install_driver_update`, `set_driver_ignored`
- **Runtimes**: `list_runtimes`, `install_runtime`
- **History & backups**: `get_update_history`, `list_backups`, `create_backup`, `restore_backup`, `delete_backup`, `backup_single_driver`, `rollback_driver`, `uninstall_driver`, `create_restore_point`, `list_restore_points`
- **Diagnostics & repair**: `list_ghost_devices`, `remove_ghost_device`, `set_ghost_device_ignored`, `remove_all_ghost_devices`, `list_error_devices`, `repair_error_device`, `rescan_pnp_devices`, `repair_audio`, `repair_network`, `list_display_modes`, `fix_display`, `check_missing_dlls`, `check_hvci`, `remove_hvci_driver`
- **Export / offline**: `export_driver_list`, `export_offline_profile`, `import_offline_profile`, `download_offline_packages`, `install_offline_packages`

### Elevation model

- The MCP server itself runs with the privileges of the agent host.
- Read-only tools (`get_status`, `scan_drivers`, `check_driver_updates`, `list_*`, `check_*`, `get_*`, `import_offline_profile`, `export_*`, `delete_backup`) plus config-only ignore tools (`set_driver_ignored`, `set_ghost_device_ignored`) and download-only `download_offline_packages` work without elevation.
- Tools that change drivers, services, backups, restore points or packages require administrator privileges. When the server is not elevated, it launches `BurrowDriverUpdater.exe --mcp-elevated <request.json> <response.json>` through a UAC prompt (`Start-Process -Verb RunAs -Wait`), waits for the elevated helper to finish, and returns its JSON result. Drivers, services and config are only modified after the user approves the UAC prompt.
- `install_driver_update`, `install_runtime`, `rollback_driver` and `uninstall_driver` record entries to `update_history.json` on success just like the GUI. Offline packages for a hardware profile follow `export_offline_profile` → `download_offline_packages` (online PC, Catalog + vendor official) → `install_offline_packages` (offline PC, elevated).

---

## Building from Source

### Prerequisites
- Windows 10 / 11 (x64)
- Rust toolchain (`rustc` / `cargo`, MSVC target `x86_64-pc-windows-msvc`)

### Build
```powershell
git clone https://github.com/ussoewwin/Windows-Burrow-Driver-Updater.git
cd Windows-Burrow-Driver-Updater
cargo build --release
```

The standalone executable is generated at:
```text
target\release\BurrowDriverUpdater.exe
```

> **Note**: The GUI requests administrator elevation through UAC at startup so driver installation, backup/restore, unplugged device cleanup, and system repair actions work out of the box. The MCP server mode (`--mcp`) starts without elevation so agent hosts can launch it, and elevates individual privileged tool calls through a UAC-approved helper process.

---

## Changelog

See [md/changelog.md](md/changelog.md) for the full release history and version details.

---

## License

This project is licensed under the [MIT License](LICENSE).
