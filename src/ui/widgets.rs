//! Small building blocks shared by the pages: buttons, check boxes, badges,
//! boxes, table cells, the progress strip and the confirmation dialog.
//!
//! Shapes, colours and sizes are the ones of the theme (`theme::Palette`,
//! read from ArtCraft's theme tokens): buttons take the theme's button
//! radius (a pill in the suite's default theme), with the main button
//! filled in the accent and the others outlined; check boxes are squares
//! that fill with the accent when ticked; cards and boxes take the surface
//! radius.

use eframe::egui::epaint::PathShape;
use eframe::egui::{
    self, Align, Color32, CornerRadius, FontId, Frame, Id, Label, Layout, Margin, Modal, Pos2,
    ProgressBar, Rect, Response, RichText, Role, Sense, Shadow, Stroke, StrokeKind, TextStyle, Ui,
    Vec2, Widget, WidgetInfo, WidgetText,
};

use super::i18n::{count, size, tr, trf};
use super::icons::{self, Icon};
use super::texts;
use super::theme::{self, Palette, palette};
use crate::engine::common::{Progress, Stage};

/// Height of one table row.
pub fn row_height(ui: &Ui) -> f32 {
    palette(ui).row_height
}

/// Semibold text in the body size: names, totals, what a line is about.
pub fn strong(text: impl Into<String>) -> RichText {
    RichText::new(text).family(theme::semibold())
}

/// The head of a page, the same on every page: the page's symbol on a tile
/// in the accent colour, the title, and one sentence under it.
pub fn page_title(ui: &mut Ui, icon: Icon, title: &str, lead: &str) {
    let weak = palette(ui).ink_weak;
    ui.horizontal_top(|ui| {
        icon_tile(ui, icon, 40.0, Tint::Accent);
        ui.add_space(4.0);
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 1.0;
            ui.heading(title);
            if !lead.is_empty() {
                ui.label(RichText::new(lead).color(weak));
            }
        });
    });
    ui.add_space(10.0);
}

/// The colour family of a symbol tile or of a share.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tint {
    /// The accent colour.
    Accent,
    /// One of the theme's eight category tints; the index wraps.
    Series(usize),
    /// Grey: something that is not available.
    Quiet,
    /// The colour of a status.
    Tone(Tone),
}

/// The colour of the symbol (also the colour of a share bar) and the soft
/// fill of the tile behind it.
pub fn tint_colours(ui: &Ui, tint: Tint) -> (Color32, Color32) {
    let p = palette(ui);
    match tint {
        Tint::Accent => (p.accent_on_soft, p.accent_soft),
        Tint::Series(index) => {
            let index = index % p.series.len();
            let ink = p.series.get(index).copied().unwrap_or(p.ink);
            let soft = p.series_soft.get(index).copied().unwrap_or(p.surface);
            (ink, soft)
        }
        Tint::Quiet => (p.ink_weak, p.background),
        Tint::Tone(tone) => {
            let (ink, soft, _) = tone_colours(ui, tone);
            (ink, soft)
        }
    }
}

/// Paints a symbol on a softly tinted, rounded tile that fills `rect`.
pub fn paint_icon_tile(ui: &Ui, rect: Rect, icon: Icon, tint: Tint) {
    let (ink, soft) = tint_colours(ui, tint);
    let p = palette(ui);
    let side = rect.width().min(rect.height());
    let radius = CornerRadius::same((side * 0.26).round().clamp(2.0, 14.0) as u8);
    ui.painter().rect_filled(rect, radius, soft);
    if p.high_contrast || tint == Tint::Quiet {
        ui.painter().rect_stroke(
            rect,
            radius,
            Stroke::new(p.line, p.control_edge),
            StrokeKind::Inside,
        );
    }
    icons::paint(ui, icon, rect.center(), (side * 0.56).round(), ink);
}

/// A symbol on a tile, `side` points wide, as an item of the layout. It is
/// decoration: the text beside it says what it stands for.
pub fn icon_tile(ui: &mut Ui, icon: Icon, side: f32, tint: Tint) -> Rect {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(side), Sense::hover());
    if ui.is_rect_visible(rect) {
        paint_icon_tile(ui, rect, icon, tint);
    }
    rect
}

/// A quiet bar that shows a share: `fraction` of `width` in `colour`.
pub fn share_bar(ui: &mut Ui, width: f32, fraction: f32, colour: Color32) -> Rect {
    let p = palette(ui);
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 6.0), Sense::hover());
    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        painter.rect_filled(rect, 3.0, p.divider);
        let fraction = fraction.clamp(0.0, 1.0);
        if fraction > 0.0 {
            let filled = (rect.width() * fraction).max(6.0).min(rect.width());
            let part = Rect::from_min_size(rect.min, Vec2::new(filled, rect.height()));
            painter.rect_filled(part, 3.0, colour);
        }
    }
    rect
}

/// The spans of a ring or bar for `shares`: every share that is not zero
/// gets at least `least` of the whole, so that it can be seen, and the
/// spans add up to one. Empty when nothing has a share.
pub fn spans(shares: &[f32], least: f32) -> Vec<f32> {
    let total: f32 = shares.iter().copied().filter(|share| *share > 0.0).sum();
    if total <= 0.0 {
        return Vec::new();
    }
    let raised: Vec<f32> = shares
        .iter()
        .map(|share| {
            if *share > 0.0 {
                (share / total).max(least)
            } else {
                0.0
            }
        })
        .collect();
    let sum: f32 = raised.iter().sum();
    raised.into_iter().map(|span| span / sum).collect()
}

/// A ring around `centre`: a quiet track and, clockwise from the top, one
/// arc per part (its share and its colour).
pub fn ring(ui: &Ui, centre: Pos2, radius: f32, width: f32, parts: &[(f32, Color32)]) {
    let p = palette(ui);
    let painter = ui.painter();
    let arc = |start: f32, end: f32| -> Vec<Pos2> {
        let steps = (((end - start) * radius / 3.0).ceil() as usize).max(2);
        (0..=steps)
            .map(|step| {
                let angle = start + (end - start) * step as f32 / steps as f32;
                centre + radius * Vec2::new(angle.cos(), angle.sin())
            })
            .collect()
    };
    // The track, a little narrower than the arcs that lie on it.
    let mut track = arc(0.0, std::f32::consts::TAU);
    track.pop();
    painter.add(PathShape::closed_line(
        track,
        Stroke::new((width - 3.0).max(1.0), p.divider),
    ));
    let shares: Vec<f32> = parts.iter().map(|(share, _)| *share).collect();
    let spans = spans(&shares, 0.02);
    let several = spans.iter().filter(|span| **span > 0.0).count() > 1;
    // The space between two arcs, as an angle.
    let gap = if several { 2.5 / radius } else { 0.0 };
    let mut from = -std::f32::consts::FRAC_PI_2;
    for (span, (_, colour)) in spans.iter().zip(parts) {
        if *span <= 0.0 {
            continue;
        }
        let sweep = span * std::f32::consts::TAU;
        let (start, end) = (from + gap / 2.0, from + sweep - gap / 2.0);
        from += sweep;
        if end <= start {
            continue;
        }
        if !several && span >= &0.999 {
            // One part that is all of it: a closed ring without a seam.
            let mut whole = arc(0.0, std::f32::consts::TAU);
            whole.pop();
            painter.add(PathShape::closed_line(whole, Stroke::new(width, *colour)));
        } else {
            painter.add(PathShape::line(
                arc(start, end),
                Stroke::new(width, *colour),
            ));
        }
    }
}

