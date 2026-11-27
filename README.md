# Task Manager for Linux

A replica of the Windows 11 Task Manager, written in Rust with [egui](https://github.com/emilk/egui).
It mirrors the Windows layout and behaviour (title-bar search, collapsible navigation pane,
command bar, heat-mapped process list, Performance graphs, and so on), and gets its data
from procfs, sysfs, netlink, systemd and Hyprland.

All icons are drawn in code and the UI font comes from your system, so no Microsoft
assets are included. If Segoe UI or Selawik is installed it is used; otherwise the app
falls back to Adwaita Sans (Inter), then Noto Sans.

## Pages

| Page | What it shows | Where the data comes from |
|---|---|---|
| **Processes** | Apps / Background processes / System processes, grouped like Windows (e.g. `Spotify (10)`), with heat-mapped CPU, Memory, Disk, Network, GPU, GPU engine, Power usage and Power usage trend columns | `/proc`, cgroups, `.desktop` files, Hyprland IPC, DRM fdinfo, `NETLINK_SOCK_DIAG` |
| **Performance** | CPU (overall or per logical processor, kernel times), Memory (with composition bar), each Disk, each Ethernet/Wi‑Fi adapter, each GPU (per-engine graphs, shared/dedicated memory) | `/proc/stat`, `/proc/meminfo`, `/proc/diskstats`, `/sys/class/net`, `iw`, `/sys/class/drm`, udev SMBIOS data |
| **App history** | CPU time, network and disk usage accumulated per app (persisted) | collected while Task Manager runs |
| **Startup apps** | XDG autostart entries and Hyprland `exec-once` lines, with Enable/Disable, startup impact and "Last BIOS time" | `~/.config/autostart`, `/etc/xdg/autostart`, `hyprland.conf` (+ `source =` files), `systemd-analyze` |
| **Users** | Signed-in users with their processes and resource usage | logind |
| **Details** | Every process (plus *System Idle Process*), with 27 selectable columns, priority, affinity, end process tree | `/proc` |
| **Services** | All systemd system and user services, with Start/Stop/Restart | `systemctl` (polkit prompts for system units) |
| **Settings** | Theme (light/dark/system), default page, real-time update speed (High/Normal/Low/Paused), window options | stored with eframe persistence |

### Windows behaviour, translated to Linux

| Windows | Here |
|---|---|
| Apps (have a window) | processes owning a Hyprland window; on other desktops, processes with a visible `.desktop` entry |
| Windows processes | root/system-user processes and kernel threads (`System`, `System interrupts`) |
| File description | `.desktop` *Name*, or the systemd unit *Description* |
| End task | `SIGTERM`, then `SIGKILL` if the process is still running 4 s later |
| End process tree | `SIGKILL` to the process and all its descendants |
| Efficiency mode | nice 19 + idle I/O class (turning it off can need polkit approval) |
| Set priority | `setpriority`, falling back to `pkexec renice` |
| Set affinity | `sched_setaffinity` on every thread |
| Run new task | `sh -c …` (or `xdg-open` for files/URLs); "administrative privileges" uses `pkexec` |
| Switch to | `hyprctl dispatch focuswindow` via the IPC socket |
| Startup → Disable | XDG: writes `Hidden=true` to an override in `~/.config/autostart`; Hyprland: comments the line with a `#[task-manager disabled]` marker (only files under `~/.config`) |

Keyboard shortcuts: `Ctrl+F`/`Ctrl+E` search, `Esc` clears the search, `Del` ends the selected task,
`F5` refreshes, `Ctrl+Tab`/`Ctrl+Shift+Tab` switch pages. Right-click column headers to choose columns.

## Build and install

Needs a Rust toolchain (`cargo`). Then:

```bash
./install.sh
```

This builds a release binary and installs it for your user only, with no root needed:
the binary goes to `~/.local/bin`, the launcher entry to `~/.local/share/applications`,
and the icon to `~/.local/share/icons`. "Task Manager" then shows up in your app launcher.

To remove it:

```bash
./install.sh --uninstall
```

To run it without installing:

```bash
cargo run --release
```

## Notes and limits

- Per-process **network** usage counts TCP traffic only: the kernel exposes byte counters
  per TCP socket, but UDP and QUIC traffic can't be attributed to a process without root or eBPF.
- Per-process **disk**, **GPU** and network columns are only visible for your own processes
  unless you run as root. That is a kernel permission rule.
- GPU utilization uses DRM fdinfo (Intel i915/xe, AMD amdgpu, and others) plus
  `gpu_busy_percent` on AMD. The NVIDIA proprietary driver doesn't expose fdinfo engine data.
