# LaiShell

An extensible, Vim-keybind desktop shell and configurable top bar for **Hyprland**, built in **Rust + GTK4 (`gtk4-rs` + `gtk4-layer-shell`)** and packaged as a **Nix flake**.

On NixOS, the Home Manager module translates your Nix settings into a portable `~/.config/laishell/config.yaml` — so the binary has zero NixOS lock-in and works identically on any Linux distribution.

> **Renamed from vim-shell.** The binary is now `laishell` and settings live in `~/.config/laishell/`. An existing `~/.config/vim-shell/` keeps being used until a `~/.config/laishell/` exists, and the Nix flake still accepts the old `vim-shell` package / Home Manager module names and `programs.vim-shell` options (with a rename warning).

---

## Features

- **Modal Vim Command Mode (`Super + Space`)**:
  - **Leader (`LEADER`)** which-key overview with single-key chords: sections (Find & launch, Connections & devices, System, Development, Look, Session, then custom modules and shortcuts) flow into balanced columns (`leader_columns`, fewer on narrow screens) of compact rows showing key, icon, name and a one-line description
  - **Normal (`NORMAL`)** list/grid navigation (`j`/`k`, counts like `5j`, `gg`, `G`, `Ctrl-d`/`Ctrl-u`, `h`/`l`, `Enter`, `t`/`Space`, `d`, `r`, `Esc`) and **EasyMotion-style jumps (`JUMP`)**: press `m` and every item on screen gets a one- or two-key label (nearest items get the shortest); type it to move there, `Esc` cancels
  - **Command overview (`HELP`)**: press `?` in any module (or on an empty search bar) for a card listing everything that page offers: its shortcut keys, the keys its rows respond to, every `:` command that reaches it (with its leader key and aliases) and the keys that work everywhere; `j`/`k` scroll, `Esc` or `?` closes
  - **Fuzzy Filter & Calculator (`FILTER`)** via `/` across every module — plus live inline math evaluation in the App Launcher (`2 + 2`, `sqrt(144)`, `0xff + 1`, `=pi*2`, press `Enter` to copy)
  - **Ex-Command Line (`COMMAND`)** via `:` (including directly from the App Launcher!) with **live autocompletion list** (`Tab` / `↑` / `↓` / `Ctrl-n/p`), single-key module shortcuts (`:w`, `:b`, `:s`, `:d`, `:p`, `:t`, `:x`), and value-setting commands (`:vol 50`, `:vol +5`, `:mute`, `:mic mute`, `:sink headphones`, `:source headset`, `:bright 70`, `:bright +10`, `:scale 1.5`, `:rotate 90`, `:vrr fullscreen`, `:dpms off`, `:mirror off` (or `:unmirror`), `:wifi on|off`, `:bt on|off`, `:wall random`, `:weather train|window|bridge|fjord|harbor|tarn|auto|preview <preset|live>`, `:theme tokyo-night`, `:hyprland gaming`, `:calc 2^10`, `:timer 25m focus`, `:sw lap`, `:fw <window>`, `:movews DP-2` (or `next`/`prev`), `:run <app>` (or just type an app name after `:` — anything that is not a command opens the launcher searching for it), `:docker <start|stop|restart|toggle|pause|unpause|kill|logs|shell|inspect|rm> <container>`, `:docker run|pull|prune …`, `:compose <up|start|stop|restart|pull|logs|down|down-v> <project>` (names are completed; `:c` and `:dk` are short for `:docker`, `:dc` for `:compose`), `:power <power-saver|balanced|performance|cycle>`, `:lock`, `:sleep`, `:reboot`, `:shutdown`, `:reload`)
  - **Inline Prompts & Confirmations**: masked Wi-Fi password entry, and a y/N confirmation dialog before destructive actions (only `y` confirms; `Enter`, `n` and `Esc` answer No)
