//! The symbols of the interface.
//!
//! The drawings are files of the Lucide icon set (ISC), the default set of
//! the ArtCraft apps, committed unchanged under `assets/icons/lucide/`
//! (`ATTRIBUTION.md` lists them). Every file is a handful of lines on a
//! 24-unit grid, drawn with a round pen two units wide.
//!
//! This module reads such a file ([`Drawing::parse`]), and draws it as a
//! mask of the exact pixel size it is shown at ([`Drawing::mask`]): the
//! coverage of a pixel is its distance to the nearest line, which gives the
//! round ends and corners of the set for free and stays sharp at every
//! display scale. The mask is white; the colour comes from the theme at the
//! moment a symbol is painted.
//!
//! A symbol painted here is decoration: it has no node in the accessibility
//! tree. What it stands for is always said by the text beside it or by the
//! name of the button it is on.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use eframe::egui::{
    self, Color32, ColorImage, Id, Pos2, Rect, Sense, TextureHandle, TextureOptions, Ui, Vec2,
};

macro_rules! icons {
    ($($(#[$doc:meta])* $name:ident => $file:literal,)*) => {
        /// A symbol, named by what it shows.
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
        pub enum Icon {
            $($(#[$doc])* $name,)*
        }

        impl Icon {
            /// Every symbol.
            pub const ALL: &'static [Icon] = &[$(Icon::$name,)*];

            /// The name of the set's file, without `.svg`.
            pub fn file(self) -> &'static str {
                match self {
                    $(Icon::$name => $file,)*
                }
            }

            fn source(self) -> &'static str {
                match self {
                    $(Icon::$name => {
                        include_str!(concat!("../../assets/icons/lucide/", $file, ".svg"))
                    })*
                }
            }
        }
    };
}

icons! {
    /// A window of a program.
    AppWindow => "app-window",
    /// An arrow to the right: leads to another page.
    ArrowRight => "arrow-right",
    /// A circle with a bar across: not available.
    Ban => "ban",
    /// A box.
    Box => "box",
    /// A cleaning brush.
    Brush => "brush-cleaning",
    /// An insect: error reports.
    Bug => "bug",
    /// A calendar sheet.
    Calendar => "calendar",
    /// A calendar sheet with a clock.
    CalendarClock => "calendar-clock",
    /// Columns of a chart.
    ChartColumn => "chart-column",
    /// A line of a chart.
    ChartLine => "chart-line",
    /// A check mark.
    Check => "check",
    /// A chevron pointing down.
    ChevronDown => "chevron-down",
    /// A chevron pointing right.
    ChevronRight => "chevron-right",
    /// An exclamation mark in a circle.
    CircleAlert => "circle-alert",
    /// A check mark in a circle.
    CircleCheck => "circle-check",
    /// A minus sign in a circle: left out.
    CircleMinus => "circle-minus",
    /// A cross in a circle.
    CircleX => "circle-x",
    /// A clock.
    Clock => "clock",
    /// A biscuit: cookies of web sites.
    Cookie => "cookie",
    /// A stack of discs: a store of data.
    Database => "database",
    /// An arrow into a tray: downloads.
    Download => "download",
    /// An eye: look at it first.
    Eye => "eye",
    /// A sheet.
    File => "file",
    /// A sheet with a clock: temporary files.
    FileClock => "file-clock",
    /// A sheet under a magnifying glass.
    FileSearch => "file-search",
    /// A sheet with lines of text.
    FileText => "file-text",
    /// A sheet with a cross: dumps.
    FileX => "file-x",
    /// Several sheets.
    Files => "files",
    /// A folder.
    Folder => "folder",
    /// An open folder.
    FolderOpen => "folder-open",
    /// Folders in a tree: the registry.
    FolderTree => "folder-tree",
    /// A globe: browsers and the web.
    Globe => "globe",
    /// A drive.
    HardDrive => "hard-drive",
    /// A picture.
    Image => "image",
    /// The letter i in a circle.
    Info => "info",
    /// Four tiles.
    LayoutGrid => "layout-grid",
    /// Two chain links.
    Link => "link",
    /// Lines of a list.
    List => "list",
    /// A list with check marks.
    ListChecks => "list-checks",
    /// A closed padlock.
    Lock => "lock",
    /// An arrow into a door: signing in.
    LogIn => "log-in",
    /// A memory module.
    Memory => "memory-stick",
    /// A speech bubble.
    Message => "message-square",
    /// A screen.
    Monitor => "monitor",
    /// A parcel: installed programs and package caches.
    Package => "package",
    /// A painter's palette.
    Palette => "palette",
    /// Two arrows in a circle: again.
    Refresh => "refresh-cw",
    /// A scroll with text: logs.
    Scroll => "scroll-text",
    /// A magnifying glass.
    Search => "search",
    /// A cog wheel.
    Settings => "settings",
    /// A shield: administrator rights.
    Shield => "shield",
    /// A shield with a check mark.
    ShieldCheck => "shield-check",
    /// A sheet going into a shredder.
    Shredder => "shredder",
    /// Sparkles: clean.
    Sparkles => "sparkles",
    /// A stop watch.
    Timer => "timer",
    /// A waste bin.
    Trash => "trash",
    /// An exclamation mark in a triangle.
    TriangleAlert => "triangle-alert",
    /// An arrow turning back.
    Undo => "undo-2",
    /// Two chain links apart: a broken link.
    Unlink => "unlink",
    /// A person.
    User => "user",
    /// A cross.
    X => "x",
}

/// The side of the set's grid.
const GRID: f32 = 24.0;
/// The width of the set's pen, in grid units.
const PEN: f32 = 2.0;

/// A drawing in grid units: open or closed runs of straight pieces, and the
/// few dots the set fills.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Drawing {
    lines: Vec<Vec<[f32; 2]>>,
    dots: Vec<([f32; 2], f32)>,
}

/// Reads numbers and letters of a path's `d` attribute.
struct Reader<'a> {
    text: &'a [u8],
    at: usize,
}

