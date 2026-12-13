//! Custom layout adapter for the Wi-Fi module, delegating to [`super::components`].
//!
//! Keeps `FACT_SEP`, `FACT_KV`, and `KEY_SEP` re-exported for `crate::modules::wifi`.

pub use super::components::{CardViewBody as WifiBody, FACT_KV, FACT_SEP, KEY_SEP};
use crate::modules::ModuleItem;
use std::rc::Rc;

/// Builds the Wi-Fi body via the shared framed-card engine.
#[allow(clippy::too_many_arguments)]
pub fn build(
    header: &[ModuleItem],
    items: &[&ModuleItem],
    selected: usize,
    filtering: bool,
    numbered: bool,
    on_click: Rc<dyn Fn(usize)>,
    on_key: Rc<dyn Fn(char)>,
    on_back: Rc<dyn Fn()>,
) -> WifiBody {
    super::components::build_card_view(
        header, items, selected, filtering, numbered, on_click, on_key, on_back,
    )
}