/// A bar of `width` in parts, one per share, in the parts' colours.
/// Returns where each part was drawn (none for an empty share), so that the
/// caller can say under the pointer what a part stands for.
pub fn segment_bar(
    ui: &mut Ui,
    width: f32,
    height: f32,
    parts: &[(f32, Color32)],
) -> Vec<Option<Rect>> {
    let p = palette(ui);
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, height), Sense::hover());
    let mut drawn = vec![None; parts.len()];
    if !ui.is_rect_visible(rect) {
        return drawn;
    }
    let painter = ui.painter();
    let radius = height / 2.0;
    painter.rect_filled(rect, radius, p.divider);
    let shares: Vec<f32> = parts.iter().map(|(share, _)| *share).collect();
    let spans = spans(&shares, 0.015);
    let last = spans.iter().rposition(|span| *span > 0.0);
    let first = spans.iter().position(|span| *span > 0.0);
    let mut left = rect.left();
    for (index, (span, (_, colour))) in spans.iter().zip(parts).enumerate() {
        if *span <= 0.0 {
            continue;
        }
        let right = if Some(index) == last {
            rect.right()
        } else {
            left + rect.width() * span
        };
        let part = Rect::from_min_max(
            Pos2::new(left, rect.top()),
            Pos2::new(
                (right - 2.0).max(left + 1.0).min(rect.right()),
                rect.bottom(),
            ),
        );
        let part = if Some(index) == last {
            Rect::from_min_max(part.min, Pos2::new(rect.right(), rect.bottom()))
        } else {
            part
        };
        let r = radius.round().clamp(0.0, 255.0) as u8;
        let corners = CornerRadius {
            nw: if Some(index) == first { r } else { 1 },
            sw: if Some(index) == first { r } else { 1 },
            ne: if Some(index) == last { r } else { 1 },
            se: if Some(index) == last { r } else { 1 },
        };
        painter.rect_filled(part, corners, *colour);
        if let Some(slot) = drawn.get_mut(index) {
            *slot = Some(part);
        }
        left = right;
    }
    drawn
}

/// How far something that settles into place has come, from 0 to 1, eased
/// out over `seconds` from the first frame `key` was seen. Always 1 while
/// nothing may move (Windows' "Animation effects" off). It only changes
/// what is painted: every control works from the first frame.
pub fn settle(ui: &Ui, key: impl std::hash::Hash + std::fmt::Debug, seconds: f32) -> f32 {
    if !palette(ui).motion || seconds <= 0.0 {
        return 1.0;
    }
    let id = Id::unique(("cleancraft-settle", key));
    let now = ui.input(|input| input.time);
    let start: f64 = ui.data_mut(|data| *data.get_temp_mut_or(id, now));
    let t = ((now - start) / f64::from(seconds)).clamp(0.0, 1.0) as f32;
    if t < 1.0 {
        ui.ctx().request_repaint();
    }
    1.0 - (1.0 - t).powi(3)
}

/// The mark of something that is being worked on: a turning spinner, or a
/// still symbol while nothing may move.
pub fn busy_mark(ui: &mut Ui, side: f32) {
    let p = palette(ui);
    if p.motion {
        ui.add(egui::Spinner::new().size(side).color(p.accent_ink));
    } else {
        icons::show(ui, Icon::Timer, side, p.accent_ink);
    }
}

/// A heading inside a page.
pub fn section(ui: &mut Ui, text: &str) {
    ui.add_space(8.0);
    ui.label(RichText::new(text).text_style(theme::title_style()));
}

/// A heading inside a page with the symbol of what follows.
pub fn section_with(ui: &mut Ui, icon: Icon, text: &str) {
    let weak = palette(ui).ink_weak;
    ui.add_space(10.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        icons::show(ui, icon, 16.0, weak);
        ui.label(RichText::new(text).text_style(theme::title_style()));
    });
}

/// A heading inside a page for a group that has a symbol tile of its own
/// tint, so that groups can be told apart at a glance. `count` stands in a
/// quiet badge after the name.
pub fn section_tile(ui: &mut Ui, icon: Icon, tint: Tint, text: &str, count: Option<&str>) {
    ui.add_space(10.0);
    ui.horizontal(|ui| {
        icon_tile(ui, icon, 24.0, tint);
        ui.label(RichText::new(text).text_style(theme::title_style()));
        if let Some(count) = count {
            badge(ui, Tone::Neutral, count);
        }
    });
}

/// The room a check box takes in a row, for rows that have none, so that
/// their symbols stand in line with the others.
pub fn check_room(ui: &mut Ui) {
    let p = palette(ui);
    let side = (p.check_size - 2.0).max(12.0);
    ui.allocate_exact_size(Vec2::new(side, side), Sense::hover());
}

/// Secondary text.
pub fn weak(ui: &mut Ui, text: impl Into<String>) -> Response {
    let colour = palette(ui).ink_weak;
    ui.label(RichText::new(text).color(colour))
}

/// How a button is drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ButtonKind {
    /// The main action: filled with the accent colour.
    Primary,
    /// An ordinary action: outlined.
    Plain,
    /// An action that deletes for good: tinted and outlined in the danger
    /// colour.
    Danger,
    /// An ordinary action that is in effect ("Selected"): filled like a
    /// selected entry.
    Chosen,
}

/// The parts of a button that differ between its sizes.
#[derive(Debug, Clone, Copy)]
struct ButtonShape {
    height: f32,
    min_width: f32,
    pad: f32,
    text: f32,
    semibold: bool,
    /// A symbol before the text.
    icon: Option<Icon>,
}

/// The focus ring: a line in the focus colour just outside `rect`.
pub fn focus_ring(ui: &Ui, rect: egui::Rect, radius: CornerRadius) {
    let p = palette(ui);
    let grow = p.focus_width + 1.0;
    let radius = CornerRadius {
        nw: radius.nw.saturating_add(grow as u8),
        ne: radius.ne.saturating_add(grow as u8),
        sw: radius.sw.saturating_add(grow as u8),
        se: radius.se.saturating_add(grow as u8),
    };
    ui.painter().rect_stroke(
        rect.expand(grow),
        radius,
        Stroke::new(p.focus_width, p.focus),
        StrokeKind::Inside,
    );
}