impl Reader<'_> {
    fn skip(&mut self) {
        while let Some(byte) = self.text.get(self.at) {
            if byte.is_ascii_whitespace() || *byte == b',' {
                self.at += 1;
            } else {
                break;
            }
        }
    }

    /// The next command letter, if a letter comes next.
    fn letter(&mut self) -> Option<u8> {
        self.skip();
        let byte = *self.text.get(self.at)?;
        if byte.is_ascii_alphabetic() && byte != b'e' && byte != b'E' {
            self.at += 1;
            Some(byte)
        } else {
            None
        }
    }

    fn number(&mut self) -> Option<f32> {
        self.skip();
        let start = self.at;
        let mut at = self.at;
        if matches!(self.text.get(at), Some(b'-' | b'+')) {
            at += 1;
        }
        let mut digits = 0;
        while matches!(self.text.get(at), Some(b'0'..=b'9')) {
            at += 1;
            digits += 1;
        }
        if self.text.get(at) == Some(&b'.') {
            at += 1;
            while matches!(self.text.get(at), Some(b'0'..=b'9')) {
                at += 1;
                digits += 1;
            }
        }
        if digits == 0 {
            return None;
        }
        if matches!(self.text.get(at), Some(b'e' | b'E')) {
            let mut end = at + 1;
            if matches!(self.text.get(end), Some(b'-' | b'+')) {
                end += 1;
            }
            if matches!(self.text.get(end), Some(b'0'..=b'9')) {
                while matches!(self.text.get(end), Some(b'0'..=b'9')) {
                    end += 1;
                }
                at = end;
            }
        }
        let value = std::str::from_utf8(self.text.get(start..at)?)
            .ok()?
            .parse()
            .ok()?;
        self.at = at;
        Some(value)
    }

    /// One flag of an arc: a single `0` or `1`, which may stand right
    /// against the next number.
    fn flag(&mut self) -> Option<bool> {
        self.skip();
        let byte = *self.text.get(self.at)?;
        self.at += 1;
        match byte {
            b'0' => Some(false),
            b'1' => Some(true),
            _ => None,
        }
    }

    fn pair(&mut self) -> Option<[f32; 2]> {
        Some([self.number()?, self.number()?])
    }
}

