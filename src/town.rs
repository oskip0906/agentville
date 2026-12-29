//! The illustrated neighbourhood and its compact operations roster.
use crate::{
    engine::{rows, s},
    ui::{collaboration as collab, palette},
};
use eframe::egui::{self, Align2, Color32, FontId, Pos2, Rect, Sense, Shape, Stroke, Vec2};
use serde_json::Value;
use std::collections::HashMap;
use std::time::Duration;

// Illustration pigments stay constant across themes. All interactive labels use the UI palette.
const INK: Color32 = Color32::from_rgb(33, 48, 59);
const MUTED: Color32 = Color32::from_rgb(84, 101, 111);
const TEAL: Color32 = Color32::from_rgb(23, 104, 94);
const CREAM: Color32 = Color32::from_rgb(255, 253, 245);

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

fn status_mark(p: &egui::Painter, center: Pos2, state: &str, color: Color32) {
    match state {
        "blocked" | "waiting" | "unknown" => {
            let x = Vec2::new(5., 0.);
            let y = Vec2::new(0., 5.);
            poly(
                p,
                &[center - x, center - y, center + x, center + y],
                color,
                color,
            );
        }
        "running" | "turn" => {
            p.circle_stroke(center, 5., Stroke::new(1.5_f32, color));
            p.circle_filled(center, 2., color);
        }
        _ => {
            p.circle_filled(center, 3.5, color);
        }
    }
}

fn status_ink(ui: &egui::Ui, state: &str) -> Color32 {
    let colors = palette(ui.ctx());
    match state {
        "blocked" | "unknown" => colors.danger,
        "waiting" => colors.attention,
        "running" | "turn" => colors.success,
        "idle" | "stopped" => colors.muted,
        _ => colors.accent,
    }
}

