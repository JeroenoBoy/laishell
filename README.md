# vim-shell

An extensible, Vim-keybind desktop shell and configurable top bar for **Hyprland**, built in **Rust + GTK4 (`gtk4-rs` + `gtk4-layer-shell`)** and packaged as a **Nix flake**.

On NixOS, the Home Manager module translates your Nix settings into a portable `~/.config/vim-shell/config.yaml` — so the binary has zero NixOS lock-in and works identically on any Linux distribution.

---

## Features

- **Modal Vim Command Mode (`Super + Space`)**:
  - **Leader (`LEADER`)** which-key overview with single-key chords
  - **Normal (`NORMAL`)** list/grid navigation (`j`/`k`, counts like `5j`, `gg`, `G`, `Ctrl-d`/`Ctrl-u`, `h`/`l`, `Enter`, `t`/`Space`, `d`, `r`, `Esc`)
  - **Fuzzy Filter & Calculator (`FILTER`)** via `/` across every module — plus live inline math evaluation in the App Launcher (`2 + 2`, `sqrt(144)`, `0xff + 1`, `=pi*2`, press `Enter` to copy)
  - **Ex-Command Line (`COMMAND`)** via `:` (including directly from the App Launcher!) with **live autocompletion list** (`Tab` / `↑` / `↓` / `Ctrl-n/p`), single-key module shortcuts (`:w`, `:b`, `:s`, `:d`, `:p`, `:t`, `:x`), and value-setting commands (`:vol 50`, `:vol +5`, `:mute`, `:mic mute`, `:sink headphones`, `:source headset`, `:bright 70`, `:bright +10`, `:scale 1.5`, `:rotate 90`, `:vrr fullscreen`, `:dpms off`, `:wifi on|off`, `:bt on|off`, `:wall random`, `:theme tokyo-night`, `:calc 2^10`, `:lock`, `:sleep`, `:reboot`, `:shutdown`, `:reload`)
  - **Inline Prompts & Confirmations**: masked Wi-Fi password entry and destructive power-action guards
- **Built-in Modules**:
  - `a` / `Space` — **GNOME-Style App Launcher & Calculator**: full-screen overlay (content column `overlay_width`, monitor-clamped) with an inline pill search bar, 8-column 56px icon grid (`h`/`j`/`k`/`l` or arrow keys, or `apps_grid: false` for list mode), XDG `.desktop` discovery, frecency ranking, live calculator hero banner (`Enter` copies to clipboard), and instant `:` command entry Now-playing cards with album art and progress sit at the bottom (`Ctrl-t` focuses them: `←/→` choose, `Enter` play/pause, `,` `.` previous/next, `[` `]` seek).
  - `w` — **Wi-Fi**: NetworkManager (`nmcli`) radio toggle, scan, connect with inline password prompt, disconnect/forget
  - `b` — **Bluetooth**: BlueZ (`bluetoothctl`) power toggle, discovery scan, pair/trust/connect/disconnect/remove, battery level
  - `s` / `v` — **Audio & Devices**: PipeWire/WirePlumber (`wpctl` + `pw-dump`) output sinks & input sources (`Enter` set default, `h`/`l` volume, `m` mute), output/input port switching (`Speakers` ↔ `Headphones`, `Internal Mic` ↔ `Headset Mic`), hardware card profile picker (HDMI, Duplex, Pro Audio, Bluetooth A2DP/HFP), plus MPRIS (`playerctl`) media controls
  - `d` — **Display Settings**: per-monitor settings menu (`Enter` on any monitor) with full Resolution & Refresh Rate picker, HiDPI Scale picker, Rotation, Position & Mirroring picker, DPMS screen power, Enable/Disable, Reset, global Adaptive Sync (VRR), multi-monitor layouts, and `brightnessctl` screen brightness presets
  - `p` — **Improved Wallpaper Engine**: visual preview thumbnail grid supporting both folder-packs (`<pack>/<name>/wallpaper.{png,mp4}`) and flat image/video files, static (`hyprpaper`) + animated (`mpvpaper`) playback, AC-power-aware `auto` mode, and `Random` shuffle
  - `t` — **Live Themes**: palette-preview cards for built-in presets (`laios`, `catppuccin-mocha`, `tokyo-night`, `nord`, `rose-pine`, `gruvbox-dark`, `kanagawa`, `dracula`, `onedark`, `solarized-dark/light`, `everforest`, `ayu-mirage`, `github-dark`, `night-owl`, `monokai`, `oxocarbon`, `material-ocean`, `synthwave`), custom YAML themes, `~/.config/vim-shell/custom.css`, and an optional `on_theme_change` shell hook
  - `x` — **Power & Lock**: Lock (`hyprlock`), Suspend, Hibernate, Logout, Reboot, Shutdown
  - `e` — **Emoji Board**: category tabs (`Tab` / `Shift-Tab`) for every emoji group, Unicode symbols and text emoticons; search spans everything with exact matches first, `Enter` copies and closes
  - `f` — **File Finder** (`:find <query>`): fuzzy search over an index of your home directory (`vim.file_roots` to change), newest first; `Enter` opens, `Ctrl-o` opens the folder, `Ctrl-y` copies the path