fn add(a: [f32; 2], b: [f32; 2]) -> [f32; 2] {
    [a[0] + b[0], a[1] + b[1]]
}

fn cubic(run: &mut Vec<[f32; 2]>, from: [f32; 2], a: [f32; 2], b: [f32; 2], to: [f32; 2]) {
    const STEPS: usize = 14;
    for step in 1..=STEPS {
        let t = step as f32 / STEPS as f32;
        let u = 1.0 - t;
        let point = |i: usize| {
            u * u * u * from[i]
                + 3.0 * u * u * t * a[i]
                + 3.0 * u * t * t * b[i]
                + t * t * t * to[i]
        };
        run.push([point(0), point(1)]);
    }
}

/// An elliptic arc as SVG writes it (end points, radii, two flags), added to
/// `run` as short straight pieces.
fn arc(
    run: &mut Vec<[f32; 2]>,
    from: [f32; 2],
    radii: [f32; 2],
    turn: f32,
    large: bool,
    sweep: bool,
    to: [f32; 2],
) {
    let (mut rx, mut ry) = (radii[0].abs(), radii[1].abs());
    if rx < 1e-6 || ry < 1e-6 || (from[0] - to[0]).hypot(from[1] - to[1]) < 1e-6 {
        run.push(to);
        return;
    }
    let (sin, cos) = turn.to_radians().sin_cos();
    let dx = (from[0] - to[0]) / 2.0;
    let dy = (from[1] - to[1]) / 2.0;
    let x1 = cos * dx + sin * dy;
    let y1 = -sin * dx + cos * dy;
    let stretch = (x1 * x1) / (rx * rx) + (y1 * y1) / (ry * ry);
    if stretch > 1.0 {
        rx *= stretch.sqrt();
        ry *= stretch.sqrt();
    }
    let above = (rx * rx * ry * ry - rx * rx * y1 * y1 - ry * ry * x1 * x1).max(0.0);
    let below = rx * rx * y1 * y1 + ry * ry * x1 * x1;
    let mut factor = if below > 0.0 {
        (above / below).sqrt()
    } else {
        0.0
    };
    if large == sweep {
        factor = -factor;
    }
    let cx1 = factor * rx * y1 / ry;
    let cy1 = -factor * ry * x1 / rx;
    let cx = cos * cx1 - sin * cy1 + (from[0] + to[0]) / 2.0;
    let cy = sin * cx1 + cos * cy1 + (from[1] + to[1]) / 2.0;
    let start = ((y1 - cy1) / ry).atan2((x1 - cx1) / rx);
    let end = ((-y1 - cy1) / ry).atan2((-x1 - cx1) / rx);
    let mut span = end - start;
    if sweep && span < 0.0 {
        span += std::f32::consts::TAU;
    } else if !sweep && span > 0.0 {
        span -= std::f32::consts::TAU;
    }
    let steps = ((span.abs() / 0.2).ceil() as usize).clamp(2, 40);
    for step in 1..=steps {
        let angle = start + span * step as f32 / steps as f32;
        let (s, c) = angle.sin_cos();
        run.push([
            cx + cos * rx * c - sin * ry * s,
            cy + sin * rx * c + cos * ry * s,
        ]);
    }
}

