//! The child view owns only rendering and picking. Never give it workspace
//! snapshots, commands, file paths, user instructions, or message bodies.
use super::*;
use std::sync::mpsc::{self, Receiver};
use wry::{
    WebView, WebViewBuilder,
    dpi::{PhysicalPosition, PhysicalSize},
};

const HTML: &str = include_str!("../../town3d/index.html");
const HEAD: &str = r#"<head><meta http-equiv="Content-Security-Policy" content="default-src 'none'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; img-src data:; font-src data:; base-uri 'none'; form-action 'none'">"#;
const STARTUP: Duration = Duration::from_secs(15);

fn palette_id(id: &str) -> &str {
    match id {
        "harbor" | "parchment" | "iris" | "fjord" | "orchard" | "ember" => id,
        _ => "harbor",
    }
}

fn snapshot(
    project: &Value,
    selected: &str,
    paused: bool,
    search: &str,
    filter: usize,
    palette: &str,
) -> Value {
    let run = town::active_run(project);
    let agents: Vec<_> = rows(project, "agents")
        .iter()
        .map(|a| {
            let id = s(a, "id");
            let venue = if collaboration::member(run, id) && town::gathering(run, id) {
                s(run, "phase")
            } else {
                "home"
            };
            json!({
                "id":id, "name":s(a,"name"), "role":s(a,"role"),
                "status":if run["actor"] == id { "running" } else { town::display_status(a, run) },
                "venue":venue,
                "visible":town::visible(a, run, search, filter)
            })
        })
        .collect();
    // Local mail is newest first, workflow mail is appended.
    let mail = if run.is_null() {
        rows(project, "mail").first()
    } else {
        rows(run, "mail").last()
    }
    .map(|m| json!({"id":s(m,"id"),"from":s(m,"from"),"to":s(m,"to")}));
    json!({"projectId":s(project,"id"), "selected":selected, "paused":paused,
           "agents":agents, "mail":mail, "palette":palette_id(palette)})
}

#[derive(Debug, PartialEq)]
enum Event {
    Ready,
    Failed,
    Select(String),
}

fn event(body: &str) -> Option<Event> {
    if body.len() > 256 {
        return None;
    }
    let v: Value = serde_json::from_str(body).ok()?;
    let fields = v.as_object()?.len();
    match (s(&v, "type"), fields) {
        ("ready", 1) => Some(Event::Ready),
        ("failed", 1) => Some(Event::Failed),
        ("select", 2) => Some(Event::Select(v["id"].as_str()?.into())),
        _ => None,
    }
}

fn selectable(state: &Value, id: &str) -> bool {
    matches!(id, "mail" | "meeting" | "pod")
        || rows(state, "agents")
            .iter()
            .any(|a| a["id"] == id && a["visible"] == true)
}

fn bounds(rect: egui::Rect, scale: f32) -> wry::Rect {
    // Round both edges in physical pixels, including egui's zoom factor.
    let x = (rect.left() * scale).round() as i32;
    let y = (rect.top() * scale).round() as i32;
    let width = ((rect.right() * scale).round() as i32 - x).max(1) as u32;
    let height = ((rect.bottom() * scale).round() as i32 - y).max(1) as u32;
    wry::Rect {
        position: PhysicalPosition::new(x, y).into(),
        size: PhysicalSize::new(width, height).into(),
    }
}

// Wry child windows require Xlib. Probe the display before asking winit
// to use XWayland, so a stale DISPLAY can still fall back to native Wayland.
#[cfg(target_os = "linux")]
pub(crate) fn prefer_x11() -> bool {
    std::env::var_os("AGENTVILLE_2D").is_none()
        && (std::env::var_os("WAYLAND_DISPLAY").is_some()
            || std::env::var_os("WAYLAND_SOCKET").is_some())
        && std::env::var_os("DISPLAY").is_some()
        && x11rb::connect(None).is_ok()
}

struct Child {
    view: WebView,
    events: Receiver<Event>,
    started: Instant,
    ready: bool,
    visible: bool,
    bounds: wry::Rect,
    sent: Value,
    source: std::sync::Weak<Value>,
    search: String,
    filter: usize,
}