fn pill(p: &Palette, height: f32) -> CornerRadius {
    let half = (height / 2.0).floor().clamp(0.0, 255.0) as u8;
    CornerRadius::same(p.radius_button.min(half))
}

fn draw_button(
    ui: &mut Ui,
    enabled: bool,
    text: &str,
    kind: ButtonKind,
    shape: ButtonShape,
) -> Response {
    let p = palette(ui);
    let enabled = enabled && ui.is_enabled();
    let family = if shape.semibold {
        theme::semibold()
    } else {
        egui::FontFamily::Proportional
    };
    let galley = ui
        .painter()
        // Laid out without a colour of its own: the state decides it below.
        .layout_no_wrap(
            text.to_owned(),
            FontId::new(shape.text, family),
            Color32::PLACEHOLDER,
        );
    let mark = shape.icon.map(|_| (shape.text + 4.0).round());
    let content = galley.size().x + mark.map_or(0.0, |side| side + 6.0);
    let width = (content + 2.0 * shape.pad).max(shape.min_width);
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, shape.height), sense);
    response.widget_info(|| WidgetInfo::labeled(Role::Button, enabled, text));
    if !ui.is_rect_visible(rect) {
        return response;
    }
    let down = enabled && response.is_pointer_button_down_on();
    let over = enabled && response.hovered();
    let clear = Color32::TRANSPARENT;
    let (fill, edge, ink) = match kind {
        ButtonKind::Primary if !enabled => (p.accent_disabled, clear, p.on_accent),
        ButtonKind::Primary if down => (p.accent_pressed, clear, p.on_accent),
        ButtonKind::Primary if over => (p.accent_hover, clear, p.on_accent),
        ButtonKind::Primary => (p.accent, clear, p.on_accent),
        ButtonKind::Danger if !enabled => (clear, p.control_edge, p.ink_disabled),
        ButtonKind::Danger if down || over => (p.danger_soft, p.danger, p.danger),
        ButtonKind::Danger => (p.danger_soft, p.danger_border, p.danger),
        ButtonKind::Chosen => (p.selected, p.selected, p.on_selected),
        ButtonKind::Plain if !enabled => (clear, p.control_edge, p.ink_disabled),
        ButtonKind::Plain if down => (p.pressed, p.button_edge, p.on_hover),
        ButtonKind::Plain if over => (p.hover, p.button_edge, p.on_hover),
        ButtonKind::Plain => (clear, p.button_edge, p.ink),
    };
    let radius = pill(&p, shape.height);
    let painter = ui.painter();
    painter.rect_filled(rect, radius, fill);
    if edge != clear {
        let width = if kind == ButtonKind::Danger && (down || over) {
            p.line + 0.5
        } else {
            p.line
        };
        painter.rect_stroke(rect, radius, Stroke::new(width, edge), StrokeKind::Inside);
    }
    let mut left = rect.center().x - content / 2.0;
    if let (Some(icon), Some(side)) = (shape.icon, mark) {
        let centre = Pos2::new(left + side / 2.0, rect.center().y);
        icons::paint(ui, icon, centre, side, ink);
        left += side + 6.0;
    }
    let at = Pos2::new(left, rect.center().y - galley.size().y / 2.0);
    painter.galley(at, galley, ink);
    if response.has_focus() {
        focus_ring(ui, rect, radius);
    }
    response
}

fn regular_shape(p: &Palette) -> ButtonShape {
    ButtonShape {
        height: p.control_height,
        min_width: p.control_height * 2.0,
        pad: p.pad_regular + 4.0,
        text: p.label,
        semibold: false,
        icon: None,
    }
}

/// The main action of a page: filled with the accent colour.
pub fn primary_button(ui: &mut Ui, enabled: bool, text: &str) -> Response {
    let shape = regular_shape(&palette(ui));
    draw_button(ui, enabled, text, ButtonKind::Primary, shape)
}

/// [`primary_button`] with a symbol before its text.
pub fn primary_button_with(ui: &mut Ui, enabled: bool, icon: Icon, text: &str) -> Response {
    let shape = ButtonShape {
        icon: Some(icon),
        ..regular_shape(&palette(ui))
    };
    draw_button(ui, enabled, text, ButtonKind::Primary, shape)
}

/// The one large button of a start page.
pub fn hero_button(ui: &mut Ui, enabled: bool, icon: Icon, text: &str) -> Response {
    let p = palette(ui);
    let shape = ButtonShape {
        height: (p.control_height * 1.4).round(),
        min_width: 200.0,
        pad: 26.0,
        text: p.title + 1.0,
        semibold: true,
        icon: Some(icon),
    };
    draw_button(ui, enabled, text, ButtonKind::Primary, shape)
}

/// An action that deletes for good: outlined in the danger colour.
pub fn danger_button(ui: &mut Ui, enabled: bool, text: &str) -> Response {
    let shape = regular_shape(&palette(ui));
    draw_button(ui, enabled, text, ButtonKind::Danger, shape)
}

/// An ordinary button.
pub fn button(ui: &mut Ui, enabled: bool, text: &str) -> Response {
    let shape = regular_shape(&palette(ui));
    draw_button(ui, enabled, text, ButtonKind::Plain, shape)
}

/// [`button`] with a symbol before its text.
pub fn button_with(ui: &mut Ui, enabled: bool, icon: Icon, text: &str) -> Response {
    let shape = ButtonShape {
        icon: Some(icon),
        ..regular_shape(&palette(ui))
    };
    draw_button(ui, enabled, text, ButtonKind::Plain, shape)
}

/// A button of a dialog's button row: at least as wide as the theme makes
/// dialog buttons.
pub fn dialog_button(ui: &mut Ui, enabled: bool, text: &str, kind: ButtonKind) -> Response {
    let p = palette(ui);
    let shape = ButtonShape {
        min_width: p.dialog_button,
        ..regular_shape(&p)
    };
    draw_button(ui, enabled, text, kind, shape)
}

fn small_shape(p: &Palette) -> ButtonShape {
    ButtonShape {
        height: p.control_small,
        min_width: p.control_small * 2.0,
        pad: p.pad_regular,
        text: p.label - 0.5,
        semibold: false,
        icon: None,
    }
}

/// A small button inside a row.
pub fn small_button(ui: &mut Ui, enabled: bool, text: &str) -> Response {
    let shape = small_shape(&palette(ui));
    draw_button(ui, enabled, text, ButtonKind::Plain, shape)
}

