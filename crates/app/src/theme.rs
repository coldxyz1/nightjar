//! Fonts, sizes and the shades that are the same for every song.

use egui::{Color32, FontData, FontDefinitions, FontFamily, FontId};
use std::sync::Arc;

pub const TEXT: Color32 = Color32::from_rgb(248, 248, 255);
pub const SOFT: Color32 = Color32::from_rgb(211, 214, 240);
pub const FAINT: Color32 = Color32::from_rgb(188, 193, 223);
/// Text on the accent colour.
pub const INK: Color32 = Color32::from_rgb(21, 17, 47);
pub const DANGER: Color32 = Color32::from_rgb(255, 174, 178);

pub const ROSE: Color32 = Color32::from_rgb(255, 142, 189);
pub const IRIS: Color32 = Color32::from_rgb(185, 164, 255);
pub const ICE: Color32 = Color32::from_rgb(147, 222, 255);

pub fn white(a: f32) -> Color32 {
    Color32::from_white_alpha((a * 255.0) as u8)
}
pub fn night(a: f32) -> Color32 {
    Color32::from_rgba_unmultiplied(10, 11, 32, (a * 255.0) as u8)
}

fn family(name: &str) -> FontFamily {
    FontFamily::Name(name.into())
}
pub fn body(size: f32) -> FontId {
    FontId::new(size, FontFamily::Proportional)
}
pub fn bold(size: f32) -> FontId {
    FontId::new(size, family("bold"))
}
pub fn serif(size: f32) -> FontId {
    FontId::new(size, family("serif"))
}
pub fn icon(size: f32) -> FontId {
    FontId::new(size, family("icons"))
}
pub fn icon_fill(size: f32) -> FontId {
    FontId::new(size, family("fill"))
}

