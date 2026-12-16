---
name: laishell-add-keybind
description: Add or change a keybind in LaiShell. Covers every layer a key can live on - user shortcuts in config.yaml (`keybinds.shortcuts`, leader key and/or global Hyprland hotkey), module leader keys and overrides (`keybinds.modules`), per-module header shortcuts (chips with a `key` meta), new built-in Normal/Filter-mode keys and `ItemAction`s in `src/vim/mod.rs`, and README Hyprland binds. Use whenever the user asks to add, bind, rebind, map or remap a key, hotkey or shortcut in the shell or one of its modules, or asks why a key does nothing.
---

# Adding a LaiShell keybind

"Add a keybind" means one of five different things in this codebase. Work out which before touching code; the cheapest layer that does the job wins.

| The user wants… | Layer | Code change? |
|---|---|---|
| A key that runs a `:` command (`vol 50`, `theme nord`, `open windows`) from the leader menu or from anywhere in Hyprland | **A. Shortcut** (`keybinds.shortcuts`) | No: config only |
| A module to open on a different leader key | **B. Leader key override** (`keybinds.modules`) | No: config only |
| A new built-in module's leader key | **B'. `CommandModule::key()`** | Yes, small |
| A key that does something on one module's page (`a` = add, `v` = toggle view) | **C. Module header shortcut** | Yes, in that module |
| A key that does the same thing on every page (a new motion, a new item action) | **D. Vim key / `ItemAction`** | Yes, in `src/vim/mod.rs` + overlay |
| A desktop hotkey that runs `laishell …` (`laishell toggle`, `laishell open power`) | **E. Hyprland bind** | Docs only (README) |

If the action isn't a `:` command yet but would be useful from a hotkey, prefer adding the ex command (see the `laishell-add-module` skill, "`:` ex commands") and then binding it with layer A, over hard-coding a new key.

## A. Shortcut: run a `:` command from a key

No Rust. In `config.yaml` (or interactively under `o` › Keybinds, which writes `overrides.yaml`):

```yaml
keybinds:
  shortcuts:
    - name: "Half volume"          # label in the leader menu / settings page; defaults to the command
      command: "vol 50"            # any : command, without the colon
      leader: "z"                  # one char pressed in the leader menu ("" = none)
      global: "SUPER + SHIFT + V"  # Hyprland hotkey ("" = none)
```

How it works, so you can answer "why doesn't it fire":
- `ShortcutConfig` (`src/config.rs`) → `ModuleRegistry::leader_shortcuts` / `shortcut_by_key` (`src/modules/mod.rs`).
- In the leader menu a **shortcut beats a module** on the same key (`handle_leader_key` in `src/vim/mod.rs` checks `shortcut_by_key` first). Warn the user if their `leader` shadows a module key.
- `leader` must be exactly one character; `q`, `:`, `/` and space are taken by the leader menu itself.
- `global` is parsed by `Combo::parse` (`src/system/keybinds.rs`): modifiers `SUPER/WIN/META/MOD4`, `CTRL/CONTROL`, `ALT/MOD1`, `SHIFT`, separated by `+`, `,` or spaces, then exactly one key. `keybinds::apply` binds it at runtime as `laishell exec "<command>"` with a `laishell: ` description and `dont_inhibit`, and `keybinds::conflicts` reports the user's own binds on the same combo. Nothing to add to `hyprland.conf`.
- Verify the command first: `laishell exec ":<command>"` from a terminal.

## B. Change a module's leader key

```yaml
keybinds:
  modules: { github: "G", bluetooth: "" }   # "" = no leader key
```

Merged with the `o` › Keybinds page into `ModuleRegistry::key_overrides`; `key_of` resolves it. Keys are case-sensitive (`G` ≠ `g`).

### B'. Built-in leader key for a new module

Return it from `fn key(&self) -> char` in the module. It must be unique among built-in modules: the test around `src/modules/mod.rs` `"duplicate leader key"` enforces this, so run `cargo test` after picking. List current keys with:

```sh
grep -n "fn key(&self) -> char" -A1 src/modules/*.rs | grep "'"
```

Avoid `q : / space`. Update the module's `//!` doc comment and the README module list (`` - `x` — **Name**: …``).

## C. A key on one module's page

The overlay already routes these; a module only declares them. A **header item** (from `header_items()`) with a single-character `"key"` meta is a shortcut: pressing that key in Normal mode activates the item with `ItemAction::Select`, and `Ctrl+<key>` does the same in Filter mode.

