//! Custom layout adapter for the Bluetooth module, delegating to [`super::components`].
//!
//! Keeps `FACT_SEP`, `FACT_KV`, and `KEY_SEP` re-exported for `crate::modules::bluetooth`.

pub use super::components::{CardViewBody as BluetoothBody, FACT_KV, FACT_SEP, KEY_SEP};
use crate::modules::ModuleItem;
use std::rc::Rc;

/// Builds the Bluetooth body via the shared framed-card engine.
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
) -> BluetoothBody {
    super::components::build_card_view(
        header, items, selected, filtering, numbered, on_click, on_key, on_back,
    )
}
