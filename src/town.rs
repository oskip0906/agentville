//! The illustrated neighbourhood and its compact operations roster.
use eframe::egui::{self, Align2, Color32, FontId, Pos2, Rect, Sense, Shape, Stroke, Vec2};
use serde_json::Value;
use std::time::Duration;

const INK: Color32 = Color32::from_rgb(39, 77, 73);
const MUTED: Color32 = Color32::from_rgb(68, 94, 82);
const TEAL: Color32 = Color32::from_rgb(40, 119, 106);
const CREAM: Color32 = Color32::from_rgb(255, 251, 239);

fn field<'a>(value: &'a Value, key: &str, fallback: &'a str) -> &'a str {
    value
        .get(key)
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .unwrap_or(fallback)
}

fn matches(agent: &Value, filter: &str) -> bool {
    let needle = filter.trim().to_lowercase();
    needle.is_empty()
        || ["name", "role", "status", "task", "provider", "model"]
            .iter()
            .any(|key| field(agent, key, "").to_lowercase().contains(&needle))
}

fn status_color(status: &str) -> Color32 {
    match status {
        "running" => Color32::from_rgb(44, 137, 109),
        "waiting" | "queued" => Color32::from_rgb(188, 137, 58),
        "blocked" | "unknown" => Color32::from_rgb(181, 91, 74),
        "stopped" => Color32::from_rgb(131, 124, 113),
        _ => Color32::from_rgb(111, 151, 119),
    }
}

fn line(p: &egui::Painter, points: &[Pos2], color: Color32, width: f32) {
    p.add(Shape::line(points.to_vec(), Stroke::new(width, color)));
}
fn poly(p: &egui::Painter, points: &[Pos2], fill: Color32, stroke: Color32) {
    p.add(Shape::convex_polygon(
        points.to_vec(),
        fill,
        Stroke::new(1.1_f32, stroke),
    ));
}
fn text(p: &egui::Painter, pos: Pos2, anchor: Align2, value: &str, size: f32, color: Color32) {
    p.text(pos, anchor, value, FontId::proportional(size), color);
}
fn short(value: &str, max: usize) -> String {
    if value.chars().count() <= max {
        value.to_owned()
    } else {
        format!(
            "{}…",
            value
                .chars()
                .take(max.saturating_sub(1))
                .collect::<String>()
        )
    }
}

