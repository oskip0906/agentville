//! Desktop appearance is local to this installation, independent of project data.
use super::*;
use crate::store::{private_dir, safe_open};
use egui::{FontFamily, FontId, Id, Rect, TextStyle, vec2};
use std::{
    io::{Read, Write},
    path::Path,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Palette {
    pub(crate) id: &'static str,
    pub(crate) ink: Color32,
    pub(crate) muted: Color32,
    pub(crate) accent: Color32,
    pub(crate) on_accent: Color32,
    pub(crate) surface: Color32,
    pub(crate) canvas: Color32,
    pub(crate) soft: Color32,
    pub(crate) border: Color32,
    pub(crate) danger: Color32,
    pub(crate) attention: Color32,
    pub(crate) success: Color32,
    name: &'static str,
    dark: bool,
}

const fn rgb(hex: u32) -> Color32 {
    Color32::from_rgb((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
}

const fn colors(id: &'static str, name: &'static str, dark: bool, colors: [Color32; 8]) -> Palette {
    let [canvas, surface, ink, muted, border, accent, on_accent, soft] = colors;
    Palette {
        id,
        name,
        dark,
        canvas,
        surface,
        ink,
        muted,
        border,
        accent,
        on_accent,
        soft,
        danger: if dark { rgb(0xFF9DA4) } else { rgb(0xAC2B36) },
        attention: if dark { rgb(0xFFCD78) } else { rgb(0x815300) },
        success: if dark { rgb(0x83DDA8) } else { rgb(0x19663F) },
    }
}

// Paired light and dark previews, in reading order.
#[rustfmt::skip]
const THEMES: [Palette; 6] = [
    colors("harbor", "Harbor", false, [
        rgb(0xF1F5F5), rgb(0xFFFFFF), rgb(0x162E36), rgb(0x49616A),
        rgb(0xD6E1E3), rgb(0x006D68), rgb(0xFFFFFF), rgb(0xD9F1EC)]),
    colors("fjord", "Fjord", true, [
        rgb(0x101820), rgb(0x192531), rgb(0xEAF3FC), rgb(0xA4B9CC),
        rgb(0x324453), rgb(0x7AC7FF), rgb(0x0B2234), rgb(0x233E54)]),
    colors("parchment", "Parchment", false, [
        rgb(0xF6F1E9), rgb(0xFFFDF8), rgb(0x322821), rgb(0x695948),
        rgb(0xE3D9C9), rgb(0x944420), rgb(0xFFFFFF), rgb(0xF9E6D7)]),
    colors("orchard", "Orchard", true, [
        rgb(0x101B17), rgb(0x1B2A24), rgb(0xEEF7EE), rgb(0xADC5B5),
        rgb(0x354940), rgb(0x83DDA8), rgb(0x10271C), rgb(0x254937)]),
    colors("iris", "Iris", false, [
        rgb(0xF3F3FC), rgb(0xFFFFFF), rgb(0x24233D), rgb(0x585975),
        rgb(0xDFDFEF), rgb(0x5645B4), rgb(0xFFFFFF), rgb(0xE9E6FF)]),
    colors("ember", "Ember", true, [
        rgb(0x201A1D), rgb(0x2D2529), rgb(0xFFF4ED), rgb(0xD1B7B2),
        rgb(0x493B40), rgb(0xFFA885), rgb(0x371C11), rgb(0x50342C)]),
];

pub(crate) fn palette(ctx: &egui::Context) -> Palette {
    ctx.data(|data| data.get_temp(Id::new("appearance")))
        .unwrap_or(THEMES[0])
}

const FILE: &str = "appearance";
fn load(dir: &Path) -> anyhow::Result<Palette> {
    private_dir(dir)?;
    let mut id = String::new();
    safe_open(&dir.join(FILE), false, false)?
        .take(32)
        .read_to_string(&mut id)?;
    Ok(THEMES.into_iter().find(|p| p.id == id).unwrap_or(THEMES[0]))
}

fn save(dir: &Path, p: Palette) -> anyhow::Result<()> {
    private_dir(dir)?;
    let path = dir.join(FILE);
    if path.symlink_metadata().is_ok() {
        safe_open(&path, false, false)?;
    }
    let mut file = tempfile::NamedTempFile::new_in(dir)?;
    file.write_all(p.id.as_bytes())?;
    file.as_file().sync_all()?;
    file.persist(path)?;
    Ok(())
}

pub(super) fn bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("heading".into()))
}

pub(super) fn setup(ctx: &egui::Context, dir: Option<&Path>) {
    let mut fonts = egui::FontDefinitions::default();
    let body = FontFamily::Proportional;
    let heading = bold(24.).family;
    fonts
        .families
        .insert(heading.clone(), fonts.families[&body].clone());
    for (family, name, bytes) in [
        (
            body,
            "Noto Sans",
            &include_bytes!("../../assets/fonts/NotoSans-Regular.ttf")[..],
        ),
        (
            heading,
            "Noto Sans Bold",
            &include_bytes!("../../assets/fonts/NotoSans-Bold.ttf")[..],
        ),
    ] {
        fonts
            .font_data
            .insert(name.into(), Arc::new(egui::FontData::from_static(bytes)));
        fonts
            .families
            .get_mut(&family)
            .unwrap()
            .insert(0, name.into());
    }
    ctx.set_fonts(fonts);
    apply(ctx, dir.and_then(|d| load(d).ok()).unwrap_or(THEMES[0]));
}

fn apply(ctx: &egui::Context, p: Palette) {
    // Pin both the palette and egui's mode against late system theme changes.
    ctx.set_theme(if p.dark {
        egui::Theme::Dark
    } else {
        egui::Theme::Light
    });
    ctx.data_mut(|data| data.insert_temp(Id::new("appearance"), p));
    let mut v = if p.dark {
        egui::Visuals::dark()
    } else {
        egui::Visuals::light()
    };
    v.panel_fill = p.canvas;
    v.window_fill = p.surface;
    v.window_stroke = Stroke::new(1.0_f32, p.border);
    v.window_corner_radius = 12.into();
    v.menu_corner_radius = 10.into();
    v.hyperlink_color = p.accent;
    v.faint_bg_color = p.canvas;
    v.extreme_bg_color = p.canvas;
    v.text_edit_bg_color = Some(p.surface);
    v.code_bg_color = p.soft;
    v.text_cursor.stroke = Stroke::new(2.0_f32, p.accent);
    v.weak_text_color = Some(p.muted);
    v.warn_fg_color = p.attention;
    v.error_fg_color = p.danger;
    v.selection.bg_fill = p.soft;
    v.selection.stroke = Stroke::new(1.5_f32, p.ink);
    let widgets = &mut v.widgets;
    for (w, fill, edge) in [
        (&mut widgets.noninteractive, p.surface, p.border),
        (&mut widgets.inactive, p.surface, p.muted),
        (&mut widgets.hovered, p.soft, p.accent),
        (&mut widgets.active, p.soft, p.accent),
        (&mut widgets.open, p.soft, p.accent),
    ] {
        w.corner_radius = 7.into();
        w.bg_fill = fill;
        w.weak_bg_fill = fill;
        w.bg_stroke = Stroke::new(1.0_f32, edge);
        w.fg_stroke = Stroke::new(1.5_f32, p.ink);
        w.expansion = 0.;
    }
    ctx.style_mut(|style| {
        style.visuals = v;
        style.spacing.item_spacing = vec2(8., 8.);
        style.spacing.button_padding = vec2(12., 5.);
        style.spacing.interact_size.y = 36.;
        style.spacing.window_margin = 22.into();
        style.spacing.menu_margin = 10.into();
        for (key, font) in [
            (TextStyle::Body, FontId::proportional(15.)),
            (TextStyle::Button, FontId::proportional(15.)),
            (TextStyle::Small, FontId::proportional(13.)),
            (TextStyle::Heading, bold(24.)),
            (TextStyle::Monospace, FontId::monospace(14.)),
        ] {
            style.text_styles.insert(key, font);
        }
    });
}

// Draw outside the control, including selected, frameless and custom-filled buttons.
pub(super) fn focus_ring(ctx: &egui::Context) {
    // read_response replays pointer interactions. On a click it can surrender
    // focus that the clicked control just handed to a field or dialog.
    if ctx.input(|i| i.pointer.any_click() || i.pointer.any_pressed()) {
        ctx.request_repaint();
        return;
    }
    if let Some(id) = ctx.memory(|m| m.focused())
        && let Some(r) = ctx.read_response(id)
        && r.has_focus()
        && r.interact_rect.is_positive()
    {
        ctx.layer_painter(r.layer_id)
            .with_clip_rect(r.interact_rect.expand(4.))
            .rect_stroke(
                r.rect.expand(3.),
                9.,
                Stroke::new(2.0_f32, palette(ctx).accent),
                egui::StrokeKind::Middle,
            );
    }
}

fn preview(ui: &mut Ui, p: Palette, current: Palette) -> egui::Response {
    let selected = current == p;
    let (r, response) = ui.allocate_exact_size(vec2(144., 72.), egui::Sense::click());
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::WidgetType::RadioButton, true, selected, p.name)
    });
    let painter = ui.painter();
    let at = |x, y| r.min + vec2(x, y);
    let rect = |x, y, w, h| Rect::from_min_size(at(x, y), vec2(w, h));
    painter.rect_filled(r, 7., p.canvas);
    painter.rect_filled(rect(6., 6., 40., 34.), 4., p.surface);
    painter.rect_filled(rect(12., 12., 27., 4.), 2., p.accent);
    painter.rect_filled(rect(12., 21., 19., 3.), 1., p.muted);
    painter.rect_filled(rect(54., 11., 67., 4.), 2., p.ink);
    painter.rect_filled(rect(54., 19., 44., 3.), 1., p.muted);
    painter.rect_filled(rect(54., 28., 31., 10.), 3., p.accent);
    painter.text(
        at(10., 55.),
        egui::Align2::LEFT_CENTER,
        p.name,
        FontId::proportional(15.),
        p.ink,
    );
    if selected {
        painter.add(egui::Shape::line(
            vec![at(116., 55.), at(121., 60.), at(132., 49.)],
            Stroke::new(2.5_f32, p.accent),
        ));
    }
    let edge = if selected || response.hovered() {
        Stroke::new(2.0_f32, current.accent)
    } else {
        Stroke::new(1.0_f32, current.border)
    };
    painter.rect_stroke(r, 7., edge, egui::StrokeKind::Inside);
    response
}