- **Config-Configurable Top/Bottom Bar**:
  - Multi-monitor `gtk4-layer-shell` bar (Quickshell-style compact floating islands by default, or full-width) with configurable `left`, `center`, `right` widgets (`mode_indicator`, `workspaces`, `active_window`, `clock`, `cpu`, `memory`, `storage`, `temp`, `battery`, `brightness`, `network`, `bluetooth`, `audio`, `wallpaper`, `separator`, and `custom:<id>`)
- **Two-Tier Extensibility**:
  - **Zero-recompile YAML / Script Modules & Bar Widgets** in `config.yaml`
  - **Rust Trait Plugins** via `CommandModule` and `BarWidget`

---

## Quick Start (Nix Flake + Home Manager)

### 1. Add `vim-shell` to your NixOS `flake.nix`

```nix
{
  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/nixos-26.05";
    vim-shell = {
      url = "path:/home/jeroen/Projects/vim-shell"; # or github:you/vim-shell
      inputs.nixpkgs.follows = "nixpkgs";
    };
  };
}
```

### 2. Enable in Home Manager

Import `inputs.vim-shell.homeManagerModules.default` and configure `programs.vim-shell` (which compiles `settings` into `~/.config/vim-shell/config.yaml`):

```nix
{ inputs, ... }:
{
  imports = [ inputs.vim-shell.homeManagerModules.default ];

  programs.vim-shell = {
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
hl.bind(mainMod .. " + SPACE", hl.dsp.exec_cmd("vim-shell toggle"))
-- Optional direct module shortcuts:
hl.bind(mainMod .. " + SHIFT + SPACE", hl.dsp.exec_cmd("vim-shell leader"))
hl.bind(mainMod .. " + SHIFT + W", hl.dsp.exec_cmd("vim-shell open wallpaper"))
hl.bind(mainMod .. " + X", hl.dsp.exec_cmd("vim-shell open power"))
```

Or in standard `hyprland.conf`:

```ini
bind = SUPER, SPACE, exec, vim-shell toggle
```

---

## Portable Non-NixOS Usage

Copy [`config.example.yaml`](config.example.yaml) (or generate defaults with `vim-shell print-default-config > ~/.config/vim-shell/config.yaml`), then run:

```bash
vim-shell daemon
```

Use `vim-shell toggle`, `vim-shell leader` (jump straight to the Leader menu instead of the launcher), `vim-shell open <module>`, `vim-shell exec ":theme nord"`, or `vim-shell reload` from your Hyprland keybinds or terminal.

---

## Extending `vim-shell`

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

Implement `vim_shell::CommandModule` (see [`src/modules/mod.rs`](src/modules/mod.rs)) and register it in `ModuleRegistry::from_config()` — or pass a registration closure to `vim_shell::run_daemon(config_path, Some(Box::new(|reg| reg.register(Box::new(MyModule)))))`.

---

## Development

```bash
nix develop          # Enter Rust + GTK4 + gtk4-layer-shell dev shell
cargo test           # Run unit tests
nix build            # Build wrapped production binary
```
