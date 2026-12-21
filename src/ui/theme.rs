use egui::{Color32, CornerRadius, FontData, FontDefinitions, FontFamily, Stroke, Visuals};
use std::sync::Arc;

// Original Deep Slate & Electric Cyan Palette
pub const BG_SIDEBAR: Color32 = Color32::from_rgb(11, 17, 32);       // #0B1120
pub const BG_MAIN: Color32 = Color32::from_rgb(15, 23, 42);          // #0F172A
pub const BG_CARD: Color32 = Color32::from_rgb(24, 34, 54);          // #182236
pub const BG_CARD_HOVER: Color32 = Color32::from_rgb(34, 48, 74);    // #22304A
pub const BG_PILL: Color32 = Color32::from_rgb(30, 41, 59);          // #1E293B
pub const ACCENT_PRIMARY: Color32 = Color32::from_rgb(14, 165, 233); // #0EA5E9 (Electric Cyan)
pub const ACCENT_PRIMARY_DARK: Color32 = Color32::from_rgb(2, 132, 199);
pub const ACCENT_EMERALD: Color32 = Color32::from_rgb(16, 185, 129); // #10B981
pub const ACCENT_AMBER: Color32 = Color32::from_rgb(245, 158, 11);   // #F59E0B
pub const ACCENT_DANGER: Color32 = Color32::from_rgb(239, 68, 68);   // #EF4444
pub const TEXT_PRIMARY: Color32 = Color32::from_rgb(241, 245, 249);  // #F1F5F9
pub const TEXT_SECONDARY: Color32 = Color32::from_rgb(148, 163, 184);// #94A3B8
pub const BORDER_SUBTLE: Color32 = Color32::from_rgb(43, 56, 82);    // #2B3852

pub fn apply_theme_and_fonts(ctx: &egui::Context, lang: crate::i18n::Lang) {
    setup_cjk_fonts(ctx, lang);

    let mut visuals = Visuals::dark();
    visuals.window_fill = BG_MAIN;
    visuals.panel_fill = BG_MAIN;
    visuals.faint_bg_color = BG_CARD;
    visuals.extreme_bg_color = BG_SIDEBAR;
    visuals.override_text_color = Some(TEXT_PRIMARY);

    visuals.widgets.noninteractive.bg_fill = BG_CARD;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, BORDER_SUBTLE);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, TEXT_PRIMARY);
    visuals.widgets.noninteractive.corner_radius = CornerRadius::same(8);

    visuals.widgets.noninteractive.weak_bg_fill = BG_CARD;
    visuals.widgets.inactive.bg_fill = BG_PILL;
    visuals.widgets.inactive.weak_bg_fill = BG_PILL;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, BORDER_SUBTLE);
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, TEXT_PRIMARY);
    visuals.widgets.inactive.corner_radius = CornerRadius::same(8);

    visuals.widgets.hovered.bg_fill = BG_CARD_HOVER;
    visuals.widgets.hovered.weak_bg_fill = BG_CARD_HOVER;
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, ACCENT_PRIMARY);
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, Color32::WHITE);
    visuals.widgets.hovered.corner_radius = CornerRadius::same(8);

    visuals.widgets.active.bg_fill = ACCENT_PRIMARY_DARK;
    visuals.widgets.active.weak_bg_fill = ACCENT_PRIMARY_DARK;
    visuals.widgets.active.bg_stroke = Stroke::new(1.0_f32, ACCENT_PRIMARY);
    visuals.widgets.active.fg_stroke = Stroke::new(1.0_f32, Color32::WHITE);
    visuals.widgets.active.corner_radius = CornerRadius::same(8);

    visuals.widgets.open.bg_fill = BG_CARD_HOVER;
    visuals.widgets.open.weak_bg_fill = BG_CARD_HOVER;
    visuals.widgets.open.bg_stroke = Stroke::new(1.0_f32, ACCENT_PRIMARY);
    visuals.widgets.open.fg_stroke = Stroke::new(1.0_f32, Color32::WHITE);
    visuals.widgets.open.corner_radius = CornerRadius::same(8);

    visuals.selection.bg_fill = ACCENT_PRIMARY.linear_multiply(0.32);
    visuals.selection.stroke = Stroke::new(1.0_f32, ACCENT_PRIMARY);

    // Force the dark theme so default egui widgets (buttons, checkboxes,
    // menus) do not fall back to the OS light theme and render white.
    ctx.set_theme(egui::ThemePreference::Dark);
    ctx.all_styles_mut(|style| {
        style.visuals = visuals.clone();
    });
}