impl Child {
    fn open(frame: &eframe::Frame, ctx: &egui::Context, bounds: wry::Rect) -> Option<Self> {
        #[cfg(target_os = "linux")]
        {
            use gtk::prelude::DisplayExtManual;
            use raw_window_handle::{HasWindowHandle, RawWindowHandle};
            if !matches!(
                frame.window_handle().ok()?.as_raw(),
                RawWindowHandle::Xlib(_)
            ) {
                return None;
            }
            gtk::gdk::set_allowed_backends("x11");
            gtk::init().ok()?;
            if !gtk::gdk::Display::default()?.backend().is_x11() {
                return None;
            }
        }
        if !HTML.contains("<head>") {
            return None;
        }
        let (tx, events) = mpsc::sync_channel(32);
        let wake = ctx.clone();
        let builder = WebViewBuilder::new()
            .with_html(HTML.replacen("<head>", HEAD, 1))
            .with_bounds(bounds)
            .with_focused(false)
            .with_devtools(false)
            .with_incognito(true)
            .with_navigation_handler(|url| url == "about:blank")
            .with_new_window_req_handler(|_, _| wry::NewWindowResponse::Deny)
            .with_permission_handler(|_| wry::PermissionResponse::Deny)
            .with_download_started_handler(|_, _| false)
            .with_drag_drop_handler(|_| true)
            .with_ipc_handler(move |request| {
                if let Some(event) = event(request.body()) {
                    let _ = tx.try_send(event);
                    wake.request_repaint();
                }
            });
        #[cfg(windows)]
        let builder = {
            use wry::WebViewBuilderExtWindows;
            builder
                .with_default_context_menus(false)
                .with_browser_accelerator_keys(false)
        };
        let view = builder.build_as_child(frame).ok()?;
        #[cfg(target_os = "linux")]
        {
            use gtk::{gdk::EventMask, prelude::WidgetExt};
            use wry::WebViewExtUnix;
            // XInput otherwise routes keys to WebKit while the pointer is
            // over the canvas, even when an egui text field has focus.
            let widget = view.webview();
            widget.set_can_focus(false);
            for window in [widget.window()?, widget.toplevel()?.window()?] {
                window.set_events(
                    window.events() - (EventMask::KEY_PRESS_MASK | EventMask::KEY_RELEASE_MASK),
                );
            }
        }
        Some(Self {
            view,
            events,
            started: Instant::now(),
            ready: false,
            visible: true,
            bounds,
            sent: Value::Null,
            source: std::sync::Weak::new(),
            search: String::new(),
            filter: 0,
        })
    }
    fn sync(&mut self, ctx: &egui::Context, rect: Option<wry::Rect>, app: &mut App) -> Option<()> {
        #[cfg(target_os = "linux")]
        {
            // Winit owns the main loop. Bound GTK work so a busy page cannot
            // starve native input (especially Stop) or keep a hidden GPU busy.
            for _ in 0..32 {
                if !gtk::events_pending() {
                    break;
                }
                gtk::main_iteration_do(false);
            }
            let ms = if rect.is_none() {
                250
            } else if app.motion.paused && self.ready {
                80
            } else {
                33
            };
            ctx.request_repaint_after(Duration::from_millis(ms));
        }
        let visible = rect.is_some();
        if self.visible != visible {
            self.view.set_visible(visible).ok()?;
        }
        // GTK restores its initial allocation on show, even after a resize.
        if let Some(bounds) = rect
            && (self.bounds != bounds || !self.visible)
        {
            self.view.set_bounds(bounds).ok()?;
            self.bounds = bounds;
        }
        let paused = app.motion.paused || !visible;
        let palette = crate::ui::palette(ctx).id;
        let mut events = self.events.try_iter().peekable();
        // GTK needs a pump between backend ticks. Skip projecting the roster
        // on these frames unless a click or a native control changed it.
        if self.ready
            && events.peek().is_none()
            && self.visible == visible
            && self.sent["selected"] == app.selected
            && self.sent["paused"] == paused
            && self.sent["palette"] == palette
            && self.search == app.search
            && self.filter == app.filter
            && self.source.as_ptr() == Arc::as_ptr(&app.state)
        {
            return Some(());
        }
        self.source = Arc::downgrade(&app.state);
        self.search.clone_from(&app.search);
        self.filter = app.filter;
        let mut state = snapshot(
            &app.direct.town(&app.state["project"]),
            &app.selected,
            paused,
            &app.search,
            app.filter,
            palette,
        );
        for event in events {
            match event {
                Event::Failed => return None,
                Event::Ready => self.ready = true,
                Event::Select(id)
                    if visible
                        && self.visible
                        && self.ready
                        && self.sent["projectId"] == state["projectId"]
                        && selectable(&self.sent, &id)
                        && selectable(&state, &id) =>
                {
                    app.selected = id;
                    state["selected"] = json!(app.selected);
                    #[cfg(not(target_os = "linux"))]
                    let _ = self.view.focus_parent();
                    ctx.request_repaint();
                }
                Event::Select(_) => {}
            }
        }
        self.visible = visible;
        if !self.ready {
            ctx.request_repaint_after(STARTUP.checked_sub(self.started.elapsed())?);
        } else if state != self.sent {
            let script = format!(
                "try {{window.agentvilleUpdate({state})}} catch {{window.ipc.postMessage('{{\"type\":\"failed\"}}')}}"
            );
            self.view.evaluate_script(&script).ok()?;
            self.sent = state;
        }
        Some(())
    }
}

