use gpui::{hsla, px, rgb, App, BoxShadow, Global, Hsla, Rgba};
use gpui_kit::component::theme::{Theme, ThemeMode};

/// Restrained palette in the spirit of OpenCode / Hex: near-neutral surfaces,
/// one thin border tone, a monochrome primary action, and colour only for
/// status. Shared by every screen; no colour literals live outside this file.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Palette {
    pub bg: u32,
    pub fg: u32,
    pub card: u32,
    pub surface: u32,
    pub accent: u32,
    pub accent_fg: u32,
    pub secondary: u32,
    pub muted: u32,
    pub muted_fg: u32,
    pub border: u32,
    pub ring: u32,
    pub destructive: u32,
    pub sidebar: u32,
    pub success: u32,
    pub warning: u32,
    pub info: u32,
}

impl Palette {
    pub fn dark() -> Self {
        Self {
            bg: 0x121215,
            fg: 0xEDEDF0,
            card: 0x18181C,
            surface: 0x1E1E23,
            accent: 0xECECEF,
            accent_fg: 0x141416,
            secondary: 0x242428,
            muted: 0x1E1E22,
            muted_fg: 0x90909A,
            border: 0x2A2A30,
            ring: 0x6C9BFF,
            destructive: 0xF0716B,
            sidebar: 0x0B0B0D,
            success: 0x58C282,
            warning: 0xE3AC5B,
            info: 0x7FB8F2,
        }
    }

    pub fn light() -> Self {
        Self {
            bg: 0xFFFFFF,
            fg: 0x1A1A1D,
            card: 0xFFFFFF,
            surface: 0xFAFAFB,
            accent: 0x232327,
            accent_fg: 0xFFFFFF,
            secondary: 0xEFEFF1,
            muted: 0xF1F1F3,
            muted_fg: 0x70707A,
            border: 0xE4E4E8,
            ring: 0x3B73E8,
            destructive: 0xD1433C,
            sidebar: 0xF4F4F6,
            success: 0x22865A,
            warning: 0x9A6412,
            info: 0x2768C7,
        }
    }

    pub fn from_theme(theme: &str) -> Self {
        if theme == "light" {
            Self::light()
        } else {
            Self::dark()
        }
    }

    pub fn is_dark(&self) -> bool {
        self.bg == Self::dark().bg
    }

    /// Hover fill for one clickable row.
    pub fn bg_hover(&self) -> u32 {
        if self.is_dark() {
            0x1D1D21
        } else {
            0xECECEF
        }
    }

    /// Selected row fill.
    pub fn row_selected(&self) -> Rgba {
        if self.is_dark() {
            rgb(0xFFFFFF).opacity(0.08)
        } else {
            rgb(0x000000).opacity(0.06)
        }
    }

    pub fn card_hover(&self) -> u32 {
        if self.is_dark() {
            0x24242A
        } else {
            0xF0F0F2
        }
    }

    /// Card surface (kept opaque on purpose: flat hairline cards read cleaner
    /// than stacked glass, matching the reference apps).
    pub fn glass(&self) -> Rgba {
        rgb(self.card)
    }

    pub fn glass_strong(&self) -> Rgba {
        rgb(self.card)
    }

    pub fn glass_border(&self) -> Rgba {
        rgb(self.border)
    }

    pub fn glow(&self, amount: f32) -> Rgba {
        rgb(self.accent).opacity(amount)
    }

    /// Flat cards: elevation comes from the hairline border, not a blur.
    pub fn glass_shadow(&self) -> Vec<BoxShadow> {
        Vec::new()
    }

    pub fn variant_hex(&self, variant: &str) -> u32 {
        match variant {
            "success" => self.success,
            "error" => self.destructive,
            "warning" => self.warning,
            "info" => self.info,
            "accent" => self.accent,
            _ => self.muted_fg,
        }
    }

    pub fn hsla(&self, hex: u32, opacity: f32) -> Hsla {
        let c: Hsla = rgb(hex).into();
        let mut out = c;
        out.a = opacity;
        out
    }

    pub fn stop(&self, hex: u32, opacity: f32, pct: f32) -> gpui::LinearColorStop {
        gpui::linear_color_stop(self.hsla(hex, opacity), pct)
    }
}

pub struct ThemeGlobal(pub Palette);

impl Global for ThemeGlobal {}

pub fn palette_of(cx: &gpui::App) -> Palette {
    cx.try_global::<ThemeGlobal>()
        .map(|t| t.0)
        .unwrap_or_else(Palette::dark)
}

/// Keep the GPUI Kit component theme (buttons, switches, inputs, menus)
/// in step with our palette.
pub fn apply_kit_theme(p: &Palette, cx: &mut App) {
    let mode = if p.is_dark() {
        ThemeMode::Dark
    } else {
        ThemeMode::Light
    };
    Theme::change(mode, None, cx);
    let font_family = if cfg!(target_os = "windows") {
        "Segoe UI"
    } else if cfg!(target_os = "macos") {
        "SF Pro Text"
    } else {
        "Inter"
    };
    Theme::update(cx, |theme| {
        theme.font_family = font_family.into();
        theme.font_size = px(13.5);
        theme.radius = px(8.);
        theme.radius_lg = px(12.);
        let hover: Hsla = rgb(p.card_hover()).into();
        let c = &mut theme.colors;
        c.background = rgb(p.bg).into();
        c.foreground = rgb(p.fg).into();
        c.border = rgb(p.border).into();
        c.input = rgb(p.border).into();
        c.muted = rgb(p.muted).into();
        c.muted_foreground = rgb(p.muted_fg).into();
        c.secondary = rgb(p.secondary).into();
        c.secondary_foreground = rgb(p.fg).into();
        c.secondary_hover = hover;
        c.popover = rgb(p.card).into();
        c.popover_foreground = rgb(p.fg).into();
        c.accent = rgb(p.card_hover()).into();
        c.accent_foreground = rgb(p.fg).into();
        c.ring = rgb(p.ring).into();
        c.primary = rgb(p.accent).into();
        c.primary_foreground = rgb(p.accent_fg).into();
        c.primary_hover = rgb(p.fg).opacity(0.9).into();
        c.primary_active = rgb(p.fg).opacity(0.8).into();
        c.button_primary = rgb(p.accent).into();
        c.button_primary_foreground = rgb(p.accent_fg).into();
        c.button_primary_hover = rgb(p.fg).opacity(0.9).into();
        c.button_primary_active = rgb(p.fg).opacity(0.8).into();
        c.danger = rgb(p.destructive).into();
        c.success = rgb(p.success).into();
        c.warning = rgb(p.warning).into();
        c.sidebar = rgb(p.sidebar).into();
        c.sidebar_foreground = rgb(p.fg).into();
        c.sidebar_border = rgb(p.border).into();
        c.sidebar_accent = rgb(p.card_hover()).into();
        c.sidebar_accent_foreground = rgb(p.fg).into();
    });
}