/// A small round button that shows only a symbol. `name` is what a screen
/// reader says for it and `hint` what the pointer shows over it.
pub fn icon_button(ui: &mut Ui, enabled: bool, icon: Icon, name: &str, hint: &str) -> Response {
    let p = palette(ui);
    let enabled = enabled && ui.is_enabled();
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(p.control_small), sense);
    response.widget_info(|| WidgetInfo::labeled(Role::Button, enabled, name));
    if ui.is_rect_visible(rect) {
        let down = enabled && response.is_pointer_button_down_on();
        let over = enabled && response.hovered();
        let (fill, ink) = if !enabled {
            (Color32::TRANSPARENT, p.ink_disabled)
        } else if down {
            (p.pressed, p.on_hover)
        } else if over {
            (p.hover, p.on_hover)
        } else {
            (Color32::TRANSPARENT, p.ink_weak)
        };
        let radius = pill(&p, rect.height());
        ui.painter().rect_filled(rect, radius, fill);
        icons::paint(ui, icon, rect.center(), 16.0, ink);
        if response.has_focus() {
            focus_ring(ui, rect, radius);
        }
    }
    response.on_hover_text(hint)
}

/// The room of an [`icon_button`], for rows that have none.
pub fn icon_button_room(ui: &mut Ui) {
    let side = palette(ui).control_small;
    ui.allocate_exact_size(Vec2::splat(side), Sense::hover());
}

/// A small button that shows a choice: filled while `chosen`.
pub fn choice_button(ui: &mut Ui, chosen: bool, text: &str) -> Response {
    let shape = small_shape(&palette(ui));
    let kind = if chosen {
        ButtonKind::Chosen
    } else {
        ButtonKind::Plain
    };
    draw_button(ui, true, text, kind, shape)
}

/// A check box: a square that fills with the accent colour when ticked,
/// with its text beside it. Space or Enter ticks it from the keyboard.
pub struct Check<'a> {
    on: &'a mut bool,
    text: WidgetText,
    tile: Option<(Icon, Tint)>,
}

/// The side of the symbol tile of a row.
pub const ROW_TILE: f32 = 28.0;

impl<'a> Check<'a> {
    /// A check box with its text to the right.
    pub fn new(on: &'a mut bool, text: impl Into<WidgetText>) -> Check<'a> {
        Check {
            on,
            text: text.into(),
            tile: None,
        }
    }

    /// A check box, a symbol tile and the text, as one control: a click
    /// anywhere on it ticks the box.
    pub fn with_tile(
        on: &'a mut bool,
        icon: Icon,
        tint: Tint,
        text: impl Into<WidgetText>,
    ) -> Check<'a> {
        Check {
            on,
            text: text.into(),
            tile: Some((icon, tint)),
        }
    }

    /// A check box alone, for a table cell; give it an accessible name.
    pub fn without_text(on: &'a mut bool) -> Check<'a> {
        Check {
            on,
            text: WidgetText::default(),
            tile: None,
        }
    }
}

impl Widget for Check<'_> {
    fn ui(self, ui: &mut Ui) -> Response {
        let Check { on, text, tile } = self;
        let p = palette(ui);
        let enabled = ui.is_enabled();
        let side = (p.check_size - 2.0).max(12.0);
        let gap = p.gap;
        let has_text = !text.is_empty();
        let tile_room = tile.map_or(0.0, |_| ROW_TILE + gap);
        let galley = has_text.then(|| {
            let room = (ui.available_width() - side - gap - tile_room).max(40.0);
            text.into_galley(ui, None, room, TextStyle::Body)
        });
        let text_size = galley.as_ref().map_or(Vec2::ZERO, |g| g.size());
        let width = if has_text {
            side + gap + tile_room + text_size.x
        } else {
            side
        };
        let height = text_size
            .y
            .max(side)
            .max(p.control_small)
            .max(tile.map_or(0.0, |_| ROW_TILE));
        let (rect, mut response) = ui.allocate_exact_size(Vec2::new(width, height), Sense::click());
        if response.clicked() {
            *on = !*on;
            response.mark_changed();
        }
        let ticked = *on;
        let name = galley.as_ref().map(|g| g.text().to_owned());
        response.widget_info(|| {
            WidgetInfo::selected(
                Role::CheckBox,
                enabled,
                ticked,
                name.as_deref().unwrap_or(""),
            )
        });
        if !ui.is_rect_visible(rect) {
            return response;
        }
        let top = if text_size.y > side + 8.0 {
            // Wrapped text: the box sits beside the first line.
            rect.top() + 2.0
        } else {
            rect.center().y - side / 2.0
        };
        let mark = egui::Rect::from_min_size(egui::pos2(rect.left(), top), Vec2::splat(side));
        let radius = CornerRadius::same(p.radius_small);
        let over = enabled && response.hovered();
        let (fill, edge, tick) = match (enabled, ticked) {
            (true, true) => (p.accent_mark, p.accent_mark, p.on_accent_mark),
            (true, false) if over => (p.surface, p.button_edge, p.on_accent_mark),
            (true, false) => (p.surface, p.control_edge, p.on_accent_mark),
            (false, true) => (p.ink_disabled, p.ink_disabled, p.background),
            (false, false) => (p.background, p.control_edge, p.background),
        };
        let painter = ui.painter();
        painter.rect_filled(mark, radius, fill);
        painter.rect_stroke(mark, radius, Stroke::new(p.line, edge), StrokeKind::Inside);
        if ticked {
            let at = |x: f32, y: f32| mark.min + Vec2::new(x * side, y * side);
            painter.line(
                vec![at(0.24, 0.53), at(0.43, 0.71), at(0.77, 0.31)],
                Stroke::new(1.8, tick),
            );
        }
        if let Some((icon, tint)) = tile {
            let place = Rect::from_min_size(
                Pos2::new(rect.left() + side + gap, rect.center().y - ROW_TILE / 2.0),
                Vec2::splat(ROW_TILE),
            );
            paint_icon_tile(ui, place, icon, tint);
        }
        if let Some(galley) = galley {
            let ink = if enabled { p.ink } else { p.ink_disabled };
            let y = if text_size.y > side + 8.0 {
                rect.top()
            } else {
                rect.center().y - text_size.y / 2.0
            };
            painter.galley(
                egui::pos2(rect.left() + side + gap + tile_room, y),
                galley,
                ink,
            );
        }
        if response.has_focus() {
            focus_ring(ui, mark, radius);
        }
        response
    }
}

/// The kinds of coloured badges and boxes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    /// "safe", success.
    Good,
    /// "review first", something to read before going on.
    Warn,
    /// Permanent deletion, errors.
    Danger,
    /// Plain information.
    Info,
    /// No colour.
    Neutral,
}