/// Song titles come in every script. The system's own fonts cover the ones ours don't, and they're
/// mapped, not loaded, so they take no memory until a letter from them is drawn.
#[derive(Default)]
pub struct Fonts {
    system: Vec<(String, &'static [u8], u32)>,
    tried: Vec<char>,
    fresh: bool,
}

const SYSTEM: [(&str, u32); 12] = [
    ("segoeui.ttf", 0),
    ("YuGothM.ttc", 0),
    ("msyh.ttc", 0),
    ("malgun.ttf", 0),
    ("LeelawUI.ttf", 0),
    ("Nirmala.ttc", 0),
    ("seguisym.ttf", 0),
    ("seguiemj.ttf", 0),
    ("DejaVuSans.ttf", 0),
    ("NotoSansCJK-Regular.ttc", 0),
    ("WenQuanYi Zen Hei.ttf", 0),
    ("ipag.ttf", 0),
];

impl Fonts {
    pub fn install(&self, ctx: &egui::Context) {
        let mut d = FontDefinitions::empty();
        let own: [(&str, &'static [u8]); 5] = [
            ("medium", include_bytes!("../../../assets/fonts/InstrumentSans-Medium.ttf")),
            ("bold", include_bytes!("../../../assets/fonts/InstrumentSans-Bold.ttf")),
            ("serif", include_bytes!("../../../assets/fonts/Fraunces-SemiBoldItalic.ttf")),
            ("icons", include_bytes!("../../../assets/fonts/Icons.ttf")),
            ("fill", include_bytes!("../../../assets/fonts/IconsFill.ttf")),
        ];
        for (name, data) in own {
            d.font_data.insert(name.into(), Arc::new(FontData::from_static(data)));
        }
        let mut rest: Vec<String> = Vec::new();
        for (name, data, index) in &self.system {
            let mut f = FontData::from_static(data);
            f.index = *index;
            d.font_data.insert(name.clone(), Arc::new(f));
            rest.push(name.clone());
        }
        let list = |first: &str| std::iter::once(first.to_owned()).chain(rest.iter().cloned()).collect::<Vec<_>>();
        d.families.insert(FontFamily::Proportional, list("medium"));
        d.families.insert(FontFamily::Monospace, list("medium"));
        d.families.insert(family("bold"), list("bold"));
        d.families.insert(family("serif"), list("serif"));
        d.families.insert(family("icons"), vec!["icons".into()]);
        d.families.insert(family("fill"), vec!["fill".into()]);
        // Fonts that are the same as before wouldn't be taken in again.
        if self.fresh {
            d.families.insert(family("fresh"), vec!["icons".into()]);
        }
        ctx.set_fonts(d);
    }

    /// Lets go of the letters drawn so far. The large ones of the full-screen lyrics take megabytes.
    pub fn forget_letters(&mut self, ctx: &egui::Context) {
        self.fresh = !self.fresh;
        self.install(ctx);
    }

    /// Looks for a system font when a text has letters that ours lack.
    pub fn cover(&mut self, ctx: &egui::Context, text: &str) {
        if text.is_ascii() {
            return;
        }
        let missing: Vec<char> = text
            .chars()
            .filter(|c| *c > '\u{24f}' && !c.is_whitespace() && !('\u{2010}'..='\u{2026}').contains(c) && !self.tried.contains(c))
            .collect();
        if missing.is_empty() {
            return;
        }
        let mut changed = false;
        for c in missing {
            // One letter stands for its script: nearby letters are in the same font.
            if self.tried.len() > 4000 {
                self.tried.clear();
            }
            self.tried.push(c);
            if self.system.iter().any(|(_, data, i)| has(data, *i, c)) {
                continue;
            }
            for (file, index) in SYSTEM {
                if self.system.iter().any(|(n, ..)| n == file) {
                    continue;
                }
                let Some(data) = map(file) else { continue };
                if has(data, index, c) {
                    self.system.push((file.into(), data, index));
                    changed = true;
                    break;
                }
            }
        }
        if changed {
            self.install(ctx);
        }
    }
}

fn has(data: &[u8], index: u32, c: char) -> bool {
    skrifa::FontRef::from_index(data, index).is_ok_and(|f| {
        use skrifa::MetadataProvider;
        f.charmap().map(c).is_some_and(|g| g.to_u32() != 0)
    })
}

fn map(file: &str) -> Option<&'static [u8]> {
    let mut dirs: Vec<std::path::PathBuf> = Vec::new();
    if cfg!(windows) {
        dirs.push(std::path::PathBuf::from(std::env::var_os("WINDIR")?).join("Fonts"));
    } else {
        for d in ["/usr/share/fonts/truetype/dejavu", "/usr/share/fonts/opentype/noto", "/usr/share/fonts/truetype/wqy", "/usr/share/fonts/opentype/ipafont-gothic"] {
            dirs.push(d.into());
        }
    }
    let file = dirs.iter().find_map(|d| std::fs::File::open(d.join(file)).ok())?;
    // SAFETY: a system font isn't changed while it's open, and the mapping is kept for good.
    let map = unsafe { memmap2::Mmap::map(&file) }.ok()?;
    Some(Box::leak(Box::new(map)))
}

pub fn style(ctx: &egui::Context) {
    ctx.set_theme(egui::Theme::Dark);
    ctx.options_mut(|o| {
        o.zoom_with_keyboard = false;
        o.max_passes = std::num::NonZeroUsize::new(1).unwrap();
    });
    ctx.all_styles_mut(|s| {
        s.interaction.selectable_labels = false;
        s.interaction.tooltip_delay = 0.35;
        s.animation_time = 0.0;
        s.visuals.text_options.max_texture_side = 1024;
        s.visuals.panel_fill = Color32::TRANSPARENT;
        s.visuals.window_fill = Color32::from_rgb(32, 33, 65);
        s.visuals.window_stroke = egui::Stroke::new(1.0f32, white(0.16));
        s.visuals.popup_shadow = egui::Shadow { offset: [0, 8], blur: 24, spread: 0, color: Color32::from_black_alpha(110) };
        s.visuals.menu_corner_radius = 12.into();
        s.visuals.extreme_bg_color = white(0.06);
        s.visuals.override_text_color = Some(TEXT);
        s.visuals.selection.bg_fill = Color32::from_rgb(88, 75, 156);
        s.visuals.text_cursor.stroke = egui::Stroke::new(2.0f32, TEXT);
        s.spacing.item_spacing = egui::vec2(8.0, 6.0);
        s.spacing.menu_margin = egui::Margin::same(6);
        s.spacing.scroll = egui::style::ScrollStyle {
            bar_width: 8.0,
            floating_width: 4.0,
            floating_allocated_width: 0.0,
            foreground_color: false,
            dormant_handle_opacity: 0.25,
            active_handle_opacity: 0.5,
            interact_handle_opacity: 0.8,
            dormant_background_opacity: 0.0,
            active_background_opacity: 0.0,
            interact_background_opacity: 0.0,
            ..egui::style::ScrollStyle::floating()
        };
        s.text_styles.insert(egui::TextStyle::Body, body(14.0));
        s.text_styles.insert(egui::TextStyle::Button, body(14.0));
        s.text_styles.insert(egui::TextStyle::Small, body(12.0));
    });
}