// Each house is painted in its own local landscape, keeping the artwork crisp at any window size.
fn house(p: &egui::Painter, rect: Rect, index: usize, running: bool, phase: f32) {
    let x = rect.center().x;
    let y = rect.top();
    let s = (rect.width() / 210.0).min(1.12);
    let pt = |dx: f32, dy: f32| Pos2::new(x + dx * s, y + dy * s);
    let rr = |x1, y1, x2, y2| Rect::from_two_pos(pt(x1, y1), pt(x2, y2));
    let roofs = [
        Color32::from_rgb(192, 105, 78),
        Color32::from_rgb(83, 139, 127),
        Color32::from_rgb(197, 150, 83),
        Color32::from_rgb(137, 118, 149),
    ];
    let roof = roofs[index % roofs.len()];
    let edge = Color32::from_rgb(73, 91, 74);
    // Garden and a winding stone path.
    p.add(Shape::ellipse_filled(
        pt(4., 129.),
        Vec2::new(90. * s, 16. * s),
        Color32::from_rgb(159, 191, 135),
    ));
    poly(
        p,
        &[
            pt(-19.0, 132.0),
            pt(19.0, 132.0),
            pt(41.0, 166.0),
            pt(-40.0, 166.0),
        ],
        Color32::from_rgb(236, 218, 180),
        Color32::from_rgb(236, 218, 180),
    );
    for (dx, dy) in [(-18., 151.), (3., 141.), (21., 157.), (-4., 163.)] {
        p.circle_filled(pt(dx, dy), 2.2 * s, Color32::from_rgb(203, 187, 154));
    }
    // Chimney, roof and plaster walls.
    p.rect_filled(rr(29., 29., 43., 67.), 2., Color32::from_rgb(210, 170, 133));
    p.rect_filled(rr(27., 27., 45., 32.), 1., roof);
    poly(
        p,
        &[
            pt(-57., 73.),
            pt(0., 29.),
            pt(57., 73.),
            pt(57., 129.),
            pt(-57., 129.),
        ],
        Color32::from_rgb(255, 243, 215),
        edge,
    );
    if running {
        for k in 0..3 {
            let rise = (phase * 5. + k as f32 * 11.).rem_euclid(33.);
            p.circle_filled(
                pt(37. + rise * 0.3, 25. - rise),
                s * (3. + rise * 0.14),
                Color32::from_white_alpha((200. - rise * 5.) as u8),
            );
        }
    }
    poly(
        p,
        &[
            pt(-66., 74.),
            pt(0., 22.),
            pt(66., 74.),
            pt(58., 80.),
            pt(-58., 80.),
        ],
        roof,
        edge,
    );
    poly(
        p,
        &[pt(-49., 80.), pt(0., 41.), pt(49., 80.)],
        Color32::from_rgb(255, 243, 215),
        edge,
    );
    for (dx, dy) in [(-38., 65.), (-20., 51.), (18., 49.), (36., 63.)] {
        line(
            p,
            &[pt(dx, dy), pt(dx + 8., dy - 5.)],
            Color32::from_rgb(232, 181, 143),
            1.2 * s,
        );
    }
    // Windows, shutters, door and roof medallion.
    for dx in [-35., 35.] {
        p.rect_filled(
            rr(dx - 11., 82., dx + 11., 103.),
            2.,
            Color32::from_rgb(186, 220, 211),
        );
        line(p, &[pt(dx, 82.), pt(dx, 103.)], edge, s);
        line(p, &[pt(dx - 11., 92.), pt(dx + 11., 92.)], edge, s);
        p.rect_filled(rr(dx - 14., 104., dx + 14., 107.), 1., roof);
        for flower in [-8., 0., 8.] {
            p.circle_filled(
                pt(dx + flower, 103.),
                2.3 * s,
                Color32::from_rgb(228, 139, 120),
            );
        }
    }
    p.rect_filled(
        rr(-11., 94., 11., 129.),
        4.,
        Color32::from_rgb(142, 100, 73),
    );
    p.circle_filled(pt(6., 112.), 1.5 * s, Color32::from_rgb(250, 218, 137));
    p.circle_filled(pt(0., 62.), 9. * s, Color32::from_rgb(246, 222, 172));
    line(p, &[pt(-4., 62.), pt(4., 62.)], roof, s);
    line(p, &[pt(0., 58.), pt(0., 66.)], roof, s);
    // Trees, garden flowers and a resident.
    for (dx, dy) in [(-75., 111.), (76., 105.)] {
        line(p, &[pt(dx, dy + 17.), pt(dx, dy - 2.)], edge, 2. * s);
        p.circle_filled(pt(dx, dy - 10.), 14. * s, Color32::from_rgb(128, 172, 126));
        p.circle_filled(
            pt(dx - 7., dy - 5.),
            9. * s,
            Color32::from_rgb(151, 190, 142),
        );
        p.circle_filled(
            pt(dx + 6., dy - 15.),
            8. * s,
            Color32::from_rgb(158, 196, 146),
        );
    }
    for (dx, dy) in [(-71., 137.), (-58., 144.), (59., 141.), (74., 132.)] {
        line(p, &[pt(dx, dy), pt(dx, dy - 7.)], TEAL, s);
        p.circle_filled(
            pt(dx, dy - 8.),
            2.5 * s,
            if index % 2 == 0 {
                roof
            } else {
                Color32::from_rgb(235, 176, 91)
            },
        );
    }
    let bob = if running { phase.sin() * 1.8 } else { 0. };
    let person = pt(31., 130. + bob);
    p.circle_filled(
        person + Vec2::new(0., -12. * s),
        5.5 * s,
        Color32::from_rgb(231, 185, 151),
    );
    p.circle_filled(
        person + Vec2::new(0., -14. * s),
        5.4 * s,
        Color32::from_rgb(83, 70, 63),
    );
    p.circle_filled(
        person + Vec2::new(0., -11. * s),
        4.4 * s,
        Color32::from_rgb(239, 194, 157),
    );
    p.rect_filled(
        Rect::from_center_size(person, Vec2::new(12. * s, 14. * s)),
        4.,
        roof,
    );
    line(
        p,
        &[
            person + Vec2::new(-3. * s, 6. * s),
            person + Vec2::new(-3. * s, 10. * s),
        ],
        edge,
        2. * s,
    );
    line(
        p,
        &[
            person + Vec2::new(3. * s, 6. * s),
            person + Vec2::new(3. * s, 10. * s),
        ],
        edge,
        2. * s,
    );
}