/// The runs of a path's `d` attribute.
fn path(data: &str, lines: &mut Vec<Vec<[f32; 2]>>) -> Option<()> {
    let mut reader = Reader {
        text: data.as_bytes(),
        at: 0,
    };
    let mut run: Vec<[f32; 2]> = Vec::new();
    let mut at = [0.0_f32; 2];
    let mut start = at;
    // The second control point of the last curve, for `s` and `t`.
    let mut handle: Option<[f32; 2]> = None;
    let mut command = 0_u8;
    loop {
        if let Some(letter) = reader.letter() {
            command = letter;
        } else {
            reader.skip();
            if reader.at >= reader.text.len() {
                break;
            }
            // More numbers: the command repeats; a move goes on as lines.
            command = match command {
                b'M' => b'L',
                b'm' => b'l',
                b'Z' | b'z' | 0 => return None,
                other => other,
            };
        }
        let relative = command.is_ascii_lowercase();
        let place = |point: [f32; 2], at: [f32; 2]| if relative { add(at, point) } else { point };
        let mut next_handle = None;
        match command.to_ascii_uppercase() {
            b'M' => {
                if run.len() > 1 {
                    lines.push(std::mem::take(&mut run));
                }
                run.clear();
                at = place(reader.pair()?, at);
                start = at;
                run.push(at);
            }
            b'L' => {
                at = place(reader.pair()?, at);
                run.push(at);
            }
            b'H' => {
                let x = reader.number()?;
                at[0] = if relative { at[0] + x } else { x };
                run.push(at);
            }
            b'V' => {
                let y = reader.number()?;
                at[1] = if relative { at[1] + y } else { y };
                run.push(at);
            }
            b'C' => {
                let a = place(reader.pair()?, at);
                let b = place(reader.pair()?, at);
                let to = place(reader.pair()?, at);
                cubic(&mut run, at, a, b, to);
                next_handle = Some(b);
                at = to;
            }
            b'S' => {
                let a = handle.map_or(at, |h| [2.0 * at[0] - h[0], 2.0 * at[1] - h[1]]);
                let b = place(reader.pair()?, at);
                let to = place(reader.pair()?, at);
                cubic(&mut run, at, a, b, to);
                next_handle = Some(b);
                at = to;
            }
            b'Q' | b'T' => {
                let q = if command.eq_ignore_ascii_case(&b'Q') {
                    place(reader.pair()?, at)
                } else {
                    handle.map_or(at, |h| [2.0 * at[0] - h[0], 2.0 * at[1] - h[1]])
                };
                let to = place(reader.pair()?, at);
                let third = |a: [f32; 2], b: [f32; 2]| {
                    [
                        a[0] + 2.0 / 3.0 * (b[0] - a[0]),
                        a[1] + 2.0 / 3.0 * (b[1] - a[1]),
                    ]
                };
                cubic(&mut run, at, third(at, q), third(to, q), to);
                next_handle = Some(q);
                at = to;
            }
            b'A' => {
                let radii = reader.pair()?;
                let turn = reader.number()?;
                let large = reader.flag()?;
                let sweep = reader.flag()?;
                let to = place(reader.pair()?, at);
                arc(&mut run, at, radii, turn, large, sweep, to);
                at = to;
            }
            b'Z' => {
                run.push(start);
                at = start;
            }
            _ => return None,
        }
        handle = next_handle;
    }
    if run.len() > 1 {
        lines.push(run);
    }
    Some(())
}

/// The value of attribute `name` in the text of one tag.
fn attribute<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    let mut rest = tag;
    loop {
        let found = rest.find(name)?;
        let before = rest.get(..found)?.chars().next_back();
        let after = rest.get(found + name.len()..)?;
        if before.is_some_and(char::is_whitespace)
            && let Some(value) = after.strip_prefix("=\"")
        {
            return value.split('"').next();
        }
        rest = after;
    }
}

fn number(tag: &str, name: &str) -> f32 {
    attribute(tag, name)
        .and_then(|value| value.trim().parse().ok())
        .unwrap_or(0.0)
}