/// Text colour, fill and frame of a tone.
fn tone_colours(ui: &Ui, tone: Tone) -> (Color32, Color32, Color32) {
    let p = palette(ui);
    match tone {
        Tone::Good => (p.good, p.good_soft, p.good_border),
        Tone::Warn => (p.warn, p.warn_soft, p.warn_border),
        Tone::Danger => (p.danger, p.danger_soft, p.danger_border),
        Tone::Info => (p.info, p.info_soft, p.info_border),
        Tone::Neutral => (p.ink_weak, Color32::TRANSPARENT, p.control_edge),
    }
}

/// A short label in a pill, tinted in its tone ("safe", "review first").
pub fn badge(ui: &mut Ui, tone: Tone, text: &str) -> Response {
    badge_with(ui, tone, None, text)
}

/// A [`badge`] with a symbol before its words. The words carry the meaning;
/// the symbol and the colour only help to find it.
pub fn badge_with(ui: &mut Ui, tone: Tone, icon: Option<Icon>, text: &str) -> Response {
    let (ink, soft, edge) = tone_colours(ui, tone);
    let p = palette(ui);
    let font = FontId::new(p.caption, egui::FontFamily::Proportional);
    let galley = ui.painter().layout_no_wrap(text.to_owned(), font, ink);
    let mark = icon.map(|_| (p.caption + 1.5).round());
    let content = galley.size().x + mark.map_or(0.0, |side| side + 4.0);
    let size = Vec2::new(content + 16.0, galley.size().y + 4.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
    response.widget_info(|| WidgetInfo::labeled(Role::Label, true, text));
    if ui.is_rect_visible(rect) {
        let radius = pill(&p, size.y);
        let painter = ui.painter();
        painter.rect_filled(rect, radius, soft);
        painter.rect_stroke(rect, radius, Stroke::new(p.line, edge), StrokeKind::Inside);
        let mut left = rect.center().x - content / 2.0;
        if let (Some(icon), Some(side)) = (icon, mark) {
            icons::paint(
                ui,
                icon,
                Pos2::new(left + side / 2.0, rect.center().y),
                side,
                ink,
            );
            left += side + 4.0;
        }
        let at = Pos2::new(left, rect.center().y - galley.size().y / 2.0);
        painter.galley(at, galley, ink);
    }
    response
}

/// A button of the bar at the top: a symbol and words in the size of a
/// [`badge`], in the accent colour. It can be reached with the Tab key.
pub fn bar_button(ui: &mut Ui, enabled: bool, icon: Icon, text: &str) -> Response {
    let p = palette(ui);
    let enabled = enabled && ui.is_enabled();
    let font = FontId::new(p.caption, egui::FontFamily::Proportional);
    let (accent, soft, edge) = tone_colours(ui, Tone::Info);
    let ink = if enabled { accent } else { p.ink_disabled };
    let galley = ui.painter().layout_no_wrap(text.to_owned(), font, ink);
    let side = (p.caption + 1.5).round();
    let content = galley.size().x + side + 4.0;
    let size = Vec2::new(content + 20.0, galley.size().y + 8.0);
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(size, sense);
    response.widget_info(|| WidgetInfo::labeled(Role::Button, enabled, text));
    if ui.is_rect_visible(rect) {
        let down = enabled && response.is_pointer_button_down_on();
        let over = enabled && response.hovered();
        let (fill, ink) = if down {
            (p.pressed, p.on_hover)
        } else if over {
            (p.hover, p.on_hover)
        } else if enabled {
            (soft, ink)
        } else {
            (Color32::TRANSPARENT, ink)
        };
        let radius = pill(&p, size.y);
        let painter = ui.painter();
        painter.rect_filled(rect, radius, fill);
        let line = if enabled { edge } else { p.divider };
        painter.rect_stroke(rect, radius, Stroke::new(p.line, line), StrokeKind::Inside);
        let left = rect.center().x - content / 2.0;
        icons::paint(
            ui,
            icon,
            Pos2::new(left + side / 2.0, rect.center().y),
            side,
            ink,
        );
        let at = Pos2::new(left + side + 4.0, rect.center().y - galley.size().y / 2.0);
        painter.galley_with_override_text_color(at, galley, ink);
        if response.has_focus() {
            focus_ring(ui, rect, radius);
        }
    }
    response
}

/// A framed, tinted box with wrapped text: notices, warnings, limits.
pub fn note_box(ui: &mut Ui, tone: Tone, add: impl FnOnce(&mut Ui)) {
    let (ink, soft, edge) = tone_colours(ui, tone);
    let p = palette(ui);
    Frame::new()
        .fill(soft)
        .stroke(Stroke::new(p.line, edge))
        .corner_radius(CornerRadius::same(p.radius_surface))
        .inner_margin(Margin::symmetric(p.pad_regular as i8, 8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_top(|ui| {
                // The symbol of the tone beside the first line; the words
                // say what kind of note it is.
                let line = ui.text_style_height(&TextStyle::Body);
                let (mark, _) = ui.allocate_exact_size(Vec2::new(16.0, line), Sense::hover());
                icons::paint(ui, tone_icon(tone), mark.center(), 15.0, ink);
                ui.vertical(|ui| {
                    ui.set_width(ui.available_width());
                    add(ui);
                });
            });
        });
}

/// The symbol that goes with a tone.
pub fn tone_icon(tone: Tone) -> Icon {
    match tone {
        Tone::Good => Icon::CircleCheck,
        Tone::Warn => Icon::TriangleAlert,
        Tone::Danger => Icon::CircleAlert,
        Tone::Info | Tone::Neutral => Icon::Info,
    }
}

/// A status in a row: a small symbol and the words, both in the tone's
/// colour. The words carry the meaning.
pub fn status(ui: &mut Ui, tone: Tone, icon: Icon, text: impl Into<String>) -> Response {
    let (ink, _, _) = tone_colours(ui, tone);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        icons::show(ui, icon, 14.0, ink);
        ui.add(Label::new(RichText::new(text).color(ink)).truncate())
    })
    .inner
}

/// The symbol of a result: done, left alone, or failed.
pub fn outcome_icon(tone: Tone) -> Icon {
    match tone {
        Tone::Good => Icon::Check,
        Tone::Danger => Icon::CircleX,
        Tone::Warn => Icon::CircleMinus,
        Tone::Info | Tone::Neutral => Icon::Info,
    }
}

/// The card a page shows before its first scan: what the scan does and the
/// button that starts it. Returns true when the button was pressed.
pub fn scan_invitation(
    ui: &mut Ui,
    icon: Icon,
    title: &str,
    text: &str,
    enabled: bool,
    disabled_hint: &str,
) -> bool {
    let mut pressed = false;
    hero_card(ui, |ui| {
        ui.horizontal(|ui| {
            icon_tile(ui, icon, 52.0, Tint::Accent);
            ui.add_space(10.0);
            ui.vertical(|ui| {
                ui.label(RichText::new(title).text_style(theme::title_style()));
                if !text.is_empty() {
                    weak(ui, text);
                }
                ui.add_space(8.0);
                pressed = primary_button_with(ui, enabled, Icon::Search, &tr("Scan"))
                    .on_disabled_hover_text(disabled_hint)
                    .clicked();
            });
        });
    });
    pressed
}

