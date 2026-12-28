//! The bar at the top of the window, and who draws the window's frame.
//!
//! `craft-window` decides the frame, as for the ArtCraft apps: on Windows
//! the app's own bar is the title bar, with the three window buttons at the
//! right, unless the user turns on "Use system title bar" (or sets
//! `CLEANCRAFT_TITLEBAR` or `CRAFT_TITLEBAR` to `system`). The decision is
//! put on the window before it opens (`policy::apply`) and changed while it
//! is open (`policy::reframe`).
//!
//! With its own frame, the window has no title bar and no border of
//! Windows'. The bar drawn here takes over: it moves the window, a double
//! click maximizes or restores it, and its buttons minimize, maximize and
//! close. `craft-window` answers Windows' hit test from what this module
//! reports ([`BarHits`]), so that moving, resizing at the edges and the
//! snap layouts of the maximize button are Windows' own. Where that cannot
//! be set up, the bar still moves and maximizes the window through egui.
//!
//! The window buttons are no Tab stops, as Windows' own are not; a screen
//! reader finds and presses them by their names.

use std::sync::{Arc, Mutex, PoisonError};

use craft_window::native::{CaptionEvent, Edge, Hits, NativeWindow, Zone};
use craft_window::policy::{self, Backend, CaptionFamily, Captions, TitleBarPref};
use craft_window::{Button as Caption, Layout as CaptionLayout, Prefix};
use eframe::egui::{
    self, Align, Color32, Id, LayerId, Layout, Order, PointerButton, Pos2, Rect, Response, Role,
    Sense, Stroke, StrokeKind, Ui, UiBuilder, Vec2, ViewportCommand, WidgetInfo,
};

use super::i18n::tr;
use super::theme::{Palette, palette};

pub use craft_window::policy::Frame as WindowFrame;

/// Width of one window button, as Windows' own.
const CAPTION_WIDTH: f32 = 46.0;
/// Side of the box a window button's sign is drawn in.
const GLYPH: f32 = 10.0;
/// How far from a window edge a press resizes the window.
const EDGE: f32 = 6.0;
/// How far from a window corner a press resizes in both directions.
const CORNER: f32 = 12.0;

/// The frame for the setting "Use system title bar", as `craft-window`
/// decides it on this PC.
pub fn decide(system_title_bar: bool) -> WindowFrame {
    let pref = if system_title_bar {
        TitleBarPref::System
    } else {
        TitleBarPref::Integrated
    };
    policy::decide_for(Prefix::new("CLEANCRAFT"), Backend::from_env(), pref).frame
}

/// The frame of an app-drawn title bar on Windows: what [`decide`] gives
/// there without the setting. For page renders and tests, which must not
/// depend on the environment.
pub fn own_frame() -> WindowFrame {
    WindowFrame::Integrated(Captions {
        family: CaptionFamily::Windows,
        layout: CaptionLayout::default(),
    })
}

/// The program's mark for the bar, drawn by `examples/make_icon.rs`: the
/// 32 px drawing, whose flat shapes are made for this size.
const MARK_PNG: &[u8] = include_bytes!(
    "../../assets/app-icon/hicolor/32x32/apps/io.github.simplest-circuits.cleancraft.png"
);

/// The program's mark as a picture egui can draw.
pub fn icon_texture(ctx: &egui::Context) -> Option<egui::TextureHandle> {
    let icon = eframe::icon_data::from_png_bytes(MARK_PNG).ok()?;
    let size = [icon.width as usize, icon.height as usize];
    let image = egui::ColorImage::from_rgba_unmultiplied(size, &icon.rgba);
    Some(ctx.load_texture("cleancraft-mark", image, egui::TextureOptions::LINEAR))
}

/// Puts the frame decision on the window that is about to open.
pub fn apply(builder: egui::ViewportBuilder, frame: &WindowFrame) -> egui::ViewportBuilder {
    policy::apply(builder, frame)
}