fn ellipse(centre: [f32; 2], rx: f32, ry: f32) -> Vec<[f32; 2]> {
    const STEPS: usize = 40;
    (0..=STEPS)
        .map(|step| {
            let (s, c) = (step as f32 / STEPS as f32 * std::f32::consts::TAU).sin_cos();
            [centre[0] + rx * c, centre[1] + ry * s]
        })
        .collect()
}

impl Drawing {
    /// Reads a file of the set. `None` if it holds something this reader
    /// does not know; the test of this module reads every file.
    pub fn parse(svg: &str) -> Option<Drawing> {
        let mut drawing = Drawing::default();
        for tag in svg.split('<').skip(1) {
            let tag = tag.split('>').next()?;
            let name = tag.split(|c: char| c.is_whitespace() || c == '/').next()?;
            match name {
                "svg" | "" => {}
                "path" => path(attribute(tag, "d")?, &mut drawing.lines)?,
                "circle" => {
                    let centre = [number(tag, "cx"), number(tag, "cy")];
                    let radius = number(tag, "r");
                    if attribute(tag, "fill") == Some("currentColor") {
                        drawing.dots.push((centre, radius));
                    }
                    drawing.lines.push(ellipse(centre, radius, radius));
                }
                "ellipse" => {
                    let centre = [number(tag, "cx"), number(tag, "cy")];
                    drawing
                        .lines
                        .push(ellipse(centre, number(tag, "rx"), number(tag, "ry")));
                }
                "line" => drawing.lines.push(vec![
                    [number(tag, "x1"), number(tag, "y1")],
                    [number(tag, "x2"), number(tag, "y2")],
                ]),
                "polyline" | "polygon" => {
                    let mut reader = Reader {
                        text: attribute(tag, "points")?.as_bytes(),
                        at: 0,
                    };
                    let mut run = Vec::new();
                    while let Some(point) = reader.pair() {
                        run.push(point);
                    }
                    if name == "polygon"
                        && let Some(first) = run.first().copied()
                    {
                        run.push(first);
                    }
                    drawing.lines.push(run);
                }
                "rect" => {
                    let (x, y) = (number(tag, "x"), number(tag, "y"));
                    let (w, h) = (number(tag, "width"), number(tag, "height"));
                    let rx = attribute(tag, "rx").map(|_| number(tag, "rx"));
                    let ry = attribute(tag, "ry").map(|_| number(tag, "ry"));
                    let rx = rx.or(ry).unwrap_or(0.0).min(w / 2.0);
                    let ry = ry.unwrap_or(rx).min(h / 2.0);
                    let data = if rx > 0.0 && ry > 0.0 {
                        format!(
                            "M{} {}h{}a{rx} {ry} 0 0 1 {rx} {ry}v{}a{rx} {ry} 0 0 1 -{rx} {ry}h-{}a{rx} {ry} 0 0 1 -{rx} -{ry}v-{}a{rx} {ry} 0 0 1 {rx} -{ry}z",
                            x + rx,
                            y,
                            w - 2.0 * rx,
                            h - 2.0 * ry,
                            w - 2.0 * rx,
                            h - 2.0 * ry
                        )
                    } else {
                        format!("M{x} {y}h{w}v{h}h-{w}z")
                    };
                    path(&data, &mut drawing.lines)?;
                }
                _ if name.starts_with('/') || name.starts_with('!') => {}
                _ => return None,
            }
        }
        if drawing.lines.is_empty() {
            return None;
        }
        Some(drawing)
    }

