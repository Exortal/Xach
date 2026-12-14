use aba_engine::settings::{Accent, Appearance, ThemeMode};
use eframe::egui::*;
use std::time::{Duration, Instant};

#[derive(Default)]
pub struct ThemeState {
    pub appearance: Appearance,
    last_applied: Option<(ThemeMode, [u8; 3])>,
    checked: Option<Instant>,
    save_failed: bool,
}

impl ThemeState {
    pub fn load() -> Self {
        Self {
            appearance: Appearance::load(),
            ..Default::default()
        }
    }

    pub fn refresh(&mut self, ctx: &Context) {
        if self
            .last_applied
            .is_some_and(|(mode, _)| mode == self.appearance.theme)
            && self.checked.is_some_and(|t| {
                !self.appearance.follow_pc_accent || t.elapsed() < Duration::from_secs(2)
            })
        {
            return;
        }
        self.checked = Some(Instant::now());
        let mode = self.appearance.theme;
        let rgb = self.appearance.accent_rgb();
        if self.last_applied == Some((mode, rgb)) {
            return;
        }
        self.last_applied = Some((mode, rgb));
        ctx.set_theme(match mode {
            ThemeMode::Light => ThemePreference::Light,
            ThemeMode::Dark => ThemePreference::Dark,
            ThemeMode::System => ThemePreference::System,
        });
        ctx.all_styles_mut(|style| {
            let v = &mut style.visuals;
            let initial = Color32::from_rgb(rgb[0], rgb[1], rgb[2]);
            let p = Palette::new(v.dark_mode, initial);
            v.override_text_color = Some(p.ink);
            v.weak_text_color = Some(p.sub);
            v.panel_fill = p.surface;
            v.window_fill = p.surface;
            v.widgets.noninteractive.bg_stroke = Stroke::new(1_f32, p.line);
            v.hyperlink_color = p.accent;
            v.selection.bg_fill = p.tint;
            v.selection.stroke = Stroke::new(1.5_f32, p.accent);
            v.widgets.active.bg_stroke.color = p.accent;
            v.widgets.hovered.bg_stroke.color = p.accent;
        });
        ctx.request_repaint();
    }

    pub fn controls(&mut self, ui: &mut Ui) {
        let old = self.appearance;
        let prefs = &mut self.appearance;
        super::title(ui, "Appearance");
        ui.horizontal_wrapped(|ui| {
            ui.strong("Theme");
            help(
                ui,
                "System switches between light and dark with your Windows app mode.",
            );
            for (mode, label) in [
                (ThemeMode::Light, "Light"),
                (ThemeMode::Dark, "Dark"),
                (ThemeMode::System, "System"),
            ] {
                ui.selectable_value(&mut prefs.theme, mode, label);
            }
        });
        ui.horizontal_wrapped(|ui| {
            ui.strong("Accent color");
            ui.checkbox(&mut prefs.follow_pc_accent, "Follow PC accent");
            help(ui, "Use the Windows accent for buttons and highlights. If unavailable, Xach uses the preset below.");
        });
        ui.add_enabled_ui(!prefs.follow_pc_accent, |ui| {
            ui.horizontal_wrapped(|ui| {
                for preset in Accent::PRESETS {
                    let [r, g, b] = preset.rgb();
                    let swatch =
                        Palette::new(ui.visuals().dark_mode, Color32::from_rgb(r, g, b)).accent;
                    let mut label = text::LayoutJob::default();
                    label.append(
                        "● ",
                        0.,
                        TextFormat::simple(FontId::proportional(17.), swatch),
                    );
                    label.append(
                        &format!("{preset:?}"),
                        0.,
                        TextFormat::simple(FontId::proportional(14.), ui.visuals().text_color()),
                    );
                    ui.selectable_value(&mut prefs.accent, preset, label);
                }
            });
        });
        if old != self.appearance {
            // Headless UI tests must never change the user's Windows preferences.
            self.save_failed = !cfg!(test) && self.appearance.save().is_err();
            self.checked = None;
            self.refresh(ui.ctx());
        }
        if self.save_failed {
            ui.colored_label(
                palette(ui).amber,
                "Could not save appearance. Your changes apply until you close Xach.",
            );
        }
    }
}

pub fn help(ui: &mut Ui, explanation: &str) {
    ui.add_sized(
        [24., 24.],
        Label::new(
            RichText::new("?")
                .size(16.)
                .strong()
                .color(ui.visuals().hyperlink_color),
        )
        .sense(Sense::hover()),
    )
    .on_hover_cursor(CursorIcon::Help)
    .on_hover_text(explanation);
}