/// What the bar looked like in the last frame, for Windows' hit test.
#[derive(Debug, Clone, Default)]
struct Zones {
    /// False while Windows draws the frame, or in full screen.
    active: bool,
    pixels_per_point: f32,
    /// The window's inner size, in points.
    size: Vec2,
    bar_height: f32,
    maximized: bool,
    buttons: Vec<(Caption, Rect)>,
    /// Controls inside the bar: the pointer belongs to them.
    holes: Vec<Rect>,
    background: Option<[u8; 3]>,
}

impl Zones {
    fn edge_at(&self, at: Pos2) -> Option<Edge> {
        if self.maximized {
            return None;
        }
        let (w, h) = (self.size.x, self.size.y);
        let (left, right) = (at.x < EDGE, at.x >= w - EDGE);
        let (top, bottom) = (at.y < EDGE, at.y >= h - EDGE);
        let near_left = at.x < CORNER;
        let near_right = at.x >= w - CORNER;
        let near_top = at.y < CORNER;
        let near_bottom = at.y >= h - CORNER;
        let edge = if (top && near_left) || (left && near_top) {
            Edge::TopLeft
        } else if (top && near_right) || (right && near_top) {
            Edge::TopRight
        } else if (bottom && near_left) || (left && near_bottom) {
            Edge::BottomLeft
        } else if (bottom && near_right) || (right && near_bottom) {
            Edge::BottomRight
        } else if top {
            Edge::Top
        } else if bottom {
            Edge::Bottom
        } else if left {
            Edge::Left
        } else if right {
            Edge::Right
        } else {
            return None;
        };
        Some(edge)
    }

    /// What lies at `pixel` (physical pixels from the top left of the
    /// window's inner area).
    fn zone_at(&self, pixel: [f32; 2]) -> Option<Zone> {
        if !self.active || self.pixels_per_point <= 0.0 {
            return None;
        }
        let at = Pos2::new(
            pixel[0] / self.pixels_per_point,
            pixel[1] / self.pixels_per_point,
        );
        if at.x < 0.0 || at.y < 0.0 || at.x >= self.size.x || at.y >= self.size.y {
            return None;
        }
        if let Some(edge) = self.edge_at(at) {
            return Some(Zone::Edge(edge));
        }
        if let Some((button, _)) = self.buttons.iter().find(|(_, rect)| rect.contains(at)) {
            return Some(Zone::Button(*button));
        }
        if self.holes.iter().any(|rect| rect.contains(at)) {
            return None;
        }
        (at.y < self.bar_height).then_some(Zone::Move)
    }
}

/// What `craft-window`'s window procedure asks about the bar.
struct BarHits {
    zones: Mutex<Zones>,
    events: Mutex<Vec<CaptionEvent>>,
    ctx: egui::Context,
}

impl Hits for BarHits {
    fn zone_at(&self, pixel: [f32; 2]) -> Option<Zone> {
        self.zones
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .zone_at(pixel)
    }

    fn caption(&self, event: CaptionEvent) {
        self.events
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(event);
        self.ctx.request_repaint();
    }

    fn background(&self) -> Option<[u8; 3]> {
        self.zones
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .background
    }
}

/// The window's frame and the bar at its top.
pub struct Chrome {
    frame: WindowFrame,
    hits: Arc<BarHits>,
    native: Option<NativeWindow>,
    /// True once Windows' hit test is answered from the bar.
    routed: bool,
    /// The pointer is over the maximize button (reported by Windows, which
    /// owns the pointer there).
    maximize_over: bool,
    /// The maximize button is held down.
    maximize_down: bool,
}

impl Chrome {
    /// The bar for a window opened with `frame`.
    pub fn new(ctx: &egui::Context, frame: WindowFrame) -> Chrome {
        Chrome {
            frame,
            hits: Arc::new(BarHits {
                zones: Mutex::new(Zones::default()),
                events: Mutex::new(Vec::new()),
                ctx: ctx.clone(),
            }),
            native: None,
            routed: false,
            maximize_over: false,
            maximize_down: false,
        }
    }