#[derive(Default)]
pub(super) struct Scene {
    rect: Option<egui::Rect>,
    child: Option<Child>,
}

impl Scene {
    pub(super) fn reserve(&mut self, ui: &mut Ui) {
        let rect = ui.available_rect_before_wrap().intersect(ui.clip_rect());
        self.rect = Some(rect);
        ui.allocate_rect(rect, egui::Sense::hover());
        let c = palette(ui.ctx());
        ui.painter().rect_filled(rect, 8., c.surface);
        houses(
            ui,
            egui::Rect::from_center_size(rect.center(), vec2(42., 42.)),
            c,
        );
    }

    fn sync(&mut self, ctx: &egui::Context, frame: &eframe::Frame, app: &mut App) -> Option<()> {
        let rect = self
            .rect
            .take()
            .filter(|r| {
                r.is_positive()
                    && !app.operations
                    && app.confirmation.is_none()
                    && !app.direct.modal()
                    && !egui::Popup::is_any_open(ctx)
                    && !ctx.memory(|memory| {
                        memory.areas().visible_layer_ids().iter().any(|layer| {
                            layer.order == egui::Order::Tooltip
                                && memory
                                    .area_rect(layer.id)
                                    .is_some_and(|area| area.intersects(*r))
                        })
                    })
                    && !ctx.input(|i| i.viewport().minimized == Some(true))
            })
            .map(|r| bounds(r, ctx.pixels_per_point()));
        if self.child.is_none()
            && let Some(bounds) = rect
        {
            self.child = Some(Child::open(frame, ctx, bounds)?);
        }
        if let Some(child) = &mut self.child {
            child.sync(ctx, rect, app)?;
        }
        Some(())
    }
}