/// Render a project neighbourhood or its compact operations roster.
/// The caller owns selection, playback controls and the surrounding application chrome.
pub fn show(
    ui: &mut egui::Ui,
    project: &Value,
    selected: &mut String,
    operations: bool,
    paused: bool,
    filter: &str,
    status_filter: usize,
) {
    let agents: Vec<&Value> = project
        .get("agents")
        .and_then(Value::as_array)
        .map(|v| {
            v.iter()
                .filter(|a| {
                    matches(a, filter)
                        && match status_filter {
                            1 => matches!(field(a, "status", ""), "running" | "queued" | "waiting"),
                            2 => matches!(field(a, "status", ""), "idle" | "stopped"),
                            3 => {
                                matches!(field(a, "status", ""), "blocked" | "waiting" | "unknown")
                            }
                            _ => true,
                        }
                })
                .collect()
        })
        .unwrap_or_default();
    if agents.is_empty() {
        ui.label("No residents match this filter.");
        return;
    }
    if operations {
        roster(ui, project, &agents, selected);
        return;
    }
    let phase = if paused {
        0.
    } else {
        ui.ctx().request_repaint_after(Duration::from_millis(100));
        ui.input(|i| i.time as f32) * 2.
    };
    let height = ui.available_height();
    egui::ScrollArea::vertical()
        .id_salt("town")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            let w = ui.available_width();
            let cols = if w > 810. && agents.len() > 4 { 3 } else { 2 };
            let n = agents.len().div_ceil(cols).max(2);
            let h = height.max(222. * n as f32 + 32.);
            let (r, _) = ui.allocate_exact_size(Vec2::new(w, h), Sense::hover());
            let p = ui.painter_at(r);
            let pt = |x: f32, y: f32| r.min + Vec2::new(x, y);
            let grass = Color32::from_rgb(198, 222, 164);
            let lane = Color32::from_rgb(243, 218, 165);
            let water = Color32::from_rgb(116, 194, 191);
            let center = w * 0.46;
            let row_h = (h - 32.) / n as f32;
            let col_w = w * 0.92 / cols as f32;
            p.rect_filled(r, 14., grass);
            let bank = |y: f32| w * (0.93 + 0.026 * (y * 0.016).sin());
            for k in 0..(h * w / 1400.) as i32 {
                let x = (k * 5737 % 1013) as f32 / 1013. * (w - 32.) + 16.;
                let y = (k * 1439 % 977) as f32 / 977. * (h - 28.) + 14.;
                let c = if k % 9 == 0 {
                    CREAM
                } else if k % 11 == 0 {
                    Color32::from_rgb(249, 177, 100)
                } else {
                    Color32::from_rgb(170, 204, 134)
                };
                line(
                    &p,
                    &[pt(x - 3., y - 3.), pt(x, y), pt(x + 2., y - 4.)],
                    c,
                    1.7,
                );
            }
            let stream: Vec<_> = (-4..=(h / 8.).ceil() as i32 + 4)
                .map(|i| {
                    let y = i as f32 * 8.;
                    pt(bank(y), y)
                })
                .collect();
            for (width, c) in [
                (w * 0.088, Color32::from_rgb(144, 182, 123)),
                (w * 0.074, Color32::from_rgb(240, 223, 164)),
                (w * 0.061, water),
            ] {
                line(&p, &stream, c, width);
            }
            for k in 0..(h / 18.) as i32 {
                let y = k as f32 * 18. + 4.;
                let x = bank(y) + ((k * 9) as f32 + phase).sin() * w * 0.014;
                line(
                    &p,
                    &[pt(x - 5., y), pt(x + 5., y)],
                    Color32::from_rgb(185, 233, 212),
                    1.6,
                );
            }
            let path = |points: &[Pos2], width: f32| {
                line(&p, points, Color32::from_rgb(215, 190, 138), width + 4.);
                line(&p, points, lane, width);
            };
            path(&[pt(center, 0.), pt(center, h)], 29.);
            for row in 0..n {
                let y = 16. + row_h * (row as f32 + 0.59);
                path(&[pt(col_w * 0.5, y), pt(w * 0.92 - col_w * 0.5, y)], 20.);
                for x in [col_w * 0.5, w * 0.92 - col_w * 0.5] {
                    p.circle_filled(pt(x, y), 19., lane);
                }
                if row + 1 < n {
                    let y = 16. + row_h * (row + 1) as f32;
                    path(&[pt(0., y), pt(w, y)], 24.);
                    // Timber footbridge over the stream.
                    let span = w * 0.054;
                    for i in 0..11 {
                        let x = bank(y) - span + 2. * span * i as f32 / 11.;
                        p.rect_filled(
                            Rect::from_min_size(
                                pt(x, y - 16.),
                                Vec2::new(2. * span / 11. - 1., 32.),
                            ),
                            1.,
                            Color32::from_rgb(181, 123, 77),
                        );
                    }
                    for dy in [-16., 16.] {
                        line(
                            &p,
                            &[pt(bank(y) - span, y + dy), pt(bank(y) + span, y + dy)],
                            Color32::from_rgb(123, 84, 57),
                            3.,
                        );
                    }
                    if row == 0 {
                        landmark(ui, &p, pt(w * 0.13, y), true, selected);
                        landmark(ui, &p, pt(w * 0.75, y), false, selected);
                    }
                    // Stone fountain opens the local meeting room.
                    let fountain = pt(center, y);
                    for (dy, radius, c) in [
                        (3., 32., MUTED),
                        (0., 32., CREAM),
                        (0., 26., water),
                        (0., 12., CREAM),
                        (0., 8., TEAL),
                    ] {
                        p.circle_filled(fountain + Vec2::new(0., dy), radius, c);
                    }
                    for k in 0..6 {
                        let dir =
                            Vec2::angled(k as f32 * std::f32::consts::TAU / 6. + phase * 0.08);
                        p.circle_filled(fountain + dir * (17. + 2. * phase.sin()), 2.4, CREAM);
                    }
                    let response = ui.interact(
                        Rect::from_center_size(fountain, Vec2::splat(64.)),
                        ui.id().with(("fountain", row)),
                        Sense::click(),
                    );
                    if response.clicked() {
                        *selected = "meeting".into();
                    }
                    response
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .on_hover_text("Town center · meetings");
                }
            }
            for k in 0..n * 6 {
                let x = if k % 2 == 0 { 0.055 } else { 0.825 };
                let y = 16. + row_h * ((k / 6) as f32 + 0.18 + 0.1 * ((k % 6) / 2) as f32);
                let x = w * x + ((k * 13 % 29) as f32 - 14.);
                let pos = pt(x, y);
                p.rect_filled(
                    Rect::from_center_size(pos, Vec2::new(5., 24.)),
                    2.,
                    Color32::from_rgb(126, 92, 60),
                );
                for l in 0..3 {
                    let c = [
                        Color32::from_rgb(61, 125, 100),
                        Color32::from_rgb(81, 149, 106),
                        Color32::from_rgb(104, 167, 108),
                    ][l];
                    let d = 16. - l as f32 * 2.;
                    let pos = pos - Vec2::new(0., l as f32 * 10.);
                    poly(
                        &p,
                        &[
                            pos + Vec2::new(-d, 0.),
                            pos + Vec2::new(0., -23.),
                            pos + Vec2::new(d, 0.),
                        ],
                        c,
                        c,
                    );
                }
            }
            for (index, a) in agents.iter().enumerate() {
                let id = field(a, "id", "");
                let x = col_w * (index % cols) as f32 + col_w * 0.5;
                let y = 16. + row_h * (index / cols) as f32;
                let size = (row_h - 59.).min(col_w * 0.75).min(216.);
                let top = y + (row_h - size - 41.) * 0.5;
                let region = Rect::from_center_size(pt(x, top + size * 0.5), Vec2::new(size, size));
                let sign = Rect::from_center_size(
                    pt(x, top + size * 0.81 + 17.),
                    Vec2::new((col_w - 24.).min(191.), 47.),
                );
                let hit = region.union(sign);
                let response = ui.interact(hit, ui.id().with(id), Sense::click());
                if response.clicked() {
                    *selected = id.into();
                }
                let active = *selected == id;
                let status = field(a, "status", "idle");
                let index = crate::engine::rows(project, "agents")
                    .iter()
                    .position(|other| other["id"] == id)
                    .unwrap_or(index);
                house(&p, region, index, status == "running", phase + index as f32);
                let bg = if active { TEAL } else { CREAM };
                p.rect_filled(
                    sign.translate(Vec2::new(1., 3.)),
                    11.,
                    Color32::from_black_alpha(38),
                );
                p.rect_filled(sign, 11., bg);
                if response.hovered() || active {
                    p.rect_stroke(
                        sign,
                        11.,
                        Stroke::new(2.0_f32, if active { CREAM } else { TEAL }),
                        egui::StrokeKind::Outside,
                    );
                }
                let ink = if active { Color32::WHITE } else { INK };
                let dot = if active {
                    Color32::from_rgb(255, 217, 137)
                } else {
                    status_color(status)
                };
                p.circle_filled(sign.left_top() + Vec2::new(14., 15.), 4., dot);
                let cap = (sign.width() / 7.5) as usize;
                text(
                    &p,
                    sign.left_top() + Vec2::new(25., 6.),
                    Align2::LEFT_TOP,
                    &short(field(a, "name", "Agent"), cap.saturating_sub(12)),
                    15.,
                    ink,
                );
                text(
                    &p,
                    sign.right_top() + Vec2::new(-9., 9.),
                    Align2::RIGHT_TOP,
                    &status.to_uppercase(),
                    10.,
                    ink,
                );
                text(
                    &p,
                    sign.left_top() + Vec2::new(12., 26.),
                    Align2::LEFT_TOP,
                    &short(field(a, "role", ""), cap - 2),
                    12.,
                    ink,
                );
                let unread = crate::engine::rows(project, "mail")
                    .iter()
                    .filter(|m| m["read"] == false && m["to"] == id)
                    .count();
                if unread > 0 {
                    p.circle_filled(sign.right_top(), 12., Color32::from_rgb(162, 66, 44));
                    text(
                        &p,
                        sign.right_top(),
                        Align2::CENTER_CENTER,
                        &unread.to_string(),
                        12.,
                        Color32::WHITE,
                    );
                }
                response
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .on_hover_text(format!(
                        "{} · {}\n{}",
                        field(a, "name", ""),
                        status,
                        field(a, "task", "No current task")
                    ));
            }
        });
}