/// Re-apply only the CJK font priority for the selected UI language.
pub fn apply_fonts_for_language(ctx: &egui::Context, lang: crate::i18n::Lang) {
    setup_cjk_fonts(ctx, lang);
}

const LATIN_FAMILY_NAME: &str = "latin_primary";

/// Font family that prefers the bundled Latin fonts and falls back to CJK.
/// Used for displayed filesystem paths so backslash renders as `\` even when
/// a Japanese CJK font is primary for the UI.
pub fn latin_font_family() -> FontFamily {
    FontFamily::Name(Arc::from(LATIN_FAMILY_NAME))
}

fn setup_cjk_fonts(ctx: &egui::Context, lang: crate::i18n::Lang) {
    let mut fonts = FontDefinitions::default();

    let font_slots: &[(&str, &[&str])] = &[
        (
            "cjk_jp",
            &[
                r"C:\Windows\Fonts\YuGothM.ttc",
                r"C:\Windows\Fonts\YuGothR.ttc",
                r"C:\Windows\Fonts\meiryo.ttc",
            ],
        ),
        (
            "cjk_sc",
            &[r"C:\Windows\Fonts\msyh.ttc", r"C:\Windows\Fonts\simhei.ttf"],
        ),
        ("cjk_tc", &[r"C:\Windows\Fonts\msjh.ttc"]),
    ];

    // Order CJK fallbacks by UI language so Chinese text does not fall back to
    // Japanese glyph variants for shared Han characters.
    let order: [usize; 3] = match lang {
        2 => [1, 0, 2], // ChineseSimp: YaHei/SimHei first
        3 => [2, 0, 1], // ChineseTrad: JhengHei first
        _ => [0, 1, 2], // Japanese / Latin languages: Yu Gothic first
    };

    let default_prop = fonts
        .families
        .get(&FontFamily::Proportional)
        .cloned()
        .unwrap_or_default();
    let default_mono = fonts
        .families
        .get(&FontFamily::Monospace)
        .cloned()
        .unwrap_or_default();

    let mut cjk_names: Vec<String> = Vec::new();
    for slot_idx in order {
        let (name, paths) = &font_slots[slot_idx];
        for path in *paths {
            if let Ok(bytes) = std::fs::read(path) {
                fonts
                    .font_data
                    .insert((*name).to_owned(), Arc::new(FontData::from_owned(bytes)));
                cjk_names.push((*name).to_owned());
                break;
            }
        }
    }

    // Dedicated Latin-first family for filesystem paths.
    let mut path_family = default_prop.clone();
    path_family.extend(cjk_names.iter().cloned());
    fonts.families.insert(latin_font_family(), path_family);

    // CJK UI languages use their own font for Latin glyphs too, so mixed text
    // such as "(0 デバイス)" or "USB・PnP" shares one baseline and weight.
    // Latin UI languages keep the bundled Latin font first and use CJK only as
    // a fallback.
    let cjk_ui = matches!(lang, 0 | 2 | 3);
    let mut proportional = if cjk_ui {
        cjk_names.clone()
    } else {
        default_prop
    };
    let mut monospace = if cjk_ui {
        cjk_names.clone()
    } else {
        default_mono
    };
    if cjk_ui {
        proportional.extend(fonts.families.get(&FontFamily::Proportional).cloned().unwrap_or_default());
        monospace.extend(fonts.families.get(&FontFamily::Monospace).cloned().unwrap_or_default());
    } else {
        proportional.extend(cjk_names.iter().cloned());
        monospace.extend(cjk_names.iter().cloned());
    }
    fonts.families.insert(FontFamily::Proportional, proportional);
    fonts.families.insert(FontFamily::Monospace, monospace);

    ctx.set_fonts(fonts);
}