    /// The drawing as a square mask of `pixels` x `pixels` coverage values,
    /// drawn with a pen `pen` pixels wide.
    pub fn mask(&self, pixels: usize, pen: f32) -> Vec<u8> {
        let scale = pixels as f32 / GRID;
        let half = pen / 2.0;
        // Straight pieces, in pixels.
        let pieces: Vec<([f32; 2], [f32; 2])> = self
            .lines
            .iter()
            .flat_map(|run| run.windows(2))
            .filter_map(|pair| match pair {
                [a, b] => Some(([a[0] * scale, a[1] * scale], [b[0] * scale, b[1] * scale])),
                _ => None,
            })
            .collect();
        let reach = half + 1.0;
        let mut mask = vec![0_u8; pixels * pixels];
        for (a, b) in &pieces {
            let left = (a[0].min(b[0]) - reach).floor().max(0.0) as usize;
            let right = ((a[0].max(b[0]) + reach).ceil().max(0.0) as usize).min(pixels);
            let top = (a[1].min(b[1]) - reach).floor().max(0.0) as usize;
            let bottom = ((a[1].max(b[1]) + reach).ceil().max(0.0) as usize).min(pixels);
            let along = [b[0] - a[0], b[1] - a[1]];
            let length = along[0] * along[0] + along[1] * along[1];
            for y in top..bottom {
                for x in left..right {
                    let point = [x as f32 + 0.5 - a[0], y as f32 + 0.5 - a[1]];
                    let t = if length > 0.0 {
                        ((point[0] * along[0] + point[1] * along[1]) / length).clamp(0.0, 1.0)
                    } else {
                        0.0
                    };
                    let distance = (point[0] - t * along[0]).hypot(point[1] - t * along[1]);
                    let cover = ((half - distance + 0.5).clamp(0.0, 1.0) * 255.0).round() as u8;
                    if let Some(cell) = mask.get_mut(y * pixels + x) {
                        *cell = (*cell).max(cover);
                    }
                }
            }
        }
        for (centre, radius) in &self.dots {
            for y in 0..pixels {
                for x in 0..pixels {
                    let distance = (x as f32 + 0.5 - centre[0] * scale)
                        .hypot(y as f32 + 0.5 - centre[1] * scale)
                        - radius * scale;
                    let cover = ((0.5 - distance).clamp(0.0, 1.0) * 255.0).round() as u8;
                    if let Some(cell) = mask.get_mut(y * pixels + x) {
                        *cell = (*cell).max(cover);
                    }
                }
            }
        }
        mask
    }
}

/// The width of the pen for a symbol `points` wide: the set's own two
/// twenty-fourths, but never thinner than 1.25 and never thicker than 2
/// points, so that small symbols stay clear and large ones stay light.
pub fn pen(points: f32) -> f32 {
    (points * PEN / GRID).clamp(1.25, 2.0)
}

/// The masks made so far, as textures: one per symbol, pixel size and pen.
#[derive(Clone, Default)]
struct Store(Arc<Mutex<Textures>>);

/// The textures drawn so far, by symbol, pixel size and pen (in sixteenths
/// of a pixel).
type Textures = HashMap<(Icon, u16, u16), TextureHandle>;

fn texture(ctx: &egui::Context, icon: Icon, pixels: u16, pen_pixels: f32) -> Option<TextureHandle> {
    let store: Store = ctx.data_mut(|data| {
        data.get_temp_mut_or_default::<Store>(Id::unique("cleancraft-symbols"))
            .clone()
    });
    let key = (icon, pixels, (pen_pixels * 16.0).round() as u16);
    let mut held = store.0.lock().ok()?;
    if let Some(found) = held.get(&key) {
        return Some(found.clone());
    }
    let side = usize::from(pixels);
    let mask = Drawing::parse(icon.source())?.mask(side, pen_pixels);
    let image = ColorImage {
        size: [side, side],
        source_size: Vec2::splat(f32::from(pixels)),
        pixels: mask.into_iter().map(Color32::from_white_alpha).collect(),
    };
    let handle = ctx.load_texture(
        format!("symbol-{}-{pixels}", icon.file()),
        image,
        TextureOptions::LINEAR,
    );
    held.insert(key, handle.clone());
    Some(handle)
}

