//! Quilldown's visual language, borrowed from Atrium Desktop's liquid glass:
//! translucent layered surfaces, hairline highlights, capsule controls and a
//! single calm blue accent. One palette type keeps light and dark in step.

use gpui_kit::*;
use quilldown::settings::ThemePref;

#[derive(Clone, Copy)]
pub struct Palette {
    pub dark: bool,
    pub bg_top: Hsla,
    pub bg_bottom: Hsla,
    pub glow_a: Hsla,
    pub glow_b: Hsla,
    pub glow_c: Hsla,
    pub glass: Hsla,
    pub glass_strong: Hsla,
    pub glass_soft: Hsla,
    pub glass_hover: Hsla,
    pub border: Hsla,
    pub border_soft: Hsla,
    pub text: Hsla,
    pub text_muted: Hsla,
    pub text_faint: Hsla,
    pub accent: Hsla,
    pub accent_hover: Hsla,
    pub accent_soft: Hsla,
    pub on_accent: Hsla,
    pub danger: Hsla,
    pub danger_soft: Hsla,
    pub success: Hsla,
    pub success_soft: Hsla,
    pub warn: Hsla,
    pub warn_soft: Hsla,
    pub card: Hsla,
    pub card_hover: Hsla,
    pub shadow: Hsla,
    pub tab_active: Hsla,
    pub tab_hover: Hsla,
    pub backdrop: Hsla,
}

/// Convert `0xRRGGBBAA` into a colour GPUI can paint.
pub fn c(hex: u32) -> Hsla {
    rgba(hex).into()
}

pub fn is_dark(pref: ThemePref, window: &Window) -> bool {
    match pref {
        ThemePref::Light => false,
        ThemePref::Dark => true,
        ThemePref::System => matches!(
            window.appearance(),
            WindowAppearance::Dark | WindowAppearance::VibrantDark
        ),
    }
}

pub fn palette(dark: bool) -> Palette {
    if dark {
        Palette {
            dark: true,
            bg_top: c(0x0B1118FF),
            bg_bottom: c(0x121C27FF),
            glow_a: c(0x3A8CFF38),
            glow_b: c(0x2DD4BF26),
            glow_c: c(0x8B5CF61F),
            glass: c(0x17222EBA),
            glass_strong: c(0x1B2836F5),
            glass_soft: c(0xFFFFFF0F),
            glass_hover: c(0xFFFFFF1C),
            border: c(0xFFFFFF24),
            border_soft: c(0xFFFFFF14),
            text: c(0xF2F6FBFF),
            text_muted: c(0xAFBDCEFF),
            text_faint: c(0x8496AAFF),
            accent: c(0x5AB0FFFF),
            accent_hover: c(0x82C4FFFF),
            accent_soft: c(0x5AB0FF29),
            on_accent: c(0x06121FFF),
            danger: c(0xFF7A7AFF),
            danger_soft: c(0xFF7A7A24),
            success: c(0x55DDA0FF),
            success_soft: c(0x55DDA024),
            warn: c(0xF2B65CFF),
            warn_soft: c(0xF2B65C24),
            card: c(0xFFFFFF0D),
            card_hover: c(0xFFFFFF16),
            shadow: c(0x00000070),
            tab_active: c(0xFFFFFF1A),
            tab_hover: c(0xFFFFFF0D),
            backdrop: c(0x02060CC2),
        }
    } else {
        Palette {
            dark: false,
            bg_top: c(0xEEF4FAFF),
            bg_bottom: c(0xE3ECF6FF),
            glow_a: c(0x388EFF3D),
            glow_b: c(0x2DC8B42E),
            glow_c: c(0x9678FA26),
            glass: c(0xFFFFFFB8),
            glass_strong: c(0xFFFFFFF0),
            glass_soft: c(0xFFFFFF70),
            glass_hover: c(0xFFFFFFA6),
            border: c(0xFFFFFFD9),
            border_soft: c(0x1B355C17),
            text: c(0x142033FF),
            text_muted: c(0x58697FFF),
            text_faint: c(0x8795A8FF),
            accent: c(0x1F6FEBFF),
            accent_hover: c(0x155BC9FF),
            accent_soft: c(0x1F6FEB1C),
            on_accent: c(0xFFFFFFFF),
            danger: c(0xD14343FF),
            danger_soft: c(0xD143431C),
            success: c(0x15875AFF),
            success_soft: c(0x15875A1C),
            warn: c(0xB06A12FF),
            warn_soft: c(0xB06A121C),
            card: c(0xFFFFFF8F),
            card_hover: c(0xFFFFFFB8),
            shadow: c(0x1B355C26),
            tab_active: c(0xFFFFFFE0),
            tab_hover: c(0xFFFFFF66),
            backdrop: c(0x0A162866),
        }
    }
}

/// Typography helpers. Segoe UI Variable ships with Windows 11 and falls back
/// to the system UI font elsewhere; Cascadia Code / Consolas handle source.
pub const UI_FONT: &str = "Segoe UI Variable Text";
pub const UI_FONT_DISPLAY: &str = "Segoe UI Variable Display";
pub const MONO_FONT: &str = "Consolas";