fn describe_target(response: egui::Response, selected: bool, label: String) {
    response.widget_info(|| {
        egui::WidgetInfo::selected(
            egui::WidgetType::Button,
            response.enabled(),
            selected,
            &label,
        )
    });
    if response.gained_focus() {
        response.scroll_to_me(None);
    }
    if response.has_focus() {
        response.show_tooltip_text(label);
    } else {
        response
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(label);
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

fn resident_font(ui: &egui::Ui, size: f32) -> FontId {
    FontId::new(
        size,
        ui.style().text_styles[&egui::TextStyle::Heading]
            .family
            .clone(),
    )
}

// Measure with the active typeface. A character count cannot bound wide glyphs.
fn caption(p: &egui::Painter, pos: Pos2, width: f32, value: &str, font: FontId, color: Color32) {
    let mut job =
        egui::text::LayoutJob::simple_singleline(value.replace(['\n', '\r'], " "), font, color);
    job.wrap = egui::text::TextWrapping::truncate_at_width(width.max(1.));
    p.galley(pos, p.layout_job(job), color);
}

// Each house is painted in its own local landscape, keeping the artwork crisp at any window size.
fn house(
    p: &egui::Painter,
    rect: Rect,
    index: usize,
    running: bool,
    phase: f32,
) -> (Pos2, Color32, f32) {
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
    (pt(31., 130.), roof, s)
}

fn resident(p: &egui::Painter, person: Pos2, roof: Color32, s: f32) {
    let edge = Color32::from_rgb(73, 91, 74);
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

// Store only transient geometry and IDs, never message bodies. The clock stops
// while motion is paused, including the stream, fountain and chimney smoke.
#[derive(Default)]
pub struct Motion {
    pub paused: bool,
    last_view: Option<egui::Id>,
    last: Option<f64>,
    elapsed: f32,
    run: String,
    positions: HashMap<String, Vec2>,
    latest: String,
    flights: Vec<(String, f32)>,
}

impl Motion {
    fn tick(&mut self, now: f64, run: &Value) -> f32 {
        let dt = (now - self.last.replace(now).unwrap_or(now)).clamp(0., 0.12) as f32;
        if self.run != s(run, "id") {
            self.run = s(run, "id").to_owned();
            self.positions.clear();
            self.latest.clear();
            self.flights.clear();
        }
        let mail = rows(run, "mail");
        if let Some(last) = mail.last().filter(|m| m["id"] != self.latest) {
            // Never replay the whole mailbox on opening the project.
            let first = mail
                .iter()
                .rposition(|m| m["id"] == self.latest)
                .map_or(mail.len() - 1, |i| i + 1);
            if !self.paused {
                for m in &mail[first..] {
                    self.flights.push((s(m, "id").into(), 0.));
                }
                if self.flights.len() > 8 {
                    self.flights.drain(..self.flights.len() - 8);
                }
            }
            self.latest = s(last, "id").into();
        }
        if self.paused {
            return 0.;
        }
        self.elapsed += dt;
        self.flights.retain_mut(|(_, progress)| {
            *progress += dt / 1.65;
            *progress < 1.
        });
        dt
    }

    fn walk(&mut self, id: &str, home: Vec2, target: Vec2, dt: f32) -> Vec2 {
        let pos = self.positions.entry(id.into()).or_insert(home);
        if dt > 0. {
            let delta = target - *pos;
            *pos += delta * (dt * 4.).min(1.);
            if delta.length() < 0.5 {
                *pos = target;
            }
        }
        *pos
    }
}

pub(crate) fn gathering(run: &Value, id: &str) -> bool {
    match s(run, "phase") {
        "meeting" => collab::attending(run, id),
        "pod" => collab::at_pod(run, id),
        _ => false,
    }
}

fn envelope(p: &egui::Painter, from: Pos2, to: Pos2, t: f32) {
    let point = |t: f32| {
        from + (to - from) * t - Vec2::new(0., (t * std::f32::consts::PI).sin() * 62. + 13.)
    };
    for i in 1..=5 {
        let tail = t - i as f32 * 0.036;
        if tail > 0. {
            p.circle_filled(point(tail), 3. - i as f32 * 0.35, CREAM);
        }
    }
    let center = point(t);
    let rect = Rect::from_center_size(center, Vec2::new(26., 18.));
    p.rect_filled(
        rect.translate(Vec2::new(1., 3.)),
        3.,
        Color32::from_black_alpha(45),
    );
    p.rect_filled(rect, 3., CREAM);
    p.rect_stroke(
        rect,
        3.,
        Stroke::new(1.6_f32, INK),
        egui::StrokeKind::Inside,
    );
    line(p, &[rect.left_top(), center, rect.right_top()], INK, 1.5);
    p.circle_filled(center, 3., Color32::from_rgb(193, 80, 55));
}

pub(crate) fn active_run(project: &Value) -> &Value {
    collab::current(project)
        .filter(|r| r["status"] == "running")
        .unwrap_or(&Value::Null)
}

pub(crate) fn visible(a: &Value, run: &Value, filter: &str, status_filter: usize) -> bool {
    matches(a, filter)
        && if collab::member(run, s(a, "id")) {
            status_filter <= 1
        } else {
            let status = s(a, "status");
            match status_filter {
                1 => matches!(status, "running" | "queued" | "waiting"),
                2 => matches!(status, "idle" | "stopped"),
                3 => matches!(status, "blocked" | "waiting" | "unknown"),
                _ => true,
            }
        }
}

pub(crate) fn display_status<'a>(agent: &'a Value, run: &'a Value) -> &'a str {
    let id = s(agent, "id");
    if !collab::member(run, id) {
        field(agent, "status", "idle")
    } else if run["actor"] == id {
        "turn"
    } else if gathering(run, id) {
        s(run, "phase")
    } else {
        "team"
    }
}

/// Render a project neighbourhood or its compact operations roster.
/// The caller owns selection, playback controls and the surrounding application chrome.
pub fn show(
    ui: &mut egui::Ui,
    project: &Value,
    selected: &mut String,
    operations: bool,
    motion: &mut Motion,
    filter: &str,
    status_filter: usize,
) {
    let run = active_run(project);
    let dt = motion.tick(ui.input(|i| i.time), run);
    let agents: Vec<_> = rows(project, "agents")
        .iter()
        .filter(|a| visible(a, run, filter, status_filter))
        .collect();
    if operations {
        roster_heading(ui, agents.len(), rows(project, "agents").len());
    }
    if agents.is_empty() {
        return;
    }
    // Reveal a selection carried over from the other view or a changed filter.
    // Leave manual scrolling alone until the view changes again.
    let view = egui::Id::new((operations, selected.as_str(), filter, status_filter));
    let reveal = motion.last_view.replace(view) != Some(view);
    if operations {
        roster(ui, project, &agents, selected, reveal);
        return;
    }
    if !motion.paused {
        ui.ctx()
            .request_repaint_after(Duration::from_millis(if run.is_null() { 100 } else { 33 }));
    }
    let colors = palette(ui.ctx());
    let phase = motion.elapsed * 2.;
    let gathered: Vec<_> = agents
        .iter()
        .map(|a| s(a, "id"))
        .filter(|id| gathering(run, id))
        .collect();
    // Reserve a permanent strip for the duration of a run, so a phase
    // transition never shifts the houses or moving targets.
    let plaza = if run.is_null() {
        0.
    } else {
        82. + 36. * rows(&run["brief"], "members").len().div_ceil(5) as f32
    };
    let height = ui.available_height();
    egui::ScrollArea::vertical()
        .id_salt("town")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            let w = ui.available_width();
            let cols = if w > 810. && agents.len() > 4 { 3 } else { 2 };
            let n = agents.len().div_ceil(cols).max(2);
            let h = height.max(222. * n as f32 + 32. + plaza);
            let (r, _) = ui.allocate_exact_size(Vec2::new(w, h), Sense::hover());
            let p = ui.painter_at(r);
            let pt = |x: f32, y: f32| r.min + Vec2::new(x, y);
            let grass = Color32::from_rgb(198, 222, 164);
            let lane = Color32::from_rgb(243, 218, 165);
            let water = Color32::from_rgb(116, 194, 191);
            let center = w * 0.46;
            let row_h = (h - 32. - plaza) / n as f32;
            let row_top = |row: usize| 16. + row_h * row as f32 + if row == 0 { 0. } else { plaza };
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
                let y = row_top(row) + row_h * 0.59;
                path(&[pt(col_w * 0.5, y), pt(w * 0.92 - col_w * 0.5, y)], 20.);
                for x in [col_w * 0.5, w * 0.92 - col_w * 0.5] {
                    p.circle_filled(pt(x, y), 19., lane);
                }
                if row + 1 < n {
                    let y = row_top(row) + row_h + if row == 0 && plaza > 0. { 42. } else { 0. };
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
                    if response.has_focus() || response.hovered() || *selected == "meeting" {
                        p.circle_stroke(fountain, 35., Stroke::new(2.0_f32, colors.accent));
                    }
                    describe_target(
                        response,
                        *selected == "meeting",
                        "Town center · meetings".into(),
                    );
                }
            }
            for k in 0..n * 6 {
                let x = if k % 2 == 0 { 0.055 } else { 0.825 };
                let y = row_top(k / 6) + row_h * (0.18 + 0.1 * ((k % 6) / 2) as f32);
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
            let mut walkers = vec![];
            let mut visible = HashMap::new();
            for (index, a) in agents.iter().enumerate() {
                let id = field(a, "id", "");
                let x = col_w * (index % cols) as f32 + col_w * 0.5;
                let y = row_top(index / cols);
                let size = (row_h - 59.).min(col_w * 0.75).min(216.);
                let top = y + (row_h - size - 41.) * 0.5;
                let region = Rect::from_center_size(pt(x, top + size * 0.5), Vec2::new(size, size));
                let active = *selected == id;
                let status = display_status(a, run);
                let name = field(a, "name", "Agent");
                let state = if active || status != "idle" {
                    format!(" · {status}")
                } else {
                    String::new()
                };
                let font = resident_font(ui, 14.);
                let state_width = p
                    .layout_no_wrap(state.clone(), FontId::proportional(14.), colors.ink)
                    .size()
                    .x;
                let width = p
                    .layout_no_wrap(name.to_owned(), font.clone(), colors.ink)
                    .size()
                    .x
                    + state_width
                    + 34.;
                let sign = Rect::from_center_size(
                    pt(x, top + size * 0.81 + 17.),
                    Vec2::new(width.min(col_w - 24.), 30.),
                );
                let hit = region
                    .union(Rect::from_center_size(
                        sign.center(),
                        Vec2::new((col_w - 24.).min(191.), 47.),
                    ))
                    .union(sign);
                let response = ui.interact(hit, ui.id().with(id), Sense::click());
                if active && reveal {
                    response.scroll_to_me(None);
                }
                if response.clicked() {
                    *selected = id.into();
                }
                let on_team = collab::member(run, id);
                let actor = run["actor"] == id;
                let index = crate::engine::rows(project, "agents")
                    .iter()
                    .position(|other| other["id"] == id)
                    .unwrap_or(index);
                let working = status == "running" || actor;
                let (home, coat, scale) = house(&p, region, index, working, phase + index as f32);
                let bob = if working {
                    (phase + index as f32).sin() * 1.8
                } else {
                    0.
                };
                if on_team {
                    let target = if let Some(slot) = gathered.iter().position(|other| *other == id)
                    {
                        let col = slot % 5;
                        let count = (gathered.len() - slot / 5 * 5).min(5);
                        let venue = if run["phase"] == "pod" {
                            w * 0.75
                        } else {
                            center
                        };
                        pt(
                            venue + (col as f32 - (count - 1) as f32 * 0.5) * 26.,
                            row_top(0) + row_h + 96. + (slot / 5) as f32 * 36.,
                        )
                    } else {
                        home
                    };
                    let pos = r.min + motion.walk(id, home - r.min, target - r.min, dt);
                    visible.insert(id, pos);
                    walkers.push((id, pos + Vec2::new(0., bob), coat, actor));
                } else {
                    resident(&p, home + Vec2::new(0., bob), coat, scale);
                }
                let (bg, ink) = if active {
                    (colors.accent, colors.on_accent)
                } else {
                    (colors.surface, colors.ink)
                };
                p.rect_filled(
                    sign.translate(Vec2::new(0., 2.)),
                    7.,
                    Color32::from_black_alpha(40),
                );
                p.rect_filled(sign, 7., bg);
                if response.hovered() || response.has_focus() || active {
                    p.rect_stroke(
                        sign,
                        7.,
                        Stroke::new(
                            2.0_f32,
                            if active {
                                colors.on_accent
                            } else {
                                colors.accent
                            },
                        ),
                        egui::StrokeKind::Outside,
                    );
                }
                if active && !on_team {
                    p.circle_stroke(
                        home + Vec2::new(0., 9. * scale),
                        10. * scale,
                        Stroke::new(2.0_f32, colors.accent),
                    );
                }
                status_mark(
                    &p,
                    sign.left_center() + Vec2::new(12., 0.),
                    status,
                    if active { ink } else { status_ink(ui, status) },
                );
                caption(
                    &p,
                    sign.left_top() + Vec2::new(23., 5.),
                    sign.width() - state_width - 31.,
                    name,
                    font,
                    ink,
                );
                if !state.is_empty() {
                    text(
                        &p,
                        sign.right_center() - Vec2::new(9., 0.),
                        Align2::RIGHT_CENTER,
                        &state,
                        14.,
                        ink,
                    );
                }
                let unread = crate::engine::rows(project, "mail")
                    .iter()
                    .filter(|m| m["read"] == false && m["to"] == id)
                    .count();
                if unread > 0 {
                    p.circle_filled(sign.right_top(), 12., colors.danger);
                    text(
                        &p,
                        sign.right_top(),
                        Align2::CENTER_CENTER,
                        &unread.to_string(),
                        13.,
                        colors.surface,
                    );
                }
                let task = if on_team {
                    collab::assignment(run, id)
                } else {
                    field(a, "task", "No current task")
                };
                describe_target(
                    response,
                    active,
                    format!("{name} · {} · {status}\n{task}", field(a, "role", "")),
                );
            }
            // Paint venue signs above the scenery, which reach the lane in compact windows.
            let lane_y = row_top(0) + row_h + if plaza > 0. { 42. } else { 0. };
            landmark(ui, &p, pt(w * 0.13, lane_y), true, selected);
            landmark(ui, &p, pt(w * 0.75, lane_y), false, selected);
            for (id, pos, coat, actor) in walkers {
                let center = pos - Vec2::new(0., 5.);
                let response = ui.interact(
                    Rect::from_center_size(center, Vec2::new(24., 32.)),
                    ui.id().with(("walker", id)),
                    Sense::click(),
                );
                if response.clicked() {
                    *selected = id.to_owned();
                }
                if response.has_focus() || *selected == id {
                    p.circle_stroke(
                        pos + Vec2::new(0., 10.),
                        11.,
                        Stroke::new(2.0_f32, colors.accent),
                    );
                }
                describe_target(
                    response,
                    *selected == id,
                    format!("{} · {}", collab::who(run, id), collab::assignment(run, id)),
                );
                p.add(Shape::ellipse_filled(
                    pos + Vec2::new(0., 11.),
                    Vec2::new(10., 3.),
                    Color32::from_black_alpha(45),
                ));
                if actor {
                    p.circle_filled(
                        pos - Vec2::new(0., 5.),
                        17.,
                        Color32::from_rgb(255, 222, 128),
                    );
                    p.circle_stroke(pos - Vec2::new(0., 5.), 17., Stroke::new(1.6_f32, INK));
                }
                resident(&p, pos, coat, 1.);
            }
            for (id, t) in &motion.flights {
                if let Some(m) = rows(run, "mail").iter().find(|m| m["id"] == *id)
                    && let (Some(from), Some(to)) =
                        (visible.get(s(m, "from")), visible.get(s(m, "to")))
                {
                    envelope(&p, *from, *to, *t);
                }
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
    let active = *selected == id || r.hovered() || r.has_focus();
    describe_target(r, *selected == id, name.into());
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
    let sign = area(-44., 9., 44., 35.);
    p.rect_filled(sign, 7., INK);
    if active {
        p.rect_stroke(
            sign,
            7.,
            Stroke::new(2.0_f32, Color32::WHITE),
            egui::StrokeKind::Outside,
        );
    }
    text(
        p,
        sign.center(),
        Align2::CENTER_CENTER,
        name,
        13.,
        Color32::WHITE,
    );
}

fn roster_heading(ui: &mut egui::Ui, visible: usize, total: usize) {
    ui.horizontal(|ui| {
        ui.heading("Operations");
        let count = if visible == total {
            total.to_string()
        } else {
            format!("{visible} of {total}")
        };
        let noun = if total == 1 { "resident" } else { "residents" };
        ui.colored_label(palette(ui.ctx()).muted, format!("{count} {noun}"));
    });
}

fn roster(
    ui: &mut egui::Ui,
    project: &Value,
    agents: &[&Value],
    selected: &mut String,
    mut reveal: bool,
) {
    let run = collab::current(project).unwrap_or(&Value::Null);
    if !ui.ctx().wants_keyboard_input() {
        let index = agents.iter().position(|a| a["id"] == *selected);
        let next = ui.input(|i| {
            if i.key_pressed(egui::Key::ArrowDown) {
                Some(index.map_or(0, |i| (i + 1) % agents.len()))
            } else if i.key_pressed(egui::Key::ArrowUp) {
                Some((index.unwrap_or(0) + agents.len() - 1) % agents.len())
            } else if i.key_pressed(egui::Key::Enter) {
                Some(index.unwrap_or(0))
            } else {
                None
            }
        });
        if let Some(i) = next {
            *selected = field(agents[i], "id", "").into();
            reveal = true;
        }
    }
    let colors = palette(ui.ctx());
    egui::ScrollArea::vertical().id_salt("ops").show(ui, |ui| {
        if !run.is_null() {
            collab::operations(ui, run, selected);
        }
        let width = ui.available_width();
        let narrow = width < 510.;
        ui.spacing_mut().item_spacing.y = 0.;
        for a in agents {
            let id = field(a, "id", "");
            let name = field(a, "name", "Agent");
            let role = field(a, "role", "");
            let status = display_status(a, run);
            let (task, detail, event) = if collab::member(run, id) {
                (
                    collab::assignment(run, id),
                    format!("{} · {}", collab::runtime(&run["brief"]), s(run, "phase")),
                    rows(run, "log")
                        .iter()
                        .rev()
                        .find(|e| e["agent"] == id)
                        .map(|e| s(e, "text"))
                        .unwrap_or("Awaiting first turn"),
                )
            } else {
                (
                    s(a, "task"),
                    format!("{} / {}", field(a, "provider", ""), field(a, "model", "")),
                    rows(project, "events")
                        .iter()
                        .find(|e| e["agent"] == id)
                        .map(|e| s(e, "text"))
                        .unwrap_or_default(),
                )
            };
            let (r, response) = ui.allocate_exact_size(
                Vec2::new(width, if narrow { 94. } else { 74. }),
                Sense::click(),
            );
            if response.clicked() {
                *selected = id.into();
            }
            let active = *selected == id;
            if reveal && active {
                response.scroll_to_me(None);
            }
            let p = ui.painter_at(r);
            let pt = |x, y| r.min + Vec2::new(x, y);
            p.rect_filled(r, 0., if active { colors.soft } else { colors.surface });
            if response.hovered() && !active {
                p.rect_filled(r, 0., colors.soft.gamma_multiply(0.5));
            }
            p.hline(
                r.x_range(),
                r.bottom() - 0.5,
                Stroke::new(1.0_f32, colors.border),
            );
            if active {
                p.rect_filled(
                    Rect::from_min_size(r.min, Vec2::new(3., r.height())),
                    0.,
                    colors.accent,
                );
            }
            let state = match status {
                "turn" => "Taking a turn",
                "team" => "On team",
                "pod" => "Office pod",
                "meeting" => "Meeting",
                "idle" => "Idle",
                "running" => "Running",
                "waiting" => "Waiting",
                "stopped" => "Stopped",
                "blocked" => "Blocked",
                "unknown" => "Unknown",
                "queued" => "Queued",
                other => other,
            };
            let right = width - 114.;
            let left = if narrow {
                16.
            } else {
                (width * 0.32).min(260.)
            };
            let name_width = if narrow { right - 28. } else { left - 32. };
            caption(
                &p,
                pt(16., if narrow { 9. } else { 15. }),
                name_width,
                name,
                resident_font(ui, 17.),
                colors.ink,
            );
            caption(
                &p,
                pt(16., if narrow { 31. } else { 40. }),
                name_width,
                role,
                FontId::proportional(14.),
                colors.muted,
            );
            let task_width = if narrow {
                width - 32.
            } else {
                right - left - 12.
            };
            let first = if narrow { 51. } else { 16. };
            let center = if narrow { 61. } else { 27. };
            let both = !task.is_empty() && !event.is_empty();
            if !task.is_empty() {
                caption(
                    &p,
                    pt(left, if both { first } else { center }),
                    task_width,
                    task,
                    FontId::proportional(15.),
                    colors.ink,
                );
            }
            if !event.is_empty() {
                let y = if both { first + 22. } else { center };
                caption(
                    &p,
                    pt(left, y),
                    task_width,
                    event,
                    FontId::proportional(13.),
                    colors.muted,
                );
            } else if task.is_empty() {
                text(
                    &p,
                    pt(left, center),
                    Align2::LEFT_TOP,
                    "—",
                    15.,
                    colors.muted,
                );
            }
            let color = status_ink(ui, status);
            let queued = rows(a, "queue").len();
            let y = if narrow || queued > 0 { 18. } else { 28. };
            status_mark(&p, pt(right, y + 9.), status, color);
            caption(
                &p,
                pt(right + 12., y),
                96.,
                state,
                FontId::proportional(14.),
                color,
            );
            if queued > 0 {
                caption(
                    &p,
                    pt(right + 12., y + 21.),
                    96.,
                    &format!("{queued} queued"),
                    FontId::proportional(13.),
                    colors.muted,
                );
            }
            describe_target(
                response,
                active,
                [
                    format!("{name} · {role} · {state}"),
                    detail,
                    task.to_owned(),
                    event.to_owned(),
                ]
                .into_iter()
                .filter(|line| !line.is_empty())
                .collect::<Vec<_>>()
                .join("\n"),
            );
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
    fn narrow_captions_elide_wide_glyphs_without_wrapping() {
        let ctx = egui::Context::default();
        let frame = ctx.run(Default::default(), |ctx| {
            caption(
                &ctx.debug_painter(),
                Pos2::ZERO,
                62.,
                "éclair WWWWW\nmore",
                FontId::proportional(17.),
                INK,
            );
        });
        assert!(
            frame
                .shapes
                .iter()
                .any(|shape| matches!(&shape.shape, Shape::Text(t)
            if t.galley.elided && t.galley.rows.len() == 1 && t.galley.size().x <= 62.))
        );
    }

    #[test]
    fn roster_keys_wrap_inside_the_filtered_rows() {
        let project = serde_json::json!({"agents":[
            {"id":"a", "name":"Ada", "status":"idle"},
            {"id":"b", "name":"Ben", "status":"running"},
            {"id":"c", "name":"Cal", "status":"idle"}
        ]});
        let ctx = egui::Context::default();
        let mut selected = "b".to_owned();
        let mut motion = Motion::default();
        let mut press = |key| {
            let input = egui::RawInput {
                events: vec![egui::Event::Key {
                    key,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers::NONE,
                }],
                ..Default::default()
            };
            let _ = ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    show(ui, &project, &mut selected, true, &mut motion, "", 2);
                });
            });
            selected.clone()
        };
        assert_eq!(press(egui::Key::ArrowDown), "a");
        assert_eq!(press(egui::Key::ArrowUp), "c");
        assert_eq!(press(egui::Key::Enter), "c");
        assert_eq!(press(egui::Key::ArrowDown), "a");
    }

    #[test]
    fn travel_follows_the_roster_and_freezes_with_mail_in_flight() {
        let mut run = serde_json::json!({
            "id":"run-1","chief":"Ada","phase":"meeting",
            "meeting":{"required":["Ben","Cy"]},
            "pod":{"integrator":"Cy","tasks":[{"agent":"Ben"}]},
            "mail":[{"id":"a","status":"saved"}]
        });
        for id in ["Ada", "Ben", "Cy"] {
            assert!(gathering(&run, id));
        }
        assert!(!gathering(&run, "Dee"));
        let mut motion = Motion::default();
        motion.tick(0., &run);
        let dt = motion.tick(0.1, &run);
        let home = Vec2::ZERO;
        let center = Vec2::splat(100.);
        let moving = motion.walk("Ben", home, center, dt);
        assert!(moving.x > 0. && moving.x < 100.);
        let frozen = motion.flights.clone();
        assert_eq!(frozen.len(), 1);
        motion.paused = true;
        run["phase"] = serde_json::json!("pod");
        assert!(!gathering(&run, "Ada"));
        assert!(gathering(&run, "Ben") && gathering(&run, "Cy"));
        run["mail"][0]["status"] = serde_json::json!("delivered");
        let dt = motion.tick(10., &run);
        let pod = Vec2::new(200., 100.);
        assert_eq!(motion.walk("Ben", home, pod, dt), moving);
        assert_eq!(motion.flights, frozen);
        motion.paused = false;
        for i in 1..=25 {
            let dt = motion.tick(10. + i as f64 / 10., &run);
            motion.walk("Ben", home, pod, dt);
        }
        assert_eq!(motion.positions["Ben"], pod);
        assert!(motion.flights.is_empty());
        run["mail"]
            .as_array_mut()
            .unwrap()
            .push(serde_json::json!({"id":"b","replyTo":"a"}));
        motion.tick(13., &run);
        assert_eq!(motion.flights[0].0, "b");
        motion.tick(14., &Value::Null);
        assert!(motion.positions.is_empty() && motion.flights.is_empty());
    }
}
