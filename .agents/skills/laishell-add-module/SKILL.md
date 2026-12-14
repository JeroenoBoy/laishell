---
name: laishell-add-module
description: Add a new built-in module to LaiShell (the vim-style overlay opened from the leader menu, e.g. Wi-Fi, Containers, Nix Search). Covers the CommandModule trait, registration and leader-menu placement, leader keys and aliases, `:` ex commands and completions, config.yaml settings, background work, tests and README. Use whenever the user asks to add, create, scaffold or port a module/page/menu to the shell, or to turn a custom_modules YAML entry into a Rust module.
---

# Adding a LaiShell module

A module is one page of the overlay: a `CommandModule` (`src/modules/mod.rs`) that returns `ModuleItem`s and reacts to `ItemAction`s. The overlay owns rendering, navigation, filtering, prompts and confirmations; the module only describes items and handles outcomes.

For anything visual (hero card, chips, sections, empty panels, CSS), also follow the **laishell-design** skill and `DESIGN.md`. This skill covers the plumbing.

## 0. Decide: YAML or Rust

If the module is a static list or a script whose output is a list (`list_cmd` with JSON or `id\ttitle\tsubtitle\tbadge`), it needs no Rust at all. Point the user to `custom_modules` in `config.yaml` (README, "Zero-Recompile YAML / Script Modules"). Build a Rust module when it needs state, sub-pages, prompts, live updates, a hero card or chips.

## 1. Read before writing

