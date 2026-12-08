//! The Rust half of the Cinema look whose palette is `Theme.standard`
//! (`slint/theme.slint`): the accent presets, the card and button style
//! presets, and the derivations (accent, accent-tinted surfaces, true black)
//! both apps apply to their generated `ThemePalette` before `Theme.current`.
//!
//! This crate has no Slint dependency (it only ships sources), so the
//! derivations are macros over the host's generated palette type. Callers need
//! `slint` and `i_slint_core` (for gradient stops) as dependencies.

/// The Cinema surface ramp, as `0xRRGGBB`. Raised surfaces only step up in
/// lightness, never bluer. The same values are baked into `Theme.standard`.
pub const CANVAS: u32 = 0x12100e;
pub const SUNK: u32 = 0x0c0b09;
pub const RAISED: u32 = 0x1b1815;
pub const OVERLAY: u32 = 0x23201c;
pub const CONTROL: u32 = 0x2a2622;
pub const HOVER: u32 = 0x36302a;
pub const OUTLINE: u32 = 0x3a342e;
/// Text: >= 15:1, >= 9:1 and >= 4.8:1 on every surface up to `CONTROL`.
pub const TEXT: u32 = 0xf4efe8;
pub const TEXT_2: u32 = 0xc9c0b5;
pub const TEXT_META: u32 = 0xb8afa4;
pub const TEXT_3: u32 = 0xa39a90;
pub const TEXT_DISABLED: u32 = 0x6a625a;

/// One accent preset. `mark` draws progress, dots and selected icons; `fill`
/// is the one filled button, with `ink` on it (>= 5:1 for every preset: dark
/// ink on bright accents, white on violet); `soft` is the accent as text on
/// dark surfaces; `dark` backs selected controls and badges.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Accent {
    pub mark: u32,
    pub fill: u32,
    pub soft: u32,
    pub hover: u32,
    pub pressed: u32,
    pub dark: u32,
    pub ink: u32,
    /// The hue the accent-tinted surfaces derive from. It is the kit's
    /// original preset hue, because `Theme` bakes one artwork fade per preset
    /// for that hue; Cinema's warmer amber mark would leave a seam where the
    /// fade meets the canvas.
    pub tint: u32,
}

/// The accent presets in settings order: violet (the default), orange, blue,
/// teal, rose, cyan, amber, lime. Indices are persisted by both apps.
pub const ACCENTS: [Accent; 8] = [
    accent(
        0x8b5cf6, 0x7c4df0, 0xb9a3ff, 0x8255f0, 0x6d3fe0, 0x3a2a6e, 0xffffff, 0x8b5cf6,
    ),
    accent(
        0xff8b35, 0xff8b35, 0xffbd88, 0xffa157, 0xed7620, 0x783b15, 0x1a0c04, 0xff8b35,
    ),
    accent(
        0x67a9ff, 0x67a9ff, 0xa4ccff, 0x82baff, 0x4890ea, 0x244975, 0x0b1420, 0x67a9ff,
    ),
    accent(
        0x36d0b4, 0x36d0b4, 0x86e5d4, 0x5cddc5, 0x18b79d, 0x18594e, 0x06201b, 0x36d0b4,
    ),
    accent(
        0xfb7185, 0xfb7185, 0xfdb1bc, 0xff8d9e, 0xed5d74, 0x762636, 0x1f0a0e, 0xfb7185,
    ),
    accent(
        0x22d3ee, 0x22d3ee, 0x91eaf6, 0x5cdeef, 0x0db7d0, 0x115666, 0x04191d, 0x22d3ee,
    ),
    accent(
        0xf5b544, 0xe9a914, 0xffc766, 0xf2b52e, 0xd99a0b, 0x5c430c, 0x1a1206, 0xfbbf24,
    ),
    accent(
        0xa3e635, 0xa3e635, 0xcff18a, 0xb9ed5c, 0x8ccd21, 0x425c13, 0x142004, 0xa3e635,
    ),
];