    /// Who draws the window's frame.
    pub fn frame(&self) -> &WindowFrame {
        &self.frame
    }

    /// True when the bar is the title bar: it shows the window buttons and
    /// moves the window.
    pub fn own_frame(&self) -> bool {
        matches!(self.frame, WindowFrame::Integrated(_))
    }

    fn captions(&self) -> (Vec<Caption>, Vec<Caption>) {
        match &self.frame {
            WindowFrame::Integrated(captions) => {
                (captions.layout.left.clone(), captions.layout.right.clone())
            }
            _ => (Vec::new(), Vec::new()),
        }
    }

    /// Follows the setting "Use system title bar" while the window is open.
    pub fn follow_setting(&mut self, ctx: &egui::Context, system_title_bar: bool) {
        let wanted = decide(system_title_bar);
        if wanted == self.frame {
            return;
        }
        if let Some(commands) = policy::reframe(&self.frame, &wanted) {
            for command in commands {
                ctx.send_viewport_cmd(command);
            }
            self.frame = wanted;
            self.maximize_over = false;
            self.maximize_down = false;
            ctx.request_repaint();
        }
    }

    /// Ties the bar to the window of Windows: its hit test is answered from
    /// the bar, and the window stays without Windows' own caption. Call
    /// every frame with the frame eframe hands to the app.
    pub fn attach(&mut self, frame: &eframe::Frame, ctx: &egui::Context) {
        if !self.own_frame() {
            return;
        }
        if self.native.is_none() {
            self.native = NativeWindow::of_handle(frame);
            if let Some(native) = &self.native {
                // The window is drawn through Direct3D or Vulkan, so it can
                // keep the caption style Windows animates it with.
                craft_window::native::set_draws_through_opengl(Some(false));
                self.routed = native.route_hits(self.hits.clone());
            }
        }
        if let Some(native) = &self.native {
            let fullscreen = ctx.input(|input| input.viewport().fullscreen.unwrap_or(false));
            if native.keep_borderless(fullscreen) {
                ctx.request_repaint();
            }
        }
    }

    fn toggle_maximized(ctx: &egui::Context) {
        let maximized = ctx.input(|input| input.viewport().maximized.unwrap_or(false));
        ctx.send_viewport_cmd(ViewportCommand::Maximized(!maximized));
    }

    /// What Windows reported about the maximize button and the bar since
    /// the last frame.
    fn take_events(&mut self, ctx: &egui::Context) {
        let events = std::mem::take(
            &mut *self
                .hits
                .events
                .lock()
                .unwrap_or_else(PoisonError::into_inner),
        );
        for event in events {
            match event {
                CaptionEvent::Hover(Caption::Maximize) => self.maximize_over = true,
                CaptionEvent::Leave => {
                    self.maximize_over = false;
                    self.maximize_down = false;
                }
                CaptionEvent::Press(Caption::Maximize) => self.maximize_down = true,
                CaptionEvent::Release(Caption::Maximize) => {
                    if std::mem::take(&mut self.maximize_down) {
                        Chrome::toggle_maximized(ctx);
                    }
                }
                CaptionEvent::Cancel => self.maximize_down = false,
                // A double click on the bar: maximize or restore, as on
                // every title bar of Windows.
                CaptionEvent::BandDouble(_) => Chrome::toggle_maximized(ctx),
                _ => {}
            }
        }
    }

