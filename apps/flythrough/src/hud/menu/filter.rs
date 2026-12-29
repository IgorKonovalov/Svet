//! The palette: the entries of the whole tree whose label, mode in words or group name
//! contain every word of the filter, case-insensitive, in the tree's order. A plain
//! substring per word, no fuzzy scoring, so a filter's matches are exact.

use super::palette::{PaletteTab, item_display_name};
use super::{Entry, RunView, entries};
use crate::entities::belt::Item;
use crate::hud::Modes;
use crate::lights::{LightPlaceKind, MediaPlaceKind};

/// Whether `entry` at `m` and `v` matches every word of `filter`.
pub fn matches(entry: &Entry, filter: &str, m: &Modes, v: &RunView) -> bool {
    let value = entry.value(m, v).unwrap_or_default().to_lowercase();
    let label = entry.label.to_lowercase();
    let group = entry.group.name();
    filter
        .split_whitespace()
        .map(str::to_lowercase)
        .all(|w| label.contains(&w) || value.contains(&w) || group.contains(&w))
}

/// The entries `filter` matches at `m` and `v`, in the tree's order; every entry for a filter
/// with no word.
pub fn palette(filter: &str, m: &Modes, v: &RunView) -> Vec<Entry> {
    entries().filter(|e| matches(e, filter, m, v)).collect()
}

/// Asset items in the Unified Asset Palette for category `tab` and asset-scoped `filter`
/// (case-insensitive word match over item name and category keyword; never returns settings).
pub fn palette_items(tab: PaletteTab, filter: &str, m: &Modes) -> Vec<Item> {
    let mut out = Vec::new();
    if matches!(tab, PaletteTab::All | PaletteTab::Entities) {
        let order = m.walkers.library.order();
        if order.is_empty() && tab == PaletteTab::Entities {
            out.push(Item::Entity(0));
        } else {
            out.extend(order.into_iter().map(Item::Entity));
        }
    }
    if matches!(tab, PaletteTab::All | PaletteTab::Structures) {
        out.extend(m.structures.order().into_iter().map(Item::Structure));
    }
    if matches!(tab, PaletteTab::All | PaletteTab::LightsProps) {
        out.push(Item::Light(LightPlaceKind::Analytic));
        out.push(Item::Light(LightPlaceKind::VoxelLamp));
        for k in MediaPlaceKind::ALL {
            out.push(Item::Media(k));
        }
        for p in 0..crate::entities::bodies::PROP_COUNT {
            out.push(Item::Prop(p));
        }
    }
    let words: Vec<String> = filter.split_whitespace().map(str::to_lowercase).collect();
    if words.is_empty() {
        return out;
    }
    out.into_iter()
        .filter(|&item| {
            let name = item_display_name(m, item).to_lowercase();
            let cat = match item {
                Item::Entity(_) => "entity entities",
                Item::Structure(_) => "structure structures",
                Item::Light(_) => "light lights lamp",
                Item::Prop(_) => "prop props physics",
                Item::Media(_) => "media fog smoke fire plume volumetric",
            };
            words
                .iter()
                .all(|w| name.contains(w.as_str()) || cat.contains(w.as_str()))
        })
        .collect()
}