// Local postbox and shared work shed on the main footpath.
fn landmark(ui: &mut egui::Ui, p: &egui::Painter, center: Pos2, mail: bool, selected: &mut String) {
    let at = |x, y| center + Vec2::new(x, y);
    let area = |x1, y1, x2, y2| Rect::from_two_pos(at(x1, y1), at(x2, y2));
    let (id, name) = if mail {
        ("mail", "Mailroom")
    } else {
        ("pod", "Office pods")
    };
    let r = ui.interact(area(-43., -38., 43., 34.), ui.id().with(id), Sense::click());
    if r.clicked() {
        *selected = id.into();
    }
    let active = *selected == id || r.hovered();
    r.on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(name);
    p.add(Shape::ellipse_filled(
        at(0., 5.),
        Vec2::new(30., 6.),
        Color32::from_black_alpha(38),
    ));
    if mail {
        let red = Color32::from_rgb(185, 78, 54);
        p.rect_filled(area(-4., -16., 4., 8.), 2., Color32::from_rgb(135, 93, 64));
        p.rect_filled(area(-21., -28., 19., -5.), 6., red);
        p.rect_filled(area(-17., -24., 6., -10.), 2., CREAM);
        line(p, &[at(-17., -23.), at(-5., -16.), at(6., -23.)], red, 1.4);
        line(p, &[at(13., -14.), at(13., -36.)], INK, 2.);
        p.rect_filled(
            area(12., -37., 26., -29.),
            1.,
            Color32::from_rgb(237, 157, 49),
        );
    } else {
        p.rect_filled(area(-25., -22., 25., 6.), 2., CREAM);
        poly(
            p,
            &[at(-30., -20.), at(-20., -36.), at(20., -36.), at(30., -20.)],
            TEAL,
            INK,
        );
        for dx in [-18., -6., 6., 18.] {
            p.rect_filled(
                area(dx - 4., -15., dx + 4., -5.),
                1.,
                Color32::from_rgb(116, 194, 191),
            );
        }
        p.rect_filled(area(-27., 1., 27., 6.), 1., TEAL);
    }
    let sign = area(-39., 9., 39., 30.);
    p.rect_filled(sign, 8., if active { TEAL } else { CREAM });
    text(
        p,
        sign.center(),
        Align2::CENTER_CENTER,
        name,
        12.,
        if active { CREAM } else { INK },
    );
}