    /// Draws the bar into `ui` (the whole top panel). `content` draws what
    /// the bar shows between its ends and returns the areas of the controls
    /// it placed, which keep the pointer for themselves.
    pub fn show(&mut self, ui: &mut Ui, content: impl FnOnce(&mut Ui) -> Vec<Rect>) {
        let ctx = ui.ctx().clone();
        let p = palette(ui);
        let rect = ui.max_rect();
        let own = self.own_frame();
        self.take_events(&ctx);
        let (maximized, fullscreen) = ctx.input(|input| {
            let viewport = input.viewport();
            (
                viewport.maximized.unwrap_or(false),
                viewport.fullscreen.unwrap_or(false),
            )
        });

        let (left, right) = self.captions();
        let mut slots: Vec<(Caption, Rect)> = Vec::new();
        let mut x = rect.left();
        for caption in &left {
            let slot = Rect::from_min_max(
                Pos2::new(x, rect.top()),
                Pos2::new(x + CAPTION_WIDTH, rect.bottom()),
            );
            slots.push((*caption, slot));
            x += CAPTION_WIDTH;
        }
        let left_end = x;
        let mut x = rect.right() - CAPTION_WIDTH * right.len() as f32;
        let right_start = x;
        for caption in &right {
            let slot = Rect::from_min_max(
                Pos2::new(x, rect.top()),
                Pos2::new(x + CAPTION_WIDTH, rect.bottom()),
            );
            slots.push((*caption, slot));
            x += CAPTION_WIDTH;
        }

        if own {
            // Reached only where Windows' hit test is not answered from the
            // bar: there Windows moves the window itself.
            let band = ui.interact(
                rect,
                Id::unique("cleancraft-title-band"),
                Sense::CLICK | Sense::DRAG,
            );
            if band.double_clicked() {
                Chrome::toggle_maximized(&ctx);
            } else if band.drag_started_by(PointerButton::Primary) {
                ctx.send_viewport_cmd(ViewportCommand::StartDrag);
            }
        }

        let inner = Rect::from_min_max(
            Pos2::new(left_end, rect.top()),
            Pos2::new(right_start, rect.bottom()),
        );
        let mut child = ui.new_child(
            UiBuilder::new()
                .max_rect(inner)
                .layout(Layout::left_to_right(Align::Center)),
        );
        child.shrink_clip_rect(inner);
        let holes = content(&mut child);

        for (caption, slot) in &slots {
            self.caption_button(ui, &p, *caption, *slot, maximized);
        }
        ui.painter().hline(
            rect.x_range(),
            rect.bottom() - p.line / 2.0,
            Stroke::new(p.line, p.divider),
        );

        let mut zones = self
            .hits
            .zones
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        *zones = Zones {
            active: own && !fullscreen,
            pixels_per_point: ctx.pixels_per_point(),
            size: ctx.content_rect().size(),
            bar_height: rect.bottom(),
            maximized,
            buttons: slots,
            holes,
            background: Some([p.background.r(), p.background.g(), p.background.b()]),
        };
    }

