//! The toggle table's entry macros: a lighting toggle, a diagnosis switch and a voxel colour
//! toggle, each a [`super::Toggle`] of its group and row.

/// A lighting toggle: `hud::Modes::press` of its mode, bound to `key` or (without one) the
/// menu's only.
macro_rules! lighting {
    ($key:ident, $name:literal, $mode:ident, $get:expr) => {
        lighting!(@ Press::Key(KeyCode::$key, None), $name, $mode, $get)
    };
    ($name:literal, $mode:ident, $get:expr) => {
        lighting!(@ Press::Menu, $name, $mode, $get)
    };
    (@ $press:expr, $name:literal, $mode:ident, $get:expr) => {
        Toggle {
            press: $press,
            name: $name,
            group: Group::Lighting,
            row: HudRow::Lighting,
            get: $get,
            flip: |m, now| m.press(hud::ModeKey::$mode, now),
            needs: None,
            number: None,
        }
    };
}

/// A diagnosis switch of the debug page (menu only, free when off): its mode in words on the
/// lighting row and in the banner, which a flip shows again from `now`.
macro_rules! diag {
    ($name:literal, $get:expr, $set:expr) => {
        Toggle {
            press: Press::Menu,
            name: $name,
            group: Group::Debug,
            row: HudRow::Lighting,
            get: $get,
            flip: |m, now| {
                let set: fn(&mut Modes) = $set;
                set(m);
                m.banner_at = now;
            },
            needs: None,
            number: None,
        }
    };
}

/// A menu-only toggle of the voxels' colour, named on the look row.
macro_rules! color {
    ($name:literal, $get:expr, $set:expr) => {
        Toggle {
            press: Press::Menu,
            name: $name,
            group: Group::Look,
            row: HudRow::Look,
            get: $get,
            flip: |m, _| {
                let set: fn(&mut Modes) = $set;
                set(m);
            },
            needs: None,
            number: None,
        }
    };
}

/// A menu entry of the outdoor media (ADR-0030): a switch of `AerialSettings` field `$field`,
/// its banner `$name on` or `$name off`, on page `$group`; it needs a sky.
macro_rules! media {
    ($name:literal, $group:ident, $field:ident) => {
        Toggle {
            press: Press::Menu,
            name: $name,
            group: Group::$group,
            row: HudRow::Lighting,
            get: |m| hud::media_word($name, m.aerial.$field),
            flip: |m, _| m.aerial.$field = !m.aerial.$field,
            needs: Some(Needs::Sky),
            number: None,
        }
    };
}