fn roster(ui: &mut egui::Ui, project: &Value, agents: &[&Value], selected: &mut String) {
    let mut moved = false;
    if !ui.ctx().wants_keyboard_input() {
        let index = agents
            .iter()
            .position(|a| a["id"] == *selected)
            .unwrap_or(0);
        let next = ui.input(|i| {
            if i.key_pressed(egui::Key::ArrowDown) {
                Some((index + 1) % agents.len())
            } else if i.key_pressed(egui::Key::ArrowUp) {
                Some((index + agents.len() - 1) % agents.len())
            } else if i.key_pressed(egui::Key::Enter) {
                Some(index)
            } else {
                None
            }
        });
        if let Some(i) = next {
            *selected = field(agents[i], "id", "").into();
            moved = true;
        }
    }
    ui.label(
        egui::RichText::new(format!("Operations   /   {} residents", agents.len()))
            .size(20.)
            .color(INK),
    );
    egui::ScrollArea::vertical().id_salt("ops").show(ui, |ui| {
        let width = ui.available_width();
        for a in agents {
            let id = field(a, "id", "");
            let status = field(a, "status", "idle");
            let (r, response) = ui.allocate_exact_size(Vec2::new(width, 88.), Sense::click());
            if response.clicked() {
                *selected = id.into();
            }
            if moved && *selected == id {
                response.scroll_to_me(None);
            }
            let p = ui.painter_at(r);
            p.rect_filled(
                r,
                10.,
                if *selected == id {
                    Color32::from_rgb(222, 240, 226)
                } else {
                    CREAM
                },
            );
            if *selected == id || response.hovered() {
                p.rect_stroke(r, 10., Stroke::new(1.5_f32, TEAL), egui::StrokeKind::Inside);
            }
            let pt = |x, y| r.min + Vec2::new(x, y);
            let left = (width * 0.34).min(230.);
            let first = (left / 8.) as usize;
            let rest = ((width - left - 15.) / 7.8) as usize;
            p.circle_filled(pt(17., 20.), 5., status_color(status));
            text(
                &p,
                pt(30., 10.),
                Align2::LEFT_TOP,
                &short(field(a, "name", ""), first - 5),
                16.,
                INK,
            );
            text(
                &p,
                pt(14., 35.),
                Align2::LEFT_TOP,
                &short(field(a, "role", ""), first - 2),
                13.,
                MUTED,
            );
            text(
                &p,
                pt(14., 59.),
                Align2::LEFT_TOP,
                &format!(
                    "{}   ·   {} queued",
                    status,
                    crate::engine::rows(a, "queue").len()
                ),
                12.,
                TEAL,
            );
            let event = crate::engine::rows(project, "events")
                .iter()
                .find(|e| e["agent"] == id)
                .map(|e| field(e, "text", ""))
                .unwrap_or("No activity yet");
            let task = field(a, "task", "No current task").replace(['\n', '\r'], " ");
            text(
                &p,
                pt(left, 10.),
                Align2::LEFT_TOP,
                &short(&task, rest),
                14.,
                INK,
            );
            text(
                &p,
                pt(left, 35.),
                Align2::LEFT_TOP,
                &short(
                    &format!("{} / {}", field(a, "provider", ""), field(a, "model", "")),
                    rest,
                ),
                13.,
                TEAL,
            );
            text(
                &p,
                pt(left, 59.),
                Align2::LEFT_TOP,
                &short(event, rest),
                12.,
                MUTED,
            );
            response
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text(task);
        }
    });
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn search_matches_fields_case_insensitively() {
        let agent = serde_json::json!({"name":"Ada", "role":"Builder", "task":"Fix the bridge"});
        assert!(matches(&agent, " BRIDGE "));
        assert!(matches(&agent, "builder"));
        assert!(!matches(&agent, "missing"));
        assert!(matches(&agent, "  "));
    }
    #[test]
    fn short_text_preserves_unicode_boundaries() {
        assert_eq!(short("éclair", 4), "écl…");
    }
}