- `src/modules/mod.rs`: the trait (every method has a doc comment saying when it's called), `ModuleItem` builders, `ModuleOutcome`, `LEADER_GROUPS`, `ModuleRegistry::from_config`.
- One existing module of similar shape, to copy patterns from:
  - **Small, static menu with hero + chips**: `power.rs` (≈400 lines, good tests)
  - **Settings-style toggles/values**: `display.rs`, `settings.rs`
  - **Nested sub-pages** (`go_back`, `breadcrumb_suffix`, a `View` stack): `nix.rs`, `docker.rs`
  - **Background work / live reload**: `nix.rs` (`Shared` + `generation`), `monitor.rs` (`on_hidden`)
  - **Ex-command driven** (`run_command`): `clock.rs`, `docker.rs`
  - **Grid views**: `emoji.rs`, `wallpaper.rs`, `apps.rs`
- `src/ui/components.rs` lines ~95–260: `hero_item`, `chip_item`, `panel_item`, `switch_item`, `value_item`, `detail_item`, `back_item`, `format_facts`, `format_keys`.

## 2. Split system logic from the module

- `src/system/<name>.rs`: talking to the outside world (spawning `nmcli`/`gh`/`docker`, reading `/sys` or `/proc`, HTTP, parsing). Pure functions, returning `Result<_, String>`, unit-testable on fixture strings without the tool installed. Add `pub mod <name>;` in `src/system/mod.rs`.
- `src/modules/<name>.rs`: turning that data into items and handling actions.

Skip the system file only when the module is trivially small.

## 3. Write the module

Start the file with a `//!` doc comment in house style: leader key, name, one sentence on what it shows and does (see the top of `power.rs`).

```rust
//! `y` — Example: what the page shows and what the keys do.

use crate::modules::{
    BadgeStyle, CommandModule, ItemAction, ModuleContext, ModuleItem, ModuleOutcome,
};
use crate::ui::components::{chip_item, format_facts, format_keys, hero_item};

pub struct ExampleModule;            // or a struct with Mutex/Arc state + `new()`

impl CommandModule for ExampleModule {
    fn id(&self) -> &str { "example" }               // lowercase, stable: used in config, `:example`, keybinds
    fn name(&self) -> &str { "Example" }             // sentence case, never ALL CAPS
    fn description(&self) -> &str { "One line for the leader menu" }
    fn icon(&self) -> &str { "󰀀" }                   // Nerd Font glyph
    fn key(&self) -> char { 'y' }                    // unique leader key, see §5
    fn aliases(&self) -> Vec<&str> { vec!["ex"] }    // extra `:` names; must not equal another module's id

    fn hints(&self) -> Vec<(&'static str, &'static str)> {
        vec![("j/k", "move"), ("Enter", "open"), ("r", "refresh"), ("Esc", "back")]
    }

    fn header_items(&self) -> Vec<ModuleItem> {
        // Hero + chips. Asked right after every `items()` call, so cache what `items()` computed.
        vec![]
    }

    fn items(&self, ctx: &ModuleContext<'_>) -> Vec<ModuleItem> {
        vec![
            ModuleItem::new("first", "First thing")
                .with_subtitle("Plain one-line explanation")
                .with_icon("󰀀")
                .with_section("Group")
                .with_search("first thing extra keywords")
                .with_meta("keys", format_keys(&[("↵", "open")])),
        ]
    }

    fn activate(
        &self,
        item: Option<&ModuleItem>,
        action: ItemAction,
        ctx: &mut ModuleContext<'_>,
    ) -> ModuleOutcome {
        let Some(item) = item else { return ModuleOutcome::Stay(None) };
        match (action, item.id.as_str()) {
            (ItemAction::Select, "first") => ModuleOutcome::Refresh(Some("Done".into())),
            (ItemAction::Refresh, _) => ModuleOutcome::Refresh(None),
            _ => ModuleOutcome::Stay(None),
        }
    }
}
```

Key points:

- **Item ids** are what `activate` matches on. Encode the payload in the id (`chip:lock`, `net:<uuid>`) or in `meta`. Ids starting with `__` are reserved for header roles (`__hero`, `__back`).
- **Outcomes**: `Refresh(msg)` reloads items, `Stay(msg)` only shows a message, `Close(msg)` dismisses the overlay, `Error(msg)` shows a red status. For input use `Prompt`/`EditText` (answered in `submit_prompt` with the same `context_id`). For destructive actions return `Confirm { action_id }` when `ctx.config.vim.confirm_destructive`; it's answered in `confirm`.
- **Chip keys** must not shadow navigation keys: `j k h l g G m z q / : - Space 0-9`, `Enter`, `Esc`, `Tab`. Chips win over the row actions `d s t y r`, so only claim one of those on purpose.
- **Sub-pages**: keep a `Mutex<Vec<View>>` stack; reset it in `on_open`, pop it in `go_back` (return `true` while handled), and give a `breadcrumb_suffix`. Sub-pages start with `back_item("Parent")`.
- **Slow actions** (blocking > ~100 ms): return a `busy_message` so the statusline says what's happening before it runs. Anything longer than a second or so goes to a thread (§7).
- The trait is `Send + Sync`: interior state is `Mutex`/atomics, never `RefCell`.

## 4. Register it

In `src/modules/mod.rs`:

1. `pub mod <name>;` (alphabetical).
2. `reg.register(Box::new(<name>::ExampleModule...));` in `ModuleRegistry::from_config`. Registration order is leader-menu order within a section.
3. Add the id to the right section of `LEADER_GROUPS` (Find & launch, Connections & devices, System, Development, Look, Session). The test `every_built_in_module_has_a_leader_section` fails otherwise.

Nothing else is needed for the module to open: `:<id>`, `:<alias>`, `:<key>`, the leader key, `laishell open <id>` and the Keybinds settings page all go through the registry and `module_catalog()`.

## 5. Pick the leader key

List the taken keys:

```bash
grep -n "fn key" -A2 src/modules/*.rs | grep "'"
```

Choose a free, mnemonic lowercase letter (uppercase if nothing fits). `built_in_leader_keys_are_unique` and `no_alias_shadows_another_modules_id` in `mod.rs` guard this; run them.

## 6. Ex commands with arguments (optional)

`:<id>` with no argument already opens the module. For `:<verb> <args>`:

1. In `parse_ex_command` (`src/vim/mod.rs`, the big `match verb` around the `"nix" | "ns"` arm), add an arm **before** the `_ =>` fallback:
   ```rust
   "example" | "ex" if !arg.is_empty() => ExCommand::ModuleCommand {
       module: "example".to_string(),
       args: arg.to_string(),
   },
   ```
2. Implement `run_command(&self, args, ctx)` on the module. The overlay opens the module first, so returning `Confirm`/`Prompt` works.
3. For argument completion, add a branch to `complete_arguments` in the same file, pushing `CommandCompletion { insert_text, label, description, icon, category }`.
4. Add a parse test next to the existing ones at the bottom of `src/vim/mod.rs`.

## 7. Background work and live updates (optional)

Follow `nix.rs`:

```rust
#[derive(Default)]
struct Shared {
    data: Mutex<Data>,
    generation: AtomicU64,
    notices: Mutex<Vec<(String, bool)>>,
}
```

- Spawn with `std::thread::spawn`, holding an `Arc<Shared>`. When done, write the results and then `generation.fetch_add(1, SeqCst)`.
- `live_generation()` returns the counter. The overlay polls it while the module is shown and reloads `items()` when it changes.
- `take_notice()` pops one `(message, is_error)` for the statusline.
- `on_hidden()` stops followers or pollers (see `monitor.rs`, `bluetooth.rs`).
- Never block GTK: `items()`, `header_items()` and `activate()` run on the UI thread.

## 8. Config (optional)

When the module has user settings:

1. In `src/config.rs`, add a struct with a doc comment naming the module and its key, using `#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]`, `#[serde(default)]` and a hand-written `Default` (copy `GithubConfig`). Add a field on `Config` and in `Config::default()`.
2. Add a commented section to `config.example.yaml` (copy the `github:` block style).
3. The Home Manager module (`nix/hm-module.nix`) takes freeform `settings`, so nothing is needed there.
4. Read it from `ctx.config.<name>`. Runtime state that must persist (not user config) goes in `ctx.state` (`RuntimeState`).

## 9. Tests

Add a `#[cfg(test)] mod tests` to the module (pattern: `power.rs`):

- items and ids for a given state, built from fixture data, not by spawning real tools
- chips use free keys (`const RESERVED: &str = "jklhgGmzq/:- 0123456789";`)
- destructive actions return `Confirm`
- system-layer parsers tested on captured sample output

Build a context with `ModuleContext { config: &Config::default(), state: &mut RuntimeState::default() }`.

## 10. Docs

- `README.md`, "Built-in Modules" list: add a bullet `` - `y` — **Name** (`:cmd …`): what it shows, then the keys ``, matching the tone and density of its neighbours. Mention new `:` commands in the Ex-Command Line bullet too.
- If you added a config section, it is already documented in `config.example.yaml`.

## 11. Verify

```bash
cargo fmt
cargo clippy --all-targets -- -D warnings
cargo test
```

All three must pass. Then, if possible, run the shell (`cargo run`, or the **run** skill) and open the module with its leader key and with `:<id>` to check the page renders, `j/k`/`Enter`/`Esc` behave, and the empty or error state looks right.

## House rules (from the maintainer)

- Colours come from theme palette tokens only: no hex, no blended hues, no per-module colour coding.
- No ALL-CAPS headers, section names or labels. Use sentence case.
- No item counts on cards, section headers, tabs, titles or badges unless the number is actually useful to the user on its own (pending updates, unread, failures). Never count the rows a card already shows, and never show one number twice. Don't set `meta["section_count"]` without a reason.
- Write user-facing copy in plain, calm sentences (see `explain()` in `power.rs`).