/// The card at the top of a finished run: a mark, the title, the figures
/// of the run (the first one large) and whatever `add` puts under them.
pub fn result_card(
    ui: &mut Ui,
    tone: Tone,
    icon: Icon,
    title: &str,
    figures: &[(String, String)],
    add: impl FnOnce(&mut Ui),
) {
    let (ink, soft, _) = tone_colours(ui, tone);
    let p = palette(ui);
    hero_card(ui, |ui| {
        ui.horizontal(|ui| {
            let (disc, _) = ui.allocate_exact_size(Vec2::splat(64.0), Sense::hover());
            let fill = if tone == Tone::Neutral {
                p.control
            } else {
                soft
            };
            ui.painter().circle_filled(disc.center(), 29.0, fill);
            ui.painter()
                .circle_stroke(disc.center(), 29.0, Stroke::new(3.0, ink));
            icons::paint(ui, icon, disc.center(), 30.0, ink);
            ui.add_space(12.0);
            ui.vertical(|ui| {
                ui.label(RichText::new(title).text_style(theme::title_style()));
                ui.horizontal_wrapped(|ui| {
                    for (index, (label, value)) in figures.iter().enumerate() {
                        if index > 0 {
                            ui.add_space(14.0);
                        }
                        ui.label(RichText::new(label).color(p.ink_weak));
                        let value = RichText::new(value).family(theme::semibold());
                        ui.label(if index == 0 {
                            value.size(p.figure).color(p.accent_ink)
                        } else {
                            value
                        });
                    }
                });
                add(ui);
            });
        });
    });
}

/// A [`note_box`] with one paragraph.
pub fn note_text(ui: &mut Ui, tone: Tone, text: &str) {
    note_box(ui, tone, |ui| {
        ui.label(text);
    });
}

/// The soft shadow under a card: the theme's shadow colour, thinned. None
/// in high contrast, where the frame alone marks the card.
fn card_shadow(p: &Palette, depth: u8) -> Shadow {
    if p.high_contrast {
        return Shadow::NONE;
    }
    Shadow {
        offset: [0, depth.min(3) as i8],
        blur: depth * 4,
        spread: 0,
        color: p.shadow.gamma_multiply(if p.dark { 0.55 } else { 0.30 }),
    }
}

/// The card of a page's main matter: larger corners, more room and a
/// deeper shadow than [`card`].
pub fn hero_card<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    let p = palette(ui);
    Frame::new()
        .fill(p.surface)
        .stroke(Stroke::new(p.line, p.border))
        .corner_radius(CornerRadius::same(p.radius_window))
        .shadow(card_shadow(&p, 3))
        .inner_margin(Margin::symmetric(20, 18))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add(ui)
        })
        .inner
}

/// A card: the sunken surface of lists and fields, with a frame.
pub fn card<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    let p = palette(ui);
    Frame::new()
        .fill(p.surface)
        .stroke(Stroke::new(p.line, p.border))
        .corner_radius(CornerRadius::same(p.radius_surface))
        .shadow(card_shadow(&p, 1))
        .inner_margin(Margin::symmetric(p.pad_regular as i8, 10))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add(ui)
        })
        .inner
}

/// How wide a table column is.
#[derive(Debug, Clone, Copy)]
pub enum Col {
    /// A fixed number of points.
    Fixed(f32),
    /// A share of what the fixed columns leave.
    Flex(f32),
}

/// Works out column widths for the width `total`.
pub fn column_widths(total: f32, columns: &[Col], spacing: f32) -> Vec<f32> {
    let gaps = spacing * columns.len().saturating_sub(1) as f32;
    let fixed: f32 = columns
        .iter()
        .map(|c| match c {
            Col::Fixed(w) => *w,
            Col::Flex(_) => 0.0,
        })
        .sum();
    let shares: f32 = columns
        .iter()
        .map(|c| match c {
            Col::Fixed(_) => 0.0,
            Col::Flex(s) => *s,
        })
        .sum();
    let rest = (total - fixed - gaps).max(0.0);
    columns
        .iter()
        .map(|c| match c {
            Col::Fixed(w) => *w,
            Col::Flex(s) if shares > 0.0 => (rest * s / shares).max(40.0),
            Col::Flex(_) => 40.0,
        })
        .collect()
}

fn cell_with<R>(ui: &mut Ui, width: f32, layout: Layout, add: impl FnOnce(&mut Ui) -> R) -> R {
    // The space is taken first, so that a cell is exactly as wide as its
    // column whatever it holds; what does not fit is clipped.
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, row_height(ui)), Sense::hover());
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(layout));
    child.shrink_clip_rect(rect.expand2(Vec2::new(1.0, 4.0)));
    add(&mut child)
}

/// One table cell of exactly `width`, contents starting at the left.
pub fn cell<R>(ui: &mut Ui, width: f32, add: impl FnOnce(&mut Ui) -> R) -> R {
    cell_with(ui, width, Layout::left_to_right(Align::Center), add)
}

/// One table cell of exactly `width`, contents ending at the right
/// (numbers, sizes).
pub fn cell_right<R>(ui: &mut Ui, width: f32, add: impl FnOnce(&mut Ui) -> R) -> R {
    cell_with(ui, width, Layout::right_to_left(Align::Center), add)
}

/// A text cell: one line, cut with an ellipsis when it does not fit; the
/// whole text is in the hover text.
pub fn text_cell(ui: &mut Ui, width: f32, text: impl Into<WidgetText>) -> Response {
    cell(ui, width, |ui| {
        let text: WidgetText = text.into();
        let hover = text.text().to_owned();
        ui.add(Label::new(text).truncate()).on_hover_text(hover)
    })
}

/// A right-aligned text cell.
pub fn text_cell_right(ui: &mut Ui, width: f32, text: impl Into<WidgetText>) -> Response {
    cell_right(ui, width, |ui| ui.add(Label::new(text).truncate()))
}

/// The header row of a table.
pub fn header_row(ui: &mut Ui, widths: &[f32], labels: &[(&str, bool)]) {
    let colour = palette(ui).ink_weak;
    ui.horizontal(|ui| {
        for (width, (label, right)) in widths.iter().zip(labels) {
            let text = RichText::new(*label)
                .small()
                .family(theme::semibold())
                .color(colour);
            if *right {
                text_cell_right(ui, *width, text);
            } else {
                text_cell(ui, *width, text);
            }
        }
    });
    thin_line(ui);
}