- **Built-in Modules**:
  - `a` / `Space` — **GNOME-Style App Launcher & Calculator**: full-screen overlay that fits the monitor it opens on (one fixed content width for every view: 1120px, or `overlay_width`; narrower monitors shrink it) with an inline pill search bar, 56px icon grid with as many columns as fit (8 on laptop-size screens, up to 16; `app_grid_columns` to fix it) (`h`/`j`/`k`/`l` or arrow keys, or `apps_grid: false` for list mode), XDG `.desktop` discovery, frecency ranking, live calculator hero banner (`Enter` copies to clipboard), and instant `:` command entry Now-playing cards with album art and progress sit at the bottom (`Ctrl-t` focuses them: `←/→` choose, `Enter` play/pause, `,` `.` previous/next, `[` `]` seek).
  - `n` — **Wi-Fi**: NetworkManager (`nmcli`) radio toggle, scan, connect with inline password prompt, disconnect/forget, plus a **VPN** submenu (OpenVPN, WireGuard and other NetworkManager VPNs: connect/disconnect with password prompt, `t` toggles autoconnect, `d` removes, import `.ovpn` / `.conf` files)
  - `b` — **Bluetooth**: BlueZ (`bluetoothctl`) power toggle, discovery scan, pair/trust/connect/disconnect/remove, battery level
  - `v` — **Audio & Devices**: PipeWire/WirePlumber (`wpctl` + `pw-dump`) output sinks & input sources (`Enter` set default, `h`/`l` volume, `Space` mute), output/input port switching (`Speakers` ↔ `Headphones`, `Internal Mic` ↔ `Headset Mic`), hardware card profile picker (HDMI, Duplex, Pro Audio, Bluetooth A2DP/HFP), plus MPRIS (`playerctl`) media controls
  - `d` — **Display Settings**: per-monitor settings menu (`Enter` on any monitor) with full Resolution & Refresh Rate picker, HiDPI Scale picker, Rotation, Position & Mirroring picker (with "Stop mirroring" while a screen mirrors another), DPMS screen power, Enable/Disable, Reset, global Adaptive Sync (VRR), multi-monitor layouts, and `brightnessctl` screen brightness presets
  - `W` — **Improved Wallpaper Engine**: **live weather-reactive wallpapers** (`e`, `:weather`, `laishell wallpaper weather …`): six built-in animated 320×180 pixel-art scenes — three **Pixel Train** scenes (**Journey** cruising 5 seasonal biomes through stone tunnels with landmarks like Mt. Fuji, Statue of Liberty & Eiffel Tower; **Window Seat** cozy carriage POV with steaming tea, tangerines, window raindrops & frost; **Viaduct** scenic iron-truss bridge & lakeside station) plus three Nordic scenes (**Fjord**, **Harbor**, **Tarn**) — all driven by Open-Meteo weather, real calendar seasons, and astronomical NOAA sun/moon lighting (clouds, Milky Way, rainbows, rain + splashes, snow accumulation, forked lightning, fog, freezing ice at ≤ −4 °C, chimney smoke at ≤ 6 °C, mirror-rippled water; respects `animation_mode: auto` on battery/Power saver) **plus** weather-based **Collection Auto-Switch** (`wallpaper.weather.rules` or condition-named folders like `rain/`, `snow/`, `clear_night/`) and live hourly/preset previews; **wallhaven.cc search** (`:wh <query>`, or the Search row): results as a preview grid, `Enter` downloads into `<wallpaper dir>/wallhaven` and applies, `Space` opens the page, "More results" pages on (`wallpaper.wallhaven` for categories, purity, minimum resolution, API key); three-column grid of large 16:9 previews supporting both folder-packs (`<pack>/<name>/wallpaper.{png,mp4}`) and flat image/video files, static wallpapers drawn by the shell itself with a random transition on every change (`wallpaper.transition`: fade, zoom, circle, wipe, blinds, tiles, push, `random` or `none`; `hyprpaper` when the daemon isn't running) + animated (`mpvpaper`) playback, AC-power- and Power-saver-aware `auto` mode, `d` deletes a wallpaper from disk (after a y/N confirm), `Random` shuffle, and **rapid fire** (`f`, `:wallpaper rapid`, `laishell wallpaper rapid-fire`): five seconds of random wallpapers with quick transitions, landing on the last one
  - `t` — **Live Themes**: palette-preview cards for built-in presets (`laios`, `catppuccin-mocha`, `tokyo-night`, `nord`, `rose-pine`, `gruvbox-dark`, `kanagawa`, `dracula`, `onedark`, `solarized-dark/light`, `everforest`, `ayu-mirage`, `github-dark`, `night-owl`, `monokai`, `oxocarbon`, `material-ocean`, `synthwave`, `scrumdapp`), a `pywal` theme whose colours are generated from the current wallpaper every time it changes and applied live (no pywal needed; if you run `wal` yourself, its newer `~/.cache/wal/colors.json` is used instead), custom YAML themes, `~/.config/laishell/custom.css`, and an optional `on_theme_change` shell hook
  - `h` — **Hyprland** (`:hyprland <profile>`, `:hyprland default`, `:hyprland reload`): switch Hyprland config profiles on the fly. A profile is a `.lua` (or `.conf`) file in `~/.config/hypr/profiles/` holding only what differs from your main config (the first comment line is its description); `Enter` switches, `l` edits it in `$EDITOR`, `d` deletes, `n` creates one, `r` reloads Hyprland, `o` opens the folder. laishell writes `~/.config/hypr/laishell.lua` (the active profile, then theme colours) and reloads Hyprland, so nothing from the previous profile stays behind; load it by adding the include line the page shows to the end of `hyprland.lua` (Enter copies it). Hyprland's active/inactive borders, group borders, group bar and shadow follow the laishell theme (`hyprland.sync_theme`, toggled on the page; `hyprland.sync_rounding` also copies the corner radius). Without the include line profiles are applied live until the next reload, and theme colours are sent again after every reload
  - **Lock & Idle** (Settings › Lock & idle, or `:idle` / `:caffeine`): auto lock on/off, time until lock, screen off and suspend timers, lock before sleep, "keep awake", plus the lockscreen background, blur, dim, grace period, clock format and fingerprint unlock; `Enter`/`Space` toggles or steps, `h`/`l` change values, changes apply immediately
  - `o` — **Settings**: one page per group of settings, listed under what they belong to: the bar (Bar, Size & spacing, Widgets), the overlay (Overlay, Keybinds) and the modules (Applications, Lock & idle, Power) (`Enter` opens a page, `d` on the menu resets that group, `Esc` goes back). **Bar**: on/off, top or bottom, islands or full width, reserve space, above/below windows. **Size & spacing**: height, widget spacing, edge and side gaps. **Widgets**: place bar widgets on the left, center or right (`h`/`l` change side, `J`/`K` reorder, `d` removes, `Enter` adds a hidden one). **Overlay**: relative line numbers and content width, for every module, plus **Motion**: the open animation (Off, Fade, Rise, Zoom, Drop, Focus; it plays backwards on close), the switch animation between modules, pages and tabs (Off, Fade, Slide, Lift, Zoom, Blur; direction-aware, so going back reverses it) and their speed (Fast, Normal, Relaxed); `vim.open_animation`, `vim.switch_animation` and `vim.animation_speed` in `config.yaml`, and all off when GTK animations are disabled. **Applications**: launcher grid/list and columns. **Power**: the power settings of the `x` module (see below). **Keybinds**: change any module's leader key (`Enter`, taking a key from another module swaps them, `d` restores the built-in one) and add shortcuts that run any `:` command from a leader key and/or a global hotkey such as `SUPER + SHIFT + V`, which laishell registers with Hyprland at runtime (`keybinds:` in `config.yaml`). Changes are saved per group in `overrides.yaml` (next to `config.yaml`: `settings: { bar: …, apps: …, lock: … }`; the older flat layout still loads), win over `config.yaml` and apply immediately ("Reset to config.yaml" at the bottom of a page forgets that group, "Reset everything" on the menu forgets all)
  - `k` — **Clock & Timers** (`:timer 25m focus`, `:sw start|stop|lap|reset`): the local time with date, ISO week and day of the year, plus UTC and Unix time (`Enter` copies). Any number of countdown timers (`5m`, `1h30m`, `90s`, `10:00`, optionally with a name; quick-start presets from `clock.timer_presets`): `Space` pauses/resumes, `l`/`h` add or take off a minute, `d` removes. A stopwatch with laps (`Space` start/pause, `l` lap, `d` reset; fastest and slowest lap marked). Timers keep running while the overlay is closed and ring with a notification, a sound (`clock.sound`) and an optional `clock.on_timer_done` hook; the `timer` bar widget shows the next one
  - `x` — **Power & Lock**: system power mode switcher (**Power saver**, **Balanced**, **Performance** via `powerprofilesctl` with `/sys/firmware/acpi/platform_profile` fallback, live-synced over system D-Bus; `p` cycles, `h`/`l` step, `:power <mode|cycle>`) plus Lock (`laishell lock`), Suspend, Hibernate, Logout, Reboot, Shutdown. While **Power saver** is active and `power.adapt_shell` is on (default), the shell automatically pauses `animation_mode: auto` live wallpapers, skips overlay/wallpaper/theme/lockscreen animations and slows background polling; an optional `power.on_profile_change` hook runs on every switch. Its **Settings** section (also shown as the Power page of `o` Settings): "Adapt shell to power saver" (`power.adapt_shell` in `config.yaml`) and keep running with the lid closed (holds a logind `handle-lid-switch` inhibitor, so closing the lid no longer suspends; `idle.ignore_lid` in `config.yaml`), saved like other settings in `overrides.yaml`
  - `e` — **Emoji Board**: category tabs (`Tab` / `Shift-Tab`) for every emoji group, Unicode symbols and 600+ text emoticons (kaomoji) grouped by mood (happy, love, sad, angry, table flips, animals, food, fighting, work & computers…); search spans everything with exact matches first, `Enter` copies and closes
  - `s` — **Screenshot** (`:screenshot [region|window|screen|all]`, `laishell screenshot [mode]`): the overlay closes, every screen is captured at once (`grim`) and shown frozen, with a mode bar on the focused screen: `r` drag a region, `w` click a window, `s` click a screen, `a` take all screens, `Enter` picks what is under the pointer, `Esc` or a right click cancels. The pick is copied to the clipboard and saved as a PNG in `~/Pictures/Screenshots` (`screenshot.dir`, `save`, `copy`, `notify`, `default_mode`). The picker's layer namespace is `laishell-screenshot`, so a Hyprland layer rule can turn off its open animation
  - `f` — **File Finder** (`:find <query>`): fuzzy search over an index of your home directory (`vim.file_roots` to change), newest first; `Enter` opens, `Ctrl-o` opens the folder, `Ctrl-y` copies the path
  - `w` — **Window Finder** (`:fw <query>`): fuzzy search over every open Hyprland window by title, app or workspace, with app icons; grouped per workspace (scratchpads last, the current one marked) with the window you came from selected, so `Enter` still switches back Alt-Tab style; it opens in normal mode (`/` searches, `:fw <query>` opens it searching); `Enter` jumps to it, switching workspace or group tab as needed. With several monitors each workspace heading names its monitor, and `h`/`l` on a window move its whole workspace to the previous/next monitor (left to right, wrapping); `:movews <monitor|next|prev> [workspace]` does the same for the focused (or given) workspace, so it can be bound to a hotkey
  - `c` — **Containers** (`:docker`): a menu of sub-pages. **Containers** lists every container (running first, with its compose project), **Compose projects** lists each project and opens its services; on both `t` starts/stops, `h` restarts, `l` follows logs live in the overlay (`t` pauses, `G` jumps back to the newest line, `/` filters, `Enter` copies a line), `d` removes (asks first) and `Enter` opens a menu: pause/resume, logs or a shell in your terminal, `docker inspect`, details to copy; projects add `up -d`, pull & recreate, `down` and `down --volumes`. **Images** (pull, run with options, remove), **Volumes**, **Networks**, **New container** (`docker run -d <options>`) and **Clean up** (prune stopped containers, dangling or all unused images, volumes, networks, build cache or everything, with `docker system df` disk usage). Docker commands run in the background, so long pulls never freeze the overlay
  - `N` — **Nix Search** (`:nix <query>`, `:ns`): nixpkgs packages, NixOS options and flakes from search.nixos.org in one search, as three tabs (`Tab` switches). `Enter` opens a result: packages show version, programs, license, homepage, the nixpkgs source line and their NixOS modules (`Enter` on one searches its options), with **Run** (`nix run`) and **Try in a shell** (`nix shell`) in a terminal; options show type, default, example and description, and copy as `name = value;`; flakes show their reference, matching packages and options, and copy as a flake input. `Ctrl-y` copies a result's name, `Space` opens it on search.nixos.org, `h`/`l` on the first page switches channel (`nix.channel`, default `unstable`); recent searches are listed there too
  - `m` — **System Monitor** (`:top`, `:btop`): a live btop-style overview: graphs for CPU and memory over time, per-core load bars, disk read/write and network download/upload graphs (`Enter` for every core with its frequency), RAM and swap, GPU load and VRAM (amdgpu), disks with free space and read/write rates, network rates per interface, temperatures per sensor chip, battery draw, time left, health and cycles, and the top processes. **All processes** can be sorted by CPU, memory, PID or name (`Space`), filtered (`/`), and terminated (`d`, asks first); `Enter` on a process shows its details, parent and children, with Terminate, Kill, Pause and Resume. Readings run only while it is shown (`monitor.interval_ms`); clicking the `cpu`, `memory`, `storage` or `temp` bar widget opens it
  - `p` — **Process manager** (`:kill <name|pid>`): three tabs (`Tab`). **Apps** groups processes by the application they belong to (a terminal and everything started in it, a browser and its content processes; NixOS `.foo-wrapped` names cleaned up, app icons from `.desktop` files); every process row shows the icon of the app it belongs to, and apps started through a wrapper (`xdg-open`, electron, java) are recognised from their command line with total CPU and memory; `Enter` lists an app's processes, `d` ends the whole app. **Processes** is a flat list, **Tree** shows every process under its parent. `Space` sorts (CPU, memory, name, PID), the first rows switch between your processes and everyone's, `d` terminates (asks first). A process's page shows priority, working directory, open files, disk I/O, swap and systemd unit, with Terminate, Kill, End with children, Pause / Resume and priority (`h` / `l`)
  - `i` — **Notifications** (`:dnd`, `:notify clear`): laishell is a notification daemon (`notifications.enabled`; it leaves swaync / mako / dunst alone unless `notifications.replace`). Pop-ups stack in a corner (`notifications.position`) with app icon, image, markup and action buttons; clicking runs the default action, hovering keeps them, critical ones stay. The notification center lists everything newest first, grouped by app: `Enter` opens one (full text, actions), `Space` clicks it, `d` dismisses; rows for do not disturb and clear all. The `notifications` bar widget shows the unread count
  - `g` — **GitHub** (`:gh refresh`, `:gh owner/repo#12`): open pull requests (review requested, yours, assigned, plus `github.repos`) and issues (assigned, opened by you, repos) through the `gh` CLI, in two tabs. Rows are grouped per repository (alphabetical, newest first), `d` hides a repository (the Hidden row at the bottom shows it again; `github.hidden_repos` hides permanently), and issues not updated in 6 months are left out (`github.max_issue_age_days`). `Enter` opens one with checks, review state, changes, labels, description and recent comments, with Open in browser, Copy link / branch, Comment, Approve, Ready for review and Close / Reopen; `Space` opens a row in the browser
- **Config-Configurable Top/Bottom Bar**:
  - Multi-monitor `gtk4-layer-shell` bar (Quickshell-style compact floating islands by default, or full-width) with configurable `left`, `center`, `right` widgets (`mode_indicator`, `workspaces`, `active_window`, `clock`, `cpu`, `memory`, `storage`, `temp`, `battery`, `power_mode`, `brightness`, `refresh_rate`, `network`, `bluetooth`, `audio`, `wallpaper`, `weather` — click for a live pixel-art weather preview popover with scene switcher, clickable hourly forecast, mood presets, and auto-switch toggle; right-click opens Wallpapers › Weather, `timer`, `notifications`, `separator`, and `custom:<id>`)
- **Lockscreen** (`laishell lock`): `ext-session-lock` lockscreen with PAM auth, a blurred + colour-graded screenshot / wallpaper / image background, and hyprlock-style labels that each pick their own font (family, weight, italic, size), colour and position. The password field is a gradient ring with dots; `lock.input` sets every colour, the gradient angle, dot size and spacing. A fingerprint (fprintd) unlocks **instead of** the password — whichever comes first wins, so you never type a password and scan as well. Configure it under `lock:` (see `config.example.yaml`); `laishell lock --preview` shows the lockscreen without locking, so settings can be tried out live. Without a running daemon `laishell lock` locks on its own. laishell also handles idle itself (`idle:`): auto lock, screen off, suspend, lock before sleep and `loginctl lock-session`, so hypridle is no longer needed.
- **Polkit Agent**: themed password pop-up for `pkexec`, `systemctl`, disk mounting and anything else that asks polkit. Enabled with `polkit.enabled`; turn off other agents such as `hyprpolkitagent`, since only one can register per session.
- **Two-Tier Extensibility**:
  - **Zero-recompile YAML / Script Modules & Bar Widgets** in `config.yaml`
  - **Rust Trait Plugins** via `CommandModule` and `BarWidget`

---

## Quick Start (Nix Flake + Home Manager)

### 1. Add LaiShell to your NixOS `flake.nix`

```nix
{
  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/nixos-26.05";
    laishell = {
      url = "path:/home/jeroen/Projects/vim-shell"; # or github:you/laishell
      inputs.nixpkgs.follows = "nixpkgs";
    };
  };
}
```

### 2. Enable in Home Manager

Import `inputs.laishell.homeManagerModules.default` and configure `programs.laishell` (which compiles `settings` into `~/.config/laishell/config.yaml`):

```nix
{ inputs, ... }:
{
  imports = [ inputs.laishell.homeManagerModules.default ];

  programs.laishell = {
    enable = true;
    autostart = true;

    settings = {
      theme = "laios";
      terminal = "kitty";
      font_family = "JetBrainsMono Nerd Font";
      font_size = 11;

      vim = {
        default_view = "apps"; # Super+Space opens App Launcher; press `:` for commands or Esc×2 for Command Hub
      };

      bar = {
        enabled = true;
        position = "top";
        floating_islands = true;
        height = 20;
        left = [ "battery" "memory" "cpu" "storage" "temp" ];
        center = [ "workspaces" ];
        right = [ "audio" "network" "bluetooth" "clock" "mode_indicator" ];
      };

      wallpaper = {
        directories = [ "~/Documents/Wallpapers" ];
        animation_mode = "auto"; # auto (AC) | always | never
      };
    };
  };
}
```

### 3. Bind `Super + Space` in Hyprland

In `hyprland.lua`:

```lua
hl.bind(mainMod .. " + SPACE", hl.dsp.exec_cmd("laishell toggle"), { dont_inhibit = true })
-- Optional direct module shortcuts:
hl.bind(mainMod .. " + SHIFT + SPACE", hl.dsp.exec_cmd("laishell leader"), { dont_inhibit = true })
hl.bind(mainMod .. " + semicolon", hl.dsp.exec_cmd("laishell command"), { dont_inhibit = true })
hl.bind(mainMod .. " + SHIFT + W", hl.dsp.exec_cmd("laishell open wallpaper"), { dont_inhibit = true })
hl.bind(mainMod .. " + X", hl.dsp.exec_cmd("laishell open power"), { dont_inhibit = true })
hl.bind(mainMod .. " + P", hl.dsp.exec_cmd("laishell lock"), { dont_inhibit = true })
-- Screenshots: Print picks a region, Super+Print a window, Super+Shift+Print a screen
hl.bind("PRINT", hl.dsp.exec_cmd("laishell screenshot region"), { dont_inhibit = true })
hl.bind("CTRL + PRINT", hl.dsp.exec_cmd("laishell screenshot all"), { dont_inhibit = true })
hl.bind(mainMod .. " + PRINT", hl.dsp.exec_cmd("laishell screenshot window"), { dont_inhibit = true })
hl.bind(mainMod .. " + SHIFT + PRINT", hl.dsp.exec_cmd("laishell screenshot screen"), { dont_inhibit = true })
```

Or in standard `hyprland.conf`:

```ini
bindp = SUPER, SPACE, exec, laishell toggle
```

While the overlay is open it asks Hyprland to stop handling its keybinds (workspace, focus,
groups…), so they can't act on the desktop behind it. Binds with `dont_inhibit = true` (or the
`p` flag in `hyprland.conf`) keep working, so give your laishell binds that flag to toggle or
switch modules from inside the overlay. Global hotkeys from `keybinds.shortcuts` get it
automatically.