    fn caption_button(
        &mut self,
        ui: &mut Ui,
        p: &Palette,
        caption: Caption,
        slot: Rect,
        maximized: bool,
    ) -> Response {
        let (id, name) = match caption {
            Caption::Minimize => ("cleancraft-caption-minimize", tr("Minimize")),
            Caption::Maximize if maximized => ("cleancraft-caption-maximize", tr("Restore down")),
            Caption::Maximize => ("cleancraft-caption-maximize", tr("Maximize")),
            _ => ("cleancraft-caption-close", tr("Close window")),
        };
        // Clickable, but no Tab stop.
        let response = ui.interact(slot, Id::unique(id), Sense::CLICK);
        response.widget_info(|| WidgetInfo::labeled(Role::Button, true, &name));
        let ctx = ui.ctx();
        if response.clicked() {
            match caption {
                Caption::Minimize => ctx.send_viewport_cmd(ViewportCommand::Minimized(true)),
                Caption::Maximize => Chrome::toggle_maximized(ctx),
                _ => ctx.send_viewport_cmd(ViewportCommand::Close),
            }
        }
        let is_maximize = caption == Caption::Maximize;
        let over = response.hovered() || (is_maximize && self.maximize_over);
        let down =
            response.is_pointer_button_down_on() || (is_maximize && self.maximize_down && over);
        let is_close = !matches!(caption, Caption::Minimize | Caption::Maximize);
        let (fill, ink) = match (is_close, over, down) {
            (true, _, true) => (p.close_hover.gamma_multiply(0.9), p.close_text),
            (true, true, false) => (p.close_hover, p.close_text),
            (false, _, true) => (p.pressed, p.on_hover),
            (false, true, false) => (p.hover, p.on_hover),
            _ => (Color32::TRANSPARENT, p.ink),
        };
        let painter = ui.painter();
        painter.rect_filled(slot, 0.0, fill);
        let pixel = 1.0 / ctx.pixels_per_point();
        // The sign sits on whole pixels, so that its lines are sharp.
        let snap = |v: f32| (v / pixel).round() * pixel;
        let c = Pos2::new(snap(slot.center().x), snap(slot.center().y));
        let half = GLYPH / 2.0;
        let line = Stroke::new(1.0, ink);
        match caption {
            Caption::Minimize => {
                painter.hline((c.x - half)..=(c.x + half), c.y + pixel / 2.0, line);
            }
            Caption::Maximize if maximized => {
                let front = Rect::from_min_max(
                    Pos2::new(c.x - half, c.y - half + 3.0),
                    Pos2::new(c.x + half - 3.0, c.y + half),
                );
                painter.rect_stroke(front, 0.0, line, StrokeKind::Inside);
                painter.line(
                    vec![
                        Pos2::new(c.x - half + 3.0, c.y - half + 3.0),
                        Pos2::new(c.x - half + 3.0, c.y - half + 0.5),
                        Pos2::new(c.x + half - 0.5, c.y - half + 0.5),
                        Pos2::new(c.x + half - 0.5, c.y + half - 3.0),
                        Pos2::new(c.x + half - 3.0, c.y + half - 3.0),
                    ],
                    line,
                );
            }
            Caption::Maximize => {
                let square = Rect::from_center_size(c, Vec2::splat(GLYPH));
                painter.rect_stroke(square, 0.0, line, StrokeKind::Inside);
            }
            _ => {
                painter.line_segment(
                    [
                        Pos2::new(c.x - half, c.y - half),
                        Pos2::new(c.x + half, c.y + half),
                    ],
                    line,
                );
                painter.line_segment(
                    [
                        Pos2::new(c.x - half, c.y + half),
                        Pos2::new(c.x + half, c.y - half),
                    ],
                    line,
                );
            }
        }
        if is_maximize {
            response
        } else {
            response.on_hover_text(name)
        }
    }