pub(super) fn picker(ui: &mut Ui, dir: Option<&Path>) {
    let current = palette(ui.ctx());
    let button = ui.add(egui::Button::new("Theme").frame_when_inactive(false));
    let restore = button.id.with("restore");
    if button.enabled() && ui.data_mut(|d| d.remove_temp::<bool>(restore)).is_some() {
        button.request_focus();
    }
    let popup = egui::Popup::from_toggle_button_response(&button)
        .gap(6.)
        .width(324.)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .frame(egui::Frame::popup(ui.style()).inner_margin(13));
    let result = popup.show(|ui| {
        let layer = ui.layer_id();
        ui.memory_mut(|m| m.set_modal_layer(layer));
        let move_focus = button.clicked()
            || ui.memory(|m| m.focused()).is_none_or(|id| {
                ui.ctx()
                    .read_response(id)
                    .is_none_or(|r| r.layer_id != layer)
            });
        ui.set_width(296.);
        ui.horizontal(|ui| {
            ui.add_sized(
                [144., 22.],
                egui::Label::new(RichText::new("Light").font(bold(15.))),
            );
            ui.add_sized(
                [144., 22.],
                egui::Label::new(RichText::new("Dark").font(bold(15.))),
            );
        });
        for pair in THEMES.as_chunks::<2>().0 {
            ui.horizontal(|ui| {
                for &p in pair {
                    let response = preview(ui, p, current);
                    if move_focus && current == p {
                        response.request_focus();
                    } else if response.clicked() {
                        apply(ui.ctx(), p);
                        if dir.is_some_and(|dir| save(dir, p).is_ok()) {
                            ui.close();
                        } else {
                            ui.data_mut(|data| data.insert_temp(button.id, true));
                        }
                        ui.ctx()
                            .request_discard("Apply appearance to the entire window");
                    }
                }
            });
        }
        if ui.data(|data| data.get_temp::<bool>(button.id).unwrap_or(false)) {
            ui.colored_label(
                current.danger,
                "Theme applied for this session. Could not save the preference.",
            );
        }
        ui.collapsing("Font license", |ui| {
            egui::ScrollArea::vertical()
                .max_height(100.)
                .show(ui, |ui| {
                    small(ui, include_str!("../../assets/fonts/OFL.txt"))
                });
        });
    });
    if result.is_some_and(|r| r.response.should_close()) {
        ui.data_mut(|data| data.remove::<bool>(button.id));
        ui.data_mut(|d| d.insert_temp(restore, true));
        ui.ctx().request_repaint();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn appearance_survives_restart_and_invalid_files_fall_back_without_rewriting() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("data");
        let ctx = egui::Context::default();
        setup(&ctx, Some(&dir));
        assert_eq!(palette(&ctx).id, "harbor");
        assert!(!dir.join(FILE).exists());
        for p in THEMES {
            save(&dir, p).unwrap();
            let fresh = egui::Context::default();
            setup(&fresh, Some(&dir));
            assert_eq!(palette(&fresh), p);
            assert_eq!(fresh.style().visuals.dark_mode, p.dark);
            assert_eq!(fresh.style().visuals.window_fill, p.surface);
        }
        for bad in [
            b"".as_slice(),
            b"unknown",
            b"iris\0",
            b"\xff",
            &[b'x'; 1024],
        ] {
            fs::write(dir.join(FILE), bad).unwrap();
            setup(&ctx, Some(&dir));
            assert_eq!(palette(&ctx), THEMES[0]);
            assert_eq!(fs::read(dir.join(FILE)).unwrap(), bad);
        }
    }

    #[cfg(unix)]
    #[test]
    fn preference_rejects_linked_files() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("data");
        private_dir(&dir).unwrap();
        let target = tmp.path().join("outside");
        fs::write(&target, "iris").unwrap();
        std::os::unix::fs::symlink(&target, dir.join(FILE)).unwrap();
        assert!(load(&dir).is_err());
        assert!(save(&dir, THEMES[0]).is_err());
        assert_eq!(fs::read_to_string(target).unwrap(), "iris");
    }

    fn contrast(a: Color32, b: Color32) -> f32 {
        let luminance = |c: Color32| {
            let [r, g, b, _] = egui::Rgba::from(c).to_array();
            0.2126 * r + 0.7152 * g + 0.0722 * b
        };
        let (a, b) = (luminance(a), luminance(b));
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    #[test]
    fn themes_preserve_text_contrast_and_ignore_late_os_overrides() {
        let ctx = egui::Context::default();
        setup(&ctx, None);
        for p in THEMES {
            for bg in [p.surface, p.canvas, p.soft] {
                for fg in [p.ink, p.muted, p.accent, p.danger, p.attention, p.success] {
                    assert!(contrast(fg, bg) >= 4.5, "{} {fg:?} on {bg:?}", p.id);
                }
            }
            assert!(contrast(p.on_accent, p.accent) >= 4.5);
            apply(&ctx, p);
            let _ = ctx.run(
                egui::RawInput {
                    system_theme: Some(if p.dark {
                        egui::Theme::Light
                    } else {
                        egui::Theme::Dark
                    }),
                    ..Default::default()
                },
                |ctx| {
                    let style = ctx.style();
                    assert_eq!(style.visuals.panel_fill, p.canvas);
                    assert_eq!(style.visuals.text_edit_bg_color, Some(p.surface));
                    assert_eq!(style.visuals.selection.bg_fill, p.soft);
                    assert_eq!(style.visuals.widgets.active.bg_stroke.color, p.accent);
                    assert_eq!(style.text_styles[&TextStyle::Body].size, 15.);
                    assert_eq!(style.text_styles[&TextStyle::Heading], bold(24.));
                },
            );
        }
    }

    #[test]
    fn keyboard_picker_previews_without_saving_until_enter() {
        use egui::Key;
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("data");
        let ctx = egui::Context::default();
        setup(&ctx, Some(&dir));
        let frame = |key: Option<Key>| {
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(900., 590.))),
                events: key
                    .into_iter()
                    .map(|key| egui::Event::Key {
                        key,
                        physical_key: None,
                        pressed: true,
                        repeat: false,
                        modifiers: egui::Modifiers::NONE,
                    })
                    .collect(),
                ..Default::default()
            };
            let _ = ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| picker(ui, Some(&dir)));
                focus_ring(ctx);
            });
        };
        let press = |key| {
            frame(Some(key));
            frame(None);
            frame(None);
        };
        frame(None);
        press(Key::Tab);
        press(Key::Enter);
        assert!(egui::Popup::is_any_open(&ctx));
        press(Key::ArrowRight);
        press(Key::Escape);
        assert!(!egui::Popup::is_any_open(&ctx));
        assert!(!dir.join(FILE).exists());
        assert_eq!(palette(&ctx), THEMES[0]);
        press(Key::Enter);
        assert!(egui::Popup::is_any_open(&ctx));
        press(Key::ArrowRight);
        press(Key::Enter);
        assert_eq!(palette(&ctx).id, "fjord");
        assert_eq!(load(&dir).unwrap().id, "fjord");
        assert!(!egui::Popup::is_any_open(&ctx));
    }
}