#[allow(clippy::too_many_arguments)]
const fn accent(
    mark: u32,
    fill: u32,
    soft: u32,
    hover: u32,
    pressed: u32,
    dark: u32,
    ink: u32,
    tint: u32,
) -> Accent {
    Accent {
        mark,
        fill,
        soft,
        hover,
        pressed,
        dark,
        ink,
        tint,
    }
}

/// The preset at a persisted index; unknown indices fall back to violet.
pub fn accent_preset(index: i32) -> &'static Accent {
    usize::try_from(index)
        .ok()
        .and_then(|index| ACCENTS.get(index))
        .unwrap_or(&ACCENTS[0])
}

/// Corner shape of covers, cards, lists and panels (Settings → Look and feel).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "snake_case"))]
pub enum CardStyle {
    #[default]
    Rounded,
    Soft,
    Square,
}

impl CardStyle {
    pub fn from_index(index: i32) -> Self {
        match index {
            1 => Self::Soft,
            2 => Self::Square,
            _ => Self::Rounded,
        }
    }

    pub fn index(self) -> i32 {
        match self {
            Self::Rounded => 0,
            Self::Soft => 1,
            Self::Square => 2,
        }
    }

    /// Corner radius in logical pixels.
    pub fn radius(self) -> u32 {
        match self {
            Self::Rounded => 12,
            Self::Soft => 6,
            Self::Square => 0,
        }
    }

    /// The one-time reading of an old free card corner radius setting.
    pub fn from_legacy_radius(radius: u32) -> Self {
        match radius {
            0 => Self::Square,
            1..=7 => Self::Soft,
            _ => Self::Rounded,
        }
    }
}

/// Corner shape of buttons, chips, filter pills and icon buttons.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "snake_case"))]
pub enum ButtonStyle {
    #[default]
    Pill,
    Rounded,
    Square,
}

impl ButtonStyle {
    pub fn from_index(index: i32) -> Self {
        match index {
            1 => Self::Rounded,
            2 => Self::Square,
            _ => Self::Pill,
        }
    }

    pub fn index(self) -> i32 {
        match self {
            Self::Pill => 0,
            Self::Rounded => 1,
            Self::Square => 2,
        }
    }

    /// Corner radius in logical pixels; controls cap it at half their height,
    /// so Pill is fully round (and round icon buttons stay circles).
    pub fn radius(self) -> u32 {
        match self {
            Self::Pill => BUTTON_PILL_RADIUS,
            Self::Rounded => 8,
            Self::Square => 2,
        }
    }

    /// The one-time reading of an old free button corner radius setting.
    pub fn from_legacy_radius(radius: u32) -> Self {
        match radius {
            0..=2 => Self::Square,
            3..=15 => Self::Rounded,
            _ => Self::Pill,
        }
    }
}

/// Radius large enough for every control to cap at half its height.
pub const BUTTON_PILL_RADIUS: u32 = 100;

/// Gap between cards in logical pixels: 8, or 4 with the Compact switch.
pub fn card_gap(compact: bool) -> u32 {
    if compact { 4 } else { 8 }
}

/// `0xRRGGBB` as an opaque `slint::Color`.
#[macro_export]
macro_rules! cinema_rgb {
    ($value:expr) => {{
        let value: u32 = $value;
        ::slint::Color::from_rgb_u8((value >> 16) as u8, (value >> 8) as u8, value as u8)
    }};
    ($value:expr, $alpha:expr) => {{
        let value: u32 = $value;
        ::slint::Color::from_argb_u8($alpha, (value >> 16) as u8, (value >> 8) as u8, value as u8)
    }};
}