    /// Draws the line around a window that has no frame of Windows'.
    pub fn window_edge(&self, ctx: &egui::Context) {
        if !self.own_frame() {
            return;
        }
        let (maximized, fullscreen) = ctx.input(|input| {
            let viewport = input.viewport();
            (
                viewport.maximized.unwrap_or(false),
                viewport.fullscreen.unwrap_or(false),
            )
        });
        if maximized || fullscreen {
            return;
        }
        let p = super::theme::palette_of(ctx);
        let layer = LayerId::new(Order::Foreground, Id::unique("cleancraft-window-edge"));
        ctx.layer_painter(layer).rect_stroke(
            ctx.content_rect(),
            0.0,
            Stroke::new(1.0, p.frame),
            StrokeKind::Inside,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn zones() -> Zones {
        Zones {
            active: true,
            pixels_per_point: 2.0,
            size: Vec2::new(1000.0, 600.0),
            bar_height: 38.0,
            maximized: false,
            buttons: vec![
                (
                    Caption::Minimize,
                    Rect::from_min_max(Pos2::new(862.0, 0.0), Pos2::new(908.0, 38.0)),
                ),
                (
                    Caption::Maximize,
                    Rect::from_min_max(Pos2::new(908.0, 0.0), Pos2::new(954.0, 38.0)),
                ),
                (
                    Caption::Close,
                    Rect::from_min_max(Pos2::new(954.0, 0.0), Pos2::new(1000.0, 38.0)),
                ),
            ],
            holes: vec![Rect::from_min_max(
                Pos2::new(600.0, 8.0),
                Pos2::new(800.0, 30.0),
            )],
            background: None,
        }
    }

    /// The bar moves the window, its buttons are buttons, controls in it
    /// keep the pointer, and the page below is left to the page. Positions
    /// are physical pixels: twice the points here.
    #[test]
    fn the_bar_answers_the_hit_test() {
        let z = zones();
        assert_eq!(z.zone_at([400.0, 40.0]), Some(Zone::Move));
        assert_eq!(z.zone_at([1400.0, 40.0]), None, "a control in the bar");
        assert_eq!(
            z.zone_at([1860.0, 40.0]),
            Some(Zone::Button(Caption::Maximize))
        );
        assert_eq!(
            z.zone_at([1760.0, 40.0]),
            Some(Zone::Button(Caption::Minimize))
        );
        assert_eq!(
            z.zone_at([1960.0, 40.0]),
            Some(Zone::Button(Caption::Close))
        );
        assert_eq!(z.zone_at([400.0, 400.0]), None, "the page");
        assert_eq!(z.zone_at([-4.0, 40.0]), None);
    }

    /// The edges and corners resize, also over the bar and its buttons;
    /// a maximized window has none.
    #[test]
    fn the_edges_resize_unless_maximized() {
        let mut z = zones();
        assert_eq!(z.zone_at([400.0, 4.0]), Some(Zone::Edge(Edge::Top)));
        assert_eq!(z.zone_at([4.0, 600.0]), Some(Zone::Edge(Edge::Left)));
        assert_eq!(z.zone_at([1996.0, 600.0]), Some(Zone::Edge(Edge::Right)));
        assert_eq!(z.zone_at([900.0, 1196.0]), Some(Zone::Edge(Edge::Bottom)));
        assert_eq!(z.zone_at([4.0, 4.0]), Some(Zone::Edge(Edge::TopLeft)));
        assert_eq!(z.zone_at([1996.0, 16.0]), Some(Zone::Edge(Edge::TopRight)));
        assert_eq!(
            z.zone_at([16.0, 1196.0]),
            Some(Zone::Edge(Edge::BottomLeft))
        );
        assert_eq!(
            z.zone_at([1996.0, 1196.0]),
            Some(Zone::Edge(Edge::BottomRight))
        );
        z.maximized = true;
        assert_eq!(z.zone_at([400.0, 4.0]), Some(Zone::Move));
        assert_eq!(
            z.zone_at([1996.0, 4.0]),
            Some(Zone::Button(Caption::Close)),
            "the corner of a maximized window closes it"
        );
    }

    /// With Windows' own frame nothing is answered from the bar.
    #[test]
    fn nothing_is_answered_for_a_system_title_bar() {
        let mut z = zones();
        z.active = false;
        assert_eq!(z.zone_at([400.0, 40.0]), None);
        assert_eq!(z.zone_at([400.0, 4.0]), None);
    }

    /// The setting picks the frame; the app's own bar carries the three
    /// window buttons at the right.
    #[test]
    fn the_setting_picks_the_frame() {
        let WindowFrame::Integrated(captions) = own_frame() else {
            panic!("the app's own frame is an integrated one");
        };
        assert!(captions.layout.left.is_empty());
        assert_eq!(
            captions.layout.right,
            vec![Caption::Minimize, Caption::Maximize, Caption::Close]
        );
        // The override variables decide where they are set; without them
        // the setting does.
        let overridden = ["CLEANCRAFT_TITLEBAR", "CRAFT_TITLEBAR"]
            .iter()
            .any(|name| std::env::var_os(name).is_some());
        if !overridden {
            assert_eq!(decide(true), WindowFrame::Native);
            assert_eq!(decide(false), own_frame());
        }
    }
}