/// A hairline across the available width.
pub fn thin_line(ui: &mut Ui) {
    let colour = palette(ui).divider;
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 1.0), Sense::hover());
    ui.painter().rect_filled(rect, 0.0, colour);
}

/// The text of a progress report (G-21): what is being done, where, and
/// how far it is. `show` turns a name of the PC into what is displayed
/// (the demo alias).
pub fn progress_text(progress: &Progress, show: &dyn Fn(&str) -> String) -> String {
    let stage = match progress.stage {
        Stage::Scanning => tr("Scanning…"),
        Stage::Cleaning => tr("Cleaning…"),
        Stage::Shredding => tr("Shredding…"),
        Stage::Restoring => tr("Restoring…"),
        Stage::Downloading => tr("Downloading…"),
    };
    let mut text = stage;
    let category = show(&texts::progress_category(&progress.category));
    if !category.is_empty() {
        text.push(' ');
        text.push_str(&category);
    }
    let items = match progress.items_total {
        Some(total) => trf(
            "{done} of {total} items",
            &[
                ("done", &count(progress.items_done)),
                ("total", &count(total)),
            ],
        ),
        None => trf("{done} items", &[("done", &count(progress.items_done))]),
    };
    if progress.items_done > 0 || progress.items_total.is_some() {
        text.push_str(" — ");
        text.push_str(&items);
    }
    text
}

/// The progress strip of a running job with its Cancel button. Returns
/// true when Cancel was pressed.
pub fn progress_strip(
    ui: &mut Ui,
    progress: Option<&Progress>,
    idle_text: &str,
    cancel_requested: bool,
    cancel_label: &str,
    show_path: &dyn Fn(&str) -> String,
) -> bool {
    let mut cancel = false;
    card(ui, |ui| {
        ui.horizontal(|ui| {
            busy_mark(ui, 18.0);
            let text = match progress {
                Some(p) => progress_text(p, show_path),
                None => idle_text.to_owned(),
            };
            ui.label(strong(text));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if cancel_requested {
                    weak(ui, tr("Stopping after the current item…"));
                } else if button(ui, true, cancel_label).clicked() {
                    cancel = true;
                }
            });
        });
        if let Some(p) = progress {
            if let Some(file) = &p.current_file {
                ui.add(Label::new(RichText::new(show_path(file)).small()).truncate());
            }
            if let (Some(pass), Some(passes)) = (p.pass, p.passes) {
                let line = trf(
                    "Pass {pass} of {passes} — {done} of {total}",
                    &[
                        ("pass", &pass.to_string()),
                        ("passes", &passes.to_string()),
                        ("done", &size(p.bytes_done)),
                        ("total", &size(p.bytes_total)),
                    ],
                );
                weak(ui, line);
                let fraction = if p.bytes_total > 0 {
                    p.bytes_done as f32 / p.bytes_total as f32
                } else {
                    0.0
                };
                progress_bar(ui, fraction);
            } else if let Some(total) = p.items_total.filter(|t| *t > 0) {
                let fraction = p.items_done as f32 / total as f32;
                progress_bar(ui, fraction);
            }
        }
    });
    cancel
}

/// A thin progress bar in the accent colour.
pub fn progress_bar(ui: &mut Ui, fraction: f32) -> Response {
    let fill = palette(ui).accent_mark;
    ui.add(
        ProgressBar::new(fraction.clamp(0.0, 1.0))
            .desired_height(6.0)
            .fill(fill),
    )
}

/// What the user chose in a dialog this frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DialogChoice {
    /// Still open.
    Open,
    /// The confirming button.
    Confirmed,
    /// Cancel, Escape or a click outside.
    Dismissed,
}

/// What the open dialog remembers from frame to frame, for the keyboard.
#[derive(Debug, Clone, Copy)]
struct DialogFocus {
    /// The dialog this is about.
    dialog: Id,
    /// The control that had the keyboard focus when the dialog opened. It
    /// gets the focus back when the dialog closes.
    opener: Option<Id>,
    /// The frame the dialog was last drawn in.
    frame: u64,
    /// True in the frame the dialog opens: the safe button takes the focus.
    fresh: bool,
}

fn dialog_focus_store() -> Id {
    Id::unique("cleancraft-dialog-focus")
}

/// The control that gets the keyboard focus back after a dialog, and the
/// frame the dialog closed in.
#[derive(Debug, Clone, Copy)]
struct FocusAfterDialog {
    opener: Id,
    closed_in: u64,
}

fn focus_after_dialog_store() -> Id {
    Id::unique("cleancraft-focus-after-dialog")
}

/// Gives the keyboard focus back to the control that opened a dialog. Call
/// once at the start of every frame.
///
/// egui keeps the focus away from everything behind a modal window for one
/// more frame after the window was last drawn, so the focus can only go
/// back two frames after the dialog closed.
pub fn restore_focus_after_dialog(ctx: &egui::Context) {
    let Some(pending) =
        ctx.data(|data| data.get_temp::<FocusAfterDialog>(focus_after_dialog_store()))
    else {
        return;
    };
    if ctx.cumulative_frame_nr() < pending.closed_in + 2 {
        ctx.request_repaint();
        return;
    }
    ctx.data_mut(|data| data.remove::<FocusAfterDialog>(focus_after_dialog_store()));
    ctx.memory_mut(|memory| memory.request_focus(pending.opener));
}

/// True in the frame a dialog opens.
fn dialog_just_opened(ctx: &egui::Context) -> bool {
    ctx.data(|data| data.get_temp::<DialogFocus>(dialog_focus_store()))
        .is_some_and(|state| state.fresh)
}