/// Set the accent roles of a host `ThemePalette` from
/// [`accent_preset`]`(index)`. Accent roles stay separate from status badges,
/// service branding and neutral surfaces. Filled actions are a solid `fill`
/// with `ink`, without a glow edge; focus stays the neutral white ring.
#[macro_export]
macro_rules! cinema_apply_accent {
    ($palette:expr, $index:expr) => {{
        use $crate::cinema_rgb as rgb;
        let a = $crate::cinema::accent_preset($index);
        let p = &mut $palette;
        p.accent = rgb!(a.mark);
        p.accent_soft = rgb!(a.soft);
        p.accent_vivid = rgb!(a.soft);
        p.accent_hover = rgb!(a.hover);
        p.accent_pressed = rgb!(a.pressed);
        p.on_accent = rgb!(a.ink);
        p.toggle_knob_active = rgb!(a.ink);
        p.focus_soft = rgb!(a.mark, 96);
        p.text_selected = rgb!(a.soft);
        p.selection_fill = rgb!(a.dark);
        p.selection_wash = rgb!(a.mark, 43);
        p.input_selection = rgb!(a.mark, 85);
        p.search_icon_focused = rgb!(a.soft);
        p.search_active_wash = rgb!(a.mark, 36);
        p.settings_selected_wash = rgb!(a.mark, 34);
        p.primary_button_border = ::slint::Color::from_argb_u8(0, 0, 0, 0);
        p.pairing_prompt = rgb!(a.dark);
        p.text_download = rgb!(a.soft);
        p.stream_download = rgb!(a.dark);
        p.download_track = rgb!(a.mark, 64);
        p.text_search_match = rgb!(a.soft);
        p.text_episode_counter = rgb!(a.soft);
        // Number/status badges keep white text on a darker accent fill.
        p.episode_number_badge = rgb!(a.dark, 240);
        p.episode_number_border = rgb!(a.mark);
        p.text_calendar_today = rgb!(a.soft);
        p.text_tracking_notice = rgb!(a.soft);
        p.nav_selected = rgb!(a.mark, 43);
        p.player_progress_fill = rgb!(a.mark);
        p.primary_button = ::slint::Brush::SolidColor(rgb!(a.fill));
        p.primary_button_hover = ::slint::Brush::SolidColor(rgb!(a.hover));
        p.progress_fill = ::slint::Brush::SolidColor(rgb!(a.mark));
    }};
}

/// Derive a restrained surface ramp from an accent hue (`slint::Color`,
/// normally `rgb!(accent_preset(i).tint)`). Equal peak channel values keep the
/// presets similarly dark; lightness steps keep cards and menus distinct.
/// Scrims, semantic badges, text and artwork stay neutral.
#[macro_export]
macro_rules! cinema_apply_background_tint {
    ($palette:expr, $tint:expr) => {{
        use ::i_slint_core::graphics::{GradientStop, LinearGradientBrush};
        use ::slint::{Brush, Color};
        let accent: Color = $tint;
        let p = &mut $palette;
        let peak = u16::from(accent.red().max(accent.green()).max(accent.blue())).max(1);
        let surface = |level: u8| {
            let channel = |value: u8| level + (u16::from(value) * 12 / peak) as u8;
            Color::from_rgb_u8(
                channel(accent.red()),
                channel(accent.green()),
                channel(accent.blue()),
            )
        };
        let canvas = surface(12);
        let card = surface(22);
        let popup = surface(28);
        let control = surface(32);
        let hover = surface(42);
        p.canvas = canvas;
        p.artwork_canvas = canvas;
        p.artwork_backdrop = canvas;
        p.nav_bottom = canvas;
        p.nav_rail = canvas;
        p.scrim_artwork = canvas;
        p.card = card.into();
        p.popup = popup;
        p.popup_divider = surface(45);
        p.category_panel = popup;
        p.control = control;
        p.settings_control = control;
        p.hero_control = control;
        p.hero_metadata_badge = card;
        p.stream_card = card;
        p.season_card = card;
        p.episode_card = card;
        p.scrim_episode_card = card;
        p.episode_placeholder = card;
        p.episode_toolbar = card;
        p.episode_search = popup;
        p.episode_empty_panel = card;
        p.home_artwork_placeholder = card;
        p.calendar_control = control;
        p.tracking_control = control;
        p.tracking_mapping = card;
        p.tracking_panel = popup;
        p.tracking_service_control = control;
        p.player_menu = popup;
        p.control_hover = hover;
        p.input_hover = hover;
        p.settings_control_hover = hover;
        p.hero_control_hover = hover;
        p.detail_filter_hover = hover;
        p.episode_search_hover = hover;
        p.tracking_control_hover = hover;
        p.control_border = surface(55);
        p.step_border = surface(55);
        p.slider_track = surface(42);
        p.season_scrim = Brush::LinearGradient(LinearGradientBrush::new(
            180.0,
            [
                GradientStop {
                    position: 0.0,
                    color: Color::from_argb_u8(0, canvas.red(), canvas.green(), canvas.blue()),
                },
                GradientStop {
                    position: 1.0,
                    color: Color::from_argb_u8(192, canvas.red(), canvas.green(), canvas.blue()),
                },
            ],
        ));
    }};
}