---

## Portable Non-NixOS Usage

Copy [`config.example.yaml`](config.example.yaml) (or generate defaults with `laishell print-default-config > ~/.config/laishell/config.yaml`), then run:

A `config.local.yaml` next to `config.yaml` is merged on top of it (maps key by key, lists replaced), so settings can be tried without editing a file that something else generates. `laishell --config path/to/file.yaml …` uses another file entirely.

```bash
laishell daemon
```

Use `laishell toggle`, `laishell leader` (jump straight to the Leader menu instead of the launcher), `laishell open <module>`, `laishell apps [query]` (open the app launcher, optionally already searching), `laishell command [text]` (open the launcher with the `:` command line already active, optionally pre-filled, e.g. `laishell command vol `), `laishell screenshot [region|window|screen|all]` (open the screenshot picker in a mode, or capture every screen), `laishell exec ":theme nord"`, or `laishell reload` from your Hyprland keybinds or terminal.

---

## Extending LaiShell

### 1. Zero-Recompile YAML / Script Modules (`config.yaml` or Nix `settings`)

Add custom Command Mode modules under `custom_modules` — either with static `items` or a dynamic `list_cmd` (JSON array or tab-separated `id\ttitle\tsubtitle\tbadge`):

```yaml
custom_modules:
  - id: clipboard
    name: "Clipboard"
    description: "Pick from cliphist history"
    icon: "󰅍"
    key: "c"
    aliases: ["clip"]
    auto_filter: true
    list_cmd: "cliphist list | head -n 50"
    on_select: "printf '%s' '{id}' | cliphist decode | wl-copy"
    on_delete: "printf '%s' '{id}' | cliphist delete"
```

Add custom bar widgets under `bar.custom_widgets` and place `custom:<id>` in `bar.left`, `bar.center`, or `bar.right`:

```yaml
bar:
  right:
    - custom:weather
    - audio
    - battery
  custom_widgets:
    - id: weather
      icon: "󰖐"
      exec: "curl -s 'wttr.in/?format=%t'"
      interval_ms: 900000
      on_click: "open:apps"
```

### 2. Compiled Rust Modules (`CommandModule` Trait)

Implement `laishell::CommandModule` (see [`src/modules/mod.rs`](src/modules/mod.rs)) and register it in `ModuleRegistry::from_config()` — or pass a registration closure to `laishell::run_daemon(config_path, Some(Box::new(|reg| reg.register(Box::new(MyModule)))))`.

---

## Development

```bash
nix develop          # Enter Rust + GTK4 + gtk4-layer-shell dev shell
cargo test           # Run unit tests
nix build            # Build wrapped production binary
```