/// Paints `icon`, `points` wide, around `centre` in `colour`.
pub fn paint(ui: &Ui, icon: Icon, centre: Pos2, points: f32, colour: Color32) {
    let scale = ui.ctx().pixels_per_point();
    let pixels = (points * scale).round().clamp(4.0, 512.0);
    let Some(texture) = texture(ui.ctx(), icon, pixels as u16, pen(points) * scale) else {
        return;
    };
    // On whole pixels, so that the mask is shown as it was drawn.
    let side = pixels / scale;
    let whole = |value: f32| (value * scale).round() / scale;
    let corner = Pos2::new(whole(centre.x - side / 2.0), whole(centre.y - side / 2.0));
    ui.painter().image(
        texture.id(),
        Rect::from_min_size(corner, Vec2::splat(side)),
        Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
        colour,
    );
}

/// Takes a square of the layout and paints `icon` in it.
pub fn show(ui: &mut Ui, icon: Icon, points: f32, colour: Color32) -> Rect {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(points), Sense::hover());
    if ui.is_rect_visible(rect) {
        paint(ui, icon, rect.center(), points, colour);
    }
    rect
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_file_of_the_set_is_read_and_draws_something() {
        for icon in Icon::ALL {
            let drawing = Drawing::parse(icon.source())
                .unwrap_or_else(|| panic!("{} is not read", icon.file()));
            for run in &drawing.lines {
                for point in run {
                    assert!(
                        (-0.5..=24.5).contains(&point[0]) && (-0.5..=24.5).contains(&point[1]),
                        "{}: {point:?} lies outside the grid",
                        icon.file()
                    );
                }
            }
            for pixels in [16_usize, 20, 32, 48] {
                let mask = drawing.mask(pixels, pen(pixels as f32));
                let covered = mask.iter().filter(|cover| **cover > 127).count();
                // A line drawing: more than a few pixels, far less than all.
                assert!(covered * 40 > pixels * pixels, "{} is empty", icon.file());
                assert!(covered * 2 < pixels * pixels, "{} is a blot", icon.file());
            }
        }
    }

    #[test]
    fn no_two_symbols_share_a_file() {
        let mut files: Vec<&str> = Icon::ALL.iter().map(|icon| icon.file()).collect();
        files.sort_unstable();
        let before = files.len();
        files.dedup();
        assert_eq!(files.len(), before);
    }

    #[test]
    fn the_path_reader_knows_the_short_forms() {
        let mut lines = Vec::new();
        // Numbers run together, repeated commands, flags against a number.
        path("M2 2l1-1 .5.5a2 2 0 012 2zm4 4h2", &mut lines).expect("read");
        assert_eq!(lines.len(), 2);
        let first = &lines[0];
        assert_eq!(first[0], [2.0, 2.0]);
        assert_eq!(first[1], [3.0, 1.0]);
        assert_eq!(first[2], [3.5, 1.5]);
        assert_eq!(first.last(), Some(&[2.0, 2.0]));
        // After `z` the pen is back at the start of the run.
        assert_eq!(lines[1], vec![[6.0, 6.0], [8.0, 6.0]]);
    }

    #[test]
    fn an_arc_ends_where_it_says() {
        let mut run = vec![[10.0, 11.0]];
        arc(
            &mut run,
            [10.0, 11.0],
            [2.0, 2.0],
            0.0,
            false,
            true,
            [12.0, 13.0],
        );
        let last = run.last().expect("points");
        assert!((last[0] - 12.0).abs() < 1e-3 && (last[1] - 13.0).abs() < 1e-3);
        // A quarter circle around (10, 13): every point two units from it.
        for point in &run {
            let radius = (point[0] - 10.0).hypot(point[1] - 13.0);
            assert!((radius - 2.0).abs() < 1e-3, "{point:?}");
        }
    }

    #[test]
    fn the_pen_stays_between_its_limits() {
        assert!((pen(12.0) - 1.25).abs() < 1e-6);
        assert!((pen(18.0) - 1.5).abs() < 1e-6);
        assert!((pen(40.0) - 2.0).abs() < 1e-6);
    }
}