impl App {
    pub(super) fn sync_scene(&mut self, ctx: &egui::Context, frame: &eframe::Frame) {
        if let Some(mut scene) = self.scene.take() {
            if scene.sync(ctx, frame, self).is_some() {
                self.scene = Some(scene);
            } else {
                // Dropping Wry queues XDestroyWindow. No more GTK iterations
                // will run after fallback, so send the request immediately.
                drop(scene);
                #[cfg(target_os = "linux")]
                if gtk::is_initialized_main_thread()
                    && let Some(display) = gtk::gdk::Display::default()
                {
                    display.flush();
                }
                ctx.request_repaint();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn projection_limits_fields_and_preserves_plots_when_filtering() {
        let p = json!({
            "id":"p", "memory":"internal",
            "agents":[
                {"id":"a", "name":"O'Neil \"A\"", "role":"Chief", "status":"idle",
                 "task":"unpublished", "instructions":"internal", "provider":"private"},
                {"id":"b", "name":"Lee", "role":"Editor", "status":"waiting"}
            ],
            "mail":[{"id":"new","from":"a","to":"b","text":"confidential"},{"id":"old"}]
        });
        let scene = snapshot(&p, "a", true, "Lee", 3, "fjord");
        assert_eq!(
            scene,
            json!({
                "projectId":"p", "selected":"a", "paused":true, "palette":"fjord",
                "agents":[
                    {"id":"a","name":"O'Neil \"A\"","role":"Chief","status":"idle","venue":"home","visible":false},
                    {"id":"b","name":"Lee","role":"Editor","status":"waiting","venue":"home","visible":true}
                ],
                "mail":{"id":"new","from":"a","to":"b"}
            })
        );
        assert!(!selectable(&scene, "a"));
        assert!(selectable(&scene, "b"));
        assert!(!selectable(&scene, "settings"));
        for site in ["meeting", "pod", "mail"] {
            assert!(selectable(&scene, site));
        }
    }

    #[test]
    fn workflow_tracks_attendance_and_newest_delivery_only_during_run() {
        let mut p = json!({
            "id":"town", "brief":{"revision":4},
            "agents":[{"id":"a","name":"A","role":"Chief","status":"idle"},
                      {"id":"b","name":"B","role":"Editor","status":"idle"}],
            "workflow":{"brief":{"revision":4,"mode":"scripted","members":["a","b"]},
                "status":"running","phase":"meeting","chief":"a","actor":"b",
                "meeting":{"required":["b"]},"pod":{"tasks":[{"agent":"b","task":"internal"}]},
                "mail":[{"id":"old"},{"id":"new","from":"a","to":"b","text":"internal"}]}
        });
        let meeting = snapshot(&p, "meeting", false, "", 1, "harbor");
        assert_eq!(meeting["agents"][0]["venue"], "meeting");
        assert_eq!(meeting["agents"][1]["venue"], "meeting");
        assert_eq!(meeting["agents"][1]["visible"], true);
        assert_eq!(meeting["agents"][1]["status"], "running");
        assert_eq!(meeting["mail"], json!({"id":"new","from":"a","to":"b"}));
        p["workflow"]["phase"] = json!("pod");
        let pod = snapshot(&p, "pod", false, "", 0, "harbor");
        assert_eq!(pod["agents"][0]["venue"], "home");
        assert_eq!(pod["agents"][1]["venue"], "pod");
        assert!(!pod.to_string().contains("internal"));
        p["workflow"]["status"] = json!("stopped");
        let stopped = snapshot(&p, "a", false, "", 1, "harbor");
        assert_eq!(stopped["agents"][1]["venue"], "home");
        assert_eq!(stopped["agents"][1]["visible"], false);
        assert!(stopped["mail"].is_null());
    }

    #[test]
    fn cosmetic_ids_are_allowlisted_and_never_accepted_as_commands() {
        let project = json!({"id":"town", "palette":"private"});
        let project_view = |id| snapshot(&project, "mail", true, "", 0, id);
        let mut expected = project_view("harbor");
        for invalid in ["", "Fjord", "private", "var(--ink)", "__proto__"] {
            assert_eq!(project_view(invalid), expected);
        }
        for id in ["harbor", "parchment", "iris", "fjord", "orchard", "ember"] {
            expected["palette"] = json!(id);
            assert_eq!(project_view(id), expected);
        }
        assert_eq!(event(r#"{"type":"palette","id":"iris"}"#), None);
    }

    #[test]
    fn ipc_is_limited_to_lifecycle_and_selection() {
        assert_eq!(event(r#"{"type":"ready"}"#), Some(Event::Ready));
        assert_eq!(event(r#"{"type":"failed"}"#), Some(Event::Failed));
        assert_eq!(
            event(r#"{"type":"select","id":"pod"}"#),
            Some(Event::Select("pod".into()))
        );
        for invalid in [
            "bad",
            r#"{"type":"run"}"#,
            r#"{"type":"select","id":42}"#,
            r#"{"type":"select","id":"pod","command":"run"}"#,
            r#"{"type":"ready","id":""}"#,
        ] {
            assert_eq!(event(invalid), None);
        }
        assert!(event(&json!({"type":"select","id":"x".repeat(300)}).to_string()).is_none());
    }

    #[test]
    fn scales_and_rounds_each_viewport_edge() {
        let r = bounds(
            egui::Rect::from_min_max(egui::pos2(10., 21.), egui::pos2(210.5, 101.)),
            1.5,
        );
        assert_eq!(r.position, PhysicalPosition::new(15, 32).into());
        assert_eq!(r.size, PhysicalSize::new(301, 120).into());
    }
}