/// True black (OLED): canvas, navigation, cards and controls go to #000 while
/// accents, status badges and artwork stay intact; outlines carry the
/// separation. `$season_scrim` is `Theme.black_season_scrim`.
#[macro_export]
macro_rules! cinema_apply_true_black {
    ($palette:expr, $season_scrim:expr) => {{
        let p = &mut $palette;
        let black = ::slint::Color::from_rgb_u8(0, 0, 0);
        p.canvas = black;
        p.artwork_canvas = black;
        p.artwork_backdrop = black;
        p.nav_bottom = black;
        p.nav_rail = black;
        p.scrim_artwork = black;
        p.episode_card = black;
        p.scrim_episode_card = black;
        p.season_scrim = $season_scrim;
        p.card = black.into();
        p.popup = black;
        p.category_panel = black;
        p.control = black;
        p.hero_control = black;
        p.hero_metadata_badge = black;
        p.settings_control = black;
        p.stream_card = black;
        p.season_card = black;
        p.episode_placeholder = black;
        p.episode_toolbar = black;
        p.episode_search = black;
        p.episode_empty_panel = black;
        p.home_artwork_placeholder = black;
        p.calendar_control = black;
        p.tracking_control = black;
        p.tracking_mapping = black;
        p.tracking_panel = black;
        p.tracking_service_control = black;
        p.player_menu = black;
        let hover = ::slint::Color::from_rgb_u8(18, 18, 18);
        p.control_hover = hover;
        p.hero_control_hover = hover;
        p.detail_filter_hover = hover;
        p.input_hover = hover;
        p.settings_control_hover = hover;
        p.tracking_control_hover = hover;
        p.popup_divider = ::slint::Color::from_rgb_u8(32, 32, 32);
        let outline = ::slint::Color::from_rgb_u8(48, 48, 48);
        p.control_border = outline;
        p.step_border = outline;
        p.border_soft = ::slint::Color::from_argb_u8(48, 255, 255, 255);
        p.border_card = ::slint::Color::from_argb_u8(32, 255, 255, 255);
        p.border_subtle = ::slint::Color::from_argb_u8(24, 255, 255, 255);
    }};
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn presets_round_trip_and_read_legacy_radii() {
        for style in [CardStyle::Rounded, CardStyle::Soft, CardStyle::Square] {
            assert_eq!(CardStyle::from_index(style.index()), style);
        }
        for style in [ButtonStyle::Pill, ButtonStyle::Rounded, ButtonStyle::Square] {
            assert_eq!(ButtonStyle::from_index(style.index()), style);
        }
        assert_eq!(CardStyle::from_legacy_radius(10), CardStyle::Rounded);
        assert_eq!(CardStyle::from_legacy_radius(4), CardStyle::Soft);
        assert_eq!(ButtonStyle::from_legacy_radius(8), ButtonStyle::Rounded);
        assert_eq!(ButtonStyle::from_legacy_radius(24), ButtonStyle::Pill);
        assert_eq!(accent_preset(42), &ACCENTS[0]);
    }
}