1. Build the header item with `chip_item` (`src/ui/components.rs`):
   ```rust
   fn header_items(&self) -> Vec<ModuleItem> {
       vec![chip_item("add", 'a', "Add", "New entry", "󰐕", false)]
   }
   ```
   (`wifi.rs`/`bluetooth.rs` have a local `shortcut(...)` helper that does the same with `.with_meta("key", …)`.)
2. Handle it in `activate`: `item.id == "add"` with `ItemAction::Select` → return a `ModuleOutcome` (`Prompt`, `Refresh`, `Confirm`…).
3. Show it: add `("a", "add")` to `hints()` and, if rows show per-item keys, to the `format_keys(&[…])` meta.

Rules (enforced in `handle_module_normal_key` / `handle_filter_key`, `src/vim/mod.rs`):
- `RESERVED_NORMAL_KEYS` can never be claimed: `j k h l g G m z q / : -`, space and digits. A chip on one of these silently does nothing. Pick another key.
- A claimed key **wins over the built-in item actions** (`t` toggle, `d` delete, `y` copy, `s` shell, `r` refresh, `J`/`K` move). Only claim one of those deliberately, and then the module loses that action on its rows.
- Keys are refreshed from `header_items()` after every `items()` call (`overlay.rs`, `self.vim.module_keys = …`), so a chip can come and go with state.
- If the key must act on the **selected row** rather than the page, don't use a chip: reuse an existing `ItemAction` in `activate` (`Delete`, `Copy`, `Shell`, `Toggle`, `Increment`/`Decrement`…) or go to layer D.

## D. A new built-in key for every page

Only when the behaviour is genuinely global (a motion, a mode, a new per-row action every module may opt into).

1. **Key decoding**: `KeyInput` (`src/vim/mod.rs`) has `Char`, `Ctrl`, `Escape`, `Enter`, `Backspace`, `Tab`, `BackTab`, arrows. A new physical key (e.g. `Home`, `PageDown`) needs a variant there *and* a case in the gdk → `KeyInput` match in `src/ui/overlay.rs` (search `gdk::Key::Escape => Some(KeyInput::Escape)`).
2. **Dispatch**: add the match arm in the right mode handler: `handle_leader_key`, `handle_module_normal_key`, `handle_filter_key`, `handle_ex_command_key`, or the inline Prompt/Confirm/Jump arms in `handle_key`. Respect existing prefixes: `pending_g` (`gg`), `pending_z` (`zz/zt/zb`) and the digit count prefix run *before* the main match, and module keys are checked just before it.
3. **Effect**:
   - Pure navigation/state → mutate `VimState`, return `VimEffect::Redraw` (or `ScrollSelected`).
   - Per-row action → add an `ItemAction` variant (doc comment names its key, like the existing ones), return `VimEffect::TriggerAction(ItemAction::New)`. Modules opt in by matching it in `activate`; the default should be a no-op so nothing breaks. Check `busy_message` callers if the action is slow.
   - Something the overlay must do → add a `VimEffect` variant and handle it in the big `match` in `src/ui/overlay.rs` (next to `VimEffect::ModuleKey(c) => self.trigger_shortcut(c, self_rc)`).
4. **Reserve it** if modules must never steal it: add to `RESERVED_NORMAL_KEYS` and to the list asserted in `src/modules/wallpaper.rs` tests.
5. **Hints**: update the default `hints()` in `CommandModule` (`src/modules/mod.rs`) if it's a common key, and any module `hints()` that should mention it.
6. **Tests** in `src/vim/mod.rs` `mod tests`, copying `module_shortcut_keys_win_over_item_actions_but_not_navigation` / `leader_keys_open_registered_modules`: build a `ModuleRegistry::from_config(&Config::default())`, a `VimState` in the right mode, call `handle_key`, assert the `VimEffect` and state. Include a case proving the key doesn't break what it might shadow.

## E. Hyprland binds that call laishell

Users bind the CLI themselves (`laishell toggle | leader | command [text] | open <module> | apps [query] | exec ":cmd" | lock | reload`). When adding a new CLI entry point (`src/ipc.rs`, `src/main.rs`), add an example line to README "Bind `Super + Space` in Hyprland", in both the Lua (`hl.bind(…, { dont_inhibit = true })`) and classic (`bindp = …`) forms. `dont_inhibit` / `p` is required or the bind is swallowed while the overlay is open. If a fixed `:` command is all it runs, point the user to layer A instead.

## Finish

- `cargo fmt && cargo clippy && cargo test` for any Rust change.
- Docs: README (module key list, Keybinds settings paragraph, or Hyprland section) and the commented `keybinds:` block in `config.example.yaml` when the config surface changes.
- Labels and hints in sentence case, never all caps.
- Tell the user the exact key, where it works (leader menu / one module / everywhere / globally) and anything it shadows.