pub struct Palette {
    pub ink: Color32,
    pub sub: Color32,
    pub accent: Color32,
    pub on_accent: Color32,
    pub tint: Color32,
    pub line: Color32,
    pub paper: Color32,
    pub surface: Color32,
    pub amber: Color32,
    pub warm: Color32,
}

fn contrast(a: Color32, b: Color32) -> f32 {
    let luminance = |c: Color32| {
        let c = Rgba::from(c);
        0.2126 * c.r() + 0.7152 * c.g() + 0.0722 * c.b()
    };
    let (a, b) = (luminance(a), luminance(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

impl Palette {
    fn new(dark: bool, mut accent: Color32) -> Self {
        // Resolve contrast when applying the theme or previewing a preset.
        let target = if dark { Color32::WHITE } else { Color32::BLACK };
        loop {
            let p = Self::from_adjusted(dark, accent);
            if [p.tint, p.paper, p.warm, p.on_accent]
                .iter()
                .all(|&bg| contrast(accent, bg) >= 4.5)
            {
                return p;
            }
            accent = accent.lerp_to_gamma(target, 0.1);
        }
    }

    fn from_adjusted(dark: bool, accent: Color32) -> Self {
        let rgb = Color32::from_rgb;
        let surface = if dark {
            rgb(23, 29, 35)
        } else {
            Color32::WHITE
        };
        let on_accent = if dark {
            rgb(10, 16, 22)
        } else {
            Color32::WHITE
        };
        let paper = if dark {
            rgb(32, 41, 48)
        } else {
            rgb(246, 248, 248)
        };
        let warm = if dark {
            rgb(62, 44, 28)
        } else {
            rgb(255, 243, 220)
        };
        Self {
            ink: if dark {
                rgb(233, 240, 244)
            } else {
                rgb(26, 43, 52)
            },
            sub: if dark {
                rgb(174, 192, 203)
            } else {
                rgb(81, 101, 111)
            },
            line: if dark {
                rgb(63, 76, 86)
            } else {
                rgb(221, 229, 230)
            },
            paper,
            amber: if dark {
                rgb(255, 196, 125)
            } else {
                rgb(145, 72, 17)
            },
            warm,
            tint: surface.lerp_to_gamma(accent, 0.12),
            surface,
            accent,
            on_accent,
        }
    }
}

pub fn palette(ui: &Ui) -> Palette {
    let v = ui.visuals();
    Palette::from_adjusted(v.dark_mode, v.hyperlink_color)
}

pub fn context_palette(ctx: &Context) -> Palette {
    let style = ctx.style();
    Palette::from_adjusted(style.visuals.dark_mode, style.visuals.hyperlink_color)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_contrast_for_presets_and_windows_accents() {
        let windows = Appearance {
            follow_pc_accent: true,
            ..Default::default()
        };
        for dark in [false, true] {
            for [r, g, b] in Accent::PRESETS.into_iter().map(Accent::rgb).chain([
                windows.accent_rgb(),
                [0; 3],
                [255; 3],
                [128; 3],
                [0, 255, 0],
                [0, 0, 255],
                [255, 0, 0],
            ]) {
                let p = Palette::new(dark, Color32::from_rgb(r, g, b));
                for bg in [p.surface, p.paper, p.tint, p.warm] {
                    for fg in [p.ink, p.sub, p.accent] {
                        assert!(contrast(fg, bg) >= 4.5, "{fg:?} on {bg:?}");
                    }
                }
                assert!(contrast(p.on_accent, p.accent) >= 4.5);
                assert!(contrast(p.amber, p.warm) >= 4.5);
                assert!(contrast(p.amber, p.surface) >= 4.5);
            }
        }
    }

    #[test]
    fn switches_themes_and_tracks_system_changes() {
        let ctx = Context::default();
        let mut state = ThemeState::default();
        for (mode, system, expected) in [
            (ThemeMode::Light, Theme::Dark, Theme::Light),
            (ThemeMode::Dark, Theme::Light, Theme::Dark),
            (ThemeMode::System, Theme::Dark, Theme::Dark),
            (ThemeMode::System, Theme::Light, Theme::Light),
        ] {
            state.appearance.theme = mode;
            state.checked = None;
            let input = RawInput {
                system_theme: Some(system),
                ..Default::default()
            };
            let _ = ctx.run(input, |ctx| {
                state.refresh(ctx);
                assert_eq!(ctx.theme(), expected);
                let p = context_palette(ctx);
                assert_ne!(p.ink, p.surface);
                assert_ne!(p.on_accent, p.accent);
            });
        }
    }
}