/// A modal dialog with a title, a body and a row of buttons added by
/// `buttons`. `buttons` returns the choice; Escape or a click outside
/// dismisses.
///
/// For the keyboard: while the dialog is open, Tab stays inside it; when it
/// closes through a button or Escape, the control that opened it gets the
/// focus back (see [`restore_focus_after_dialog`]).
pub fn dialog(
    ctx: &egui::Context,
    id: &str,
    title: &str,
    body: impl FnOnce(&mut Ui),
    buttons: impl FnOnce(&mut Ui) -> DialogChoice,
) -> DialogChoice {
    let dialog = Id::unique(id);
    let frame_nr = ctx.cumulative_frame_nr();
    let state = match ctx.data(|data| data.get_temp::<DialogFocus>(dialog_focus_store())) {
        // Drawn in the frame before this one: still the same opening.
        Some(state) if state.dialog == dialog && state.frame + 1 >= frame_nr => DialogFocus {
            frame: frame_nr,
            fresh: state.fresh && state.frame == frame_nr,
            ..state
        },
        _ => DialogFocus {
            dialog,
            opener: ctx.memory(|memory| memory.focused()),
            frame: frame_nr,
            fresh: true,
        },
    };
    ctx.data_mut(|data| data.insert_temp(dialog_focus_store(), state));
    let p = theme::palette_of(ctx);
    let frame =
        Frame::window(&ctx.global_style()).inner_margin(Margin::same(p.pad_dialog.round() as i8));
    let modal = Modal::new(dialog).frame(frame).backdrop_color(p.scrim);
    let response = modal.show(ctx, |ui| {
        ui.set_width(560.0_f32.min(ui.ctx().content_rect().width() - 80.0));
        ui.label(RichText::new(title).text_style(theme::title_style()));
        ui.add_space(4.0);
        egui::ScrollArea::vertical()
            .max_height((ui.ctx().content_rect().height() - 220.0).max(160.0))
            .auto_shrink([false, true])
            .show(ui, body);
        ui.add_space(p.gap_section - p.gap_row);
        ui.with_layout(Layout::right_to_left(Align::Center), buttons)
            .inner
    });
    let choice = if response.should_close() && response.inner == DialogChoice::Open {
        DialogChoice::Dismissed
    } else {
        response.inner
    };
    if choice != DialogChoice::Open {
        ctx.data_mut(|data| data.remove::<DialogFocus>(dialog_focus_store()));
        if let Some(opener) = state.opener {
            let pending = FocusAfterDialog {
                opener,
                closed_in: frame_nr,
            };
            ctx.data_mut(|data| data.insert_temp(focus_after_dialog_store(), pending));
            ctx.request_repaint();
        }
    }
    choice
}

/// The two usual buttons of a confirmation: the action and Cancel. The
/// buttons are laid out right to left. Cancel has the keyboard focus when
/// the dialog opens, so that Enter or Space on a dialog that was opened by
/// mistake changes nothing.
pub fn confirm_buttons(
    ui: &mut Ui,
    action: &str,
    action_enabled: bool,
    destructive: bool,
) -> DialogChoice {
    let mut choice = DialogChoice::Open;
    let kind = if destructive {
        ButtonKind::Danger
    } else {
        ButtonKind::Primary
    };
    if dialog_button(ui, action_enabled, action, kind).clicked() {
        choice = DialogChoice::Confirmed;
    }
    let cancel = dialog_button(ui, true, &tr("Cancel"), ButtonKind::Plain);
    if dialog_just_opened(ui.ctx()) {
        cancel.request_focus();
    }
    if cancel.clicked() {
        choice = DialogChoice::Dismissed;
    }
    choice
}

/// A line "label: value" with the label in the weak colour.
pub fn fact(ui: &mut Ui, label: &str, value: &str) {
    ui.horizontal_wrapped(|ui| {
        weak(ui, label);
        ui.label(strong(value));
    });
}

/// A paragraph list with bullet marks.
pub fn bullets(ui: &mut Ui, lines: &[String]) {
    for line in lines {
        ui.horizontal_top(|ui| {
            ui.label("•");
            ui.add(Label::new(line.as_str()).wrap());
        });
    }
}

/// A row that leads somewhere else: a symbol, the text and an arrow, as
/// wide as the room. It is a button; `text` is its name.
pub fn link_row(ui: &mut Ui, icon: Icon, text: &str) -> Response {
    let p = palette(ui);
    let size = Vec2::new(ui.available_width(), p.control_height);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    response.widget_info(|| WidgetInfo::labeled(Role::Button, true, text));
    if ui.is_rect_visible(rect) {
        let radius = CornerRadius::same(p.radius_control);
        let (fill, ink) = if response.is_pointer_button_down_on() {
            (p.pressed, p.on_hover)
        } else if response.hovered() {
            (p.hover, p.on_hover)
        } else {
            (Color32::TRANSPARENT, p.ink)
        };
        let painter = ui.painter();
        painter.rect_filled(rect, radius, fill);
        let mark = if response.hovered() {
            ink
        } else {
            p.accent_ink
        };
        icons::paint(
            ui,
            icon,
            Pos2::new(rect.left() + 15.0, rect.center().y),
            16.0,
            mark,
        );
        let font = FontId::new(p.label, egui::FontFamily::Proportional);
        let galley = painter.layout_no_wrap(text.to_owned(), font, Color32::PLACEHOLDER);
        let at = Pos2::new(rect.left() + 32.0, rect.center().y - galley.size().y / 2.0);
        painter.galley(at, galley, ink);
        icons::paint(
            ui,
            Icon::ArrowRight,
            Pos2::new(rect.right() - 14.0, rect.center().y),
            14.0,
            if response.hovered() { ink } else { p.ink_weak },
        );
        if response.has_focus() {
            focus_ring(ui, rect, radius);
        }
    }
    response
}

/// A small key figure: a symbol tile, what the figure is, the figure and a
/// line under it.
pub fn key_figure(ui: &mut Ui, icon: Icon, tint: Tint, label: &str, value: &str, below: &str) {
    let p = palette(ui);
    ui.horizontal(|ui| {
        icon_tile(ui, icon, 36.0, tint);
        ui.add_space(4.0);
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            ui.label(RichText::new(label).small().color(p.ink_weak));
            ui.label(
                RichText::new(value)
                    .text_style(theme::title_style())
                    .color(p.ink),
            );
            if !below.is_empty() {
                ui.label(RichText::new(below).small().color(p.ink_weak));
            }
        });
    });
}

/// The empty state of a list: a quiet symbol and one centred sentence.
pub fn empty_state(ui: &mut Ui, icon: Icon, text: &str) {
    let p = palette(ui);
    ui.add_space(14.0);
    ui.vertical_centered(|ui| {
        let (disc, _) = ui.allocate_exact_size(Vec2::splat(44.0), Sense::hover());
        ui.painter().circle_filled(disc.center(), 22.0, p.control);
        icons::paint(ui, icon, disc.center(), 22.0, p.ink_weak);
        ui.add_space(2.0);
        weak(ui, text);
    });
    ui.add_space(14.0);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flexible_columns_share_what_fixed_ones_leave() {
        let widths = column_widths(
            1000.0,
            &[Col::Fixed(100.0), Col::Flex(2.0), Col::Flex(1.0)],
            10.0,
        );
        assert_eq!(widths.len(), 3);
        assert!((widths[0] - 100.0).abs() < 0.01);
        assert!((widths[1] - 586.666).abs() < 0.1);
        assert!((widths[2] - 293.333).abs() < 0.1);
        // Too narrow: flexible columns keep a minimum.
        let narrow = column_widths(50.0, &[Col::Fixed(100.0), Col::Flex(1.0)], 10.0);
        assert!((narrow[1] - 40.0).abs() < 0.01);
    }
}
