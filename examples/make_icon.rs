//! Draws the CleanCraft program icon and writes
//!
//! - `assets/icon.png` (512 px),
//! - `assets/icon.ico` (16, 24, 32, 48, 64 and 256 px),
//! - `assets/app-icon/hicolor/<size>x<size>/apps/io.github.simplest-circuits.cleancraft.png`
//!   for 16, 24, 32, 48, 64, 128, 256 and 512 px.
//!
//! Run from the project folder: `cargo run --example make_icon`. With a
//! folder as argument (`cargo run --example make_icon -- <folder>`) it also
//! writes previews there: every size on a light and on a dark background,
//! and one sheet with all sizes side by side.
//!
//! The icon is original work, drawn entirely by this file, in the manner of
//! the ArtCraft app icons: black ink on cream, on a rounded square in the
//! app's colour. It shows a broom and a dustpan: the broom leans from the
//! upper right to the lower left, the dustpan lies beside its bristles,
//! seen from above. Nothing is traced or copied; no picture, font or
//! generator is used. The drawing is a set of outlines computed below,
//! filled by a scan-line rasteriser, and shaded with short ink strokes that
//! follow the grain of each part (along the stick, down the bristles) and
//! grow thicker where the drawing is darker, the way an engraving shades.
//! The strokes are placed by a fixed pseudo-random sequence, so every run
//! writes the same files.
//!
//! Three drawings share the motif. From 128 px up, the full drawing. At 48
//! and 64 px, the same shapes with fewer, bolder strokes. At 16, 24 and
//! 32 px, flat shapes only: a stouter stick, three bristles, and shade in
//! the pan in place of strokes.

use std::io::Cursor;
use std::path::Path;

use image::codecs::png::{CompressionType, FilterType, PngEncoder};
use image::{ExtendedColorType, ImageEncoder, Rgba, RgbaImage};

/// CleanCraft's colour, the tile.
const TILE: [u8; 3] = [0x1F, 0x7A, 0x6B];
/// The ink.
const INK: [u8; 3] = [0x17, 0x14, 0x12];
/// The paper the objects are drawn on.
const CREAM: [u8; 3] = [0xF5, 0xEF, 0xE0];
/// Shade where no stroke can be drawn (the small sizes).
const SHADE: [u8; 3] = [0x8C, 0x87, 0x7B];

/// Corner radius of the tile, as a part of its side.
const CORNER: f32 = 0.22;

const ICO_SIZES: [u32; 6] = [16, 24, 32, 48, 64, 256];
const HICOLOR_SIZES: [u32; 8] = [16, 24, 32, 48, 64, 128, 256, 512];
const BUNDLE: &str = "io.github.simplest-circuits.cleancraft";

type Point = (f32, f32);

/// A point of an outline, in a unit square with y down. `sharp` points stay
/// corners when the outline is rounded.
#[derive(Clone, Copy)]
struct Vertex {
    at: Point,
    sharp: bool,
}

fn lerp(a: Point, b: Point, t: f32) -> Point {
    (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t)
}

/// Rounds a closed outline by cutting its corners (Chaikin), keeping the
/// sharp points.
fn rounded(outline: &[Vertex], passes: usize) -> Vec<Point> {
    let mut current = outline.to_vec();
    for _ in 0..passes {
        let count = current.len();
        let mut next = Vec::with_capacity(count * 2);
        for index in 0..count {
            let before = current[(index + count - 1) % count];
            let here = current[index];
            let after = current[(index + 1) % count];
            if here.sharp {
                next.push(here);
            } else {
                next.push(Vertex {
                    at: lerp(before.at, here.at, 0.75),
                    sharp: false,
                });
                next.push(Vertex {
                    at: lerp(here.at, after.at, 0.25),
                    sharp: false,
                });
            }
        }
        current = next;
    }
    current.into_iter().map(|vertex| vertex.at).collect()
}

/// A fixed pseudo-random sequence (xorshift), so that every run draws the
/// same strokes.
struct Sequence(u64);

impl Sequence {
    /// The next number, from 0 up to 1.
    fn next(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        ((self.0 >> 40) as f32) / ((1u64 << 24) as f32)
    }

    /// The next number, from -1 up to 1.
    fn around(&mut self) -> f32 {
        self.next() * 2.0 - 1.0
    }
}

/// Says which samples a stroke may draw on.
type Keep<'a> = &'a dyn Fn(&Canvas, usize) -> bool;

/// A square picture of `n` x `n` samples, drawn without smoothing: the
/// finished sizes average blocks of samples.
struct Canvas {
    n: usize,
    colour: Vec<[u8; 3]>,
    /// Which part of the drawing a sample belongs to (0: none).
    part: Vec<u8>,
    /// The drawing is enlarged by this much around `centre`: the small
    /// sizes show it closer.
    zoom: f32,
    centre: Point,
}

/// What a filled outline writes.
#[derive(Clone, Copy)]
enum Paint {
    Colour([u8; 3]),
    Part(u8),
}

impl Canvas {
    fn new(n: usize) -> Canvas {
        Canvas {
            n,
            colour: vec![TILE; n * n],
            part: vec![0; n * n],
            zoom: 1.0,
            centre: (0.5, 0.5),
        }
    }

    /// Where a point of the drawing lies on the tile.
    fn seen(&self, point: Point) -> Point {
        (
            self.centre.0 + (point.0 - self.centre.0) * self.zoom,
            self.centre.1 + (point.1 - self.centre.1) * self.zoom,
        )
    }

    fn put(&mut self, index: usize, paint: Paint) {
        match paint {
            Paint::Colour(colour) => self.colour[index] = colour,
            Paint::Part(part) => self.part[index] = part,
        }
    }

    /// Fills a closed outline (even-odd rule), one row of samples at a time.
    fn fill(&mut self, outline: &[Point], paint: Paint) {
        let n = self.n as f32;
        let outline: Vec<Point> = outline.iter().map(|point| self.seen(*point)).collect();
        let (mut top, mut bottom) = (f32::MAX, f32::MIN);
        for point in &outline {
            top = top.min(point.1 * n);
            bottom = bottom.max(point.1 * n);
        }
        let first = top.floor().max(0.0) as usize;
        let last = (bottom.ceil().max(0.0) as usize).min(self.n);
        let mut crossings: Vec<f32> = Vec::new();
        for row in first..last {
            let y = row as f32 + 0.5;
            crossings.clear();
            for index in 0..outline.len() {
                let a = outline[index];
                let b = outline[(index + 1) % outline.len()];
                let (ay, by) = (a.1 * n, b.1 * n);
                if (ay <= y) != (by <= y) {
                    let t = (y - ay) / (by - ay);
                    crossings.push((a.0 + (b.0 - a.0) * t) * n);
                }
            }
            crossings.sort_by(f32::total_cmp);
            for [enter, leave] in crossings.as_chunks::<2>().0 {
                let from = (enter - 0.5).ceil().max(0.0) as usize;
                let to = ((leave - 0.5).ceil().max(0.0) as usize).min(self.n);
                for column in from..to {
                    self.put(row * self.n + column, paint);
                }
            }
        }
    }

    fn ellipse(&mut self, centre: Point, rx: f32, ry: f32, paint: Paint) {
        let outline: Vec<Point> = (0..96)
            .map(|step| {
                let angle = step as f32 / 96.0 * std::f32::consts::TAU;
                (centre.0 + rx * angle.cos(), centre.1 + ry * angle.sin())
            })
            .collect();
        self.fill(&outline, paint);
    }

    /// A line through `points` whose half width at each point is `radii`
    /// (all in parts of the side), with round ends. Where `keep` is given,
    /// only samples it accepts are drawn.
    fn stroke(&mut self, points: &[Point], radii: &[f32], colour: [u8; 3], keep: Option<Keep<'_>>) {
        let n = self.n as f32;
        for index in 0..points.len().saturating_sub(1) {
            let (a, b) = (self.seen(points[index]), self.seen(points[index + 1]));
            let (ra, rb) = (
                radii[index] * n * self.zoom,
                radii[index + 1] * n * self.zoom,
            );
            if ra.max(rb) < 0.3 {
                continue;
            }
            let (ax, ay, bx, by) = (a.0 * n, a.1 * n, b.0 * n, b.1 * n);
            let reach = ra.max(rb) + 1.0;
            let left = (ax.min(bx) - reach).floor().max(0.0) as usize;
            let right = ((ax.max(bx) + reach).ceil().max(0.0) as usize).min(self.n);
            let top = (ay.min(by) - reach).floor().max(0.0) as usize;
            let bottom = ((ay.max(by) + reach).ceil().max(0.0) as usize).min(self.n);
            let (dx, dy) = (bx - ax, by - ay);
            let length = (dx * dx + dy * dy).max(1e-6);
            for row in top..bottom {
                for column in left..right {
                    let (px, py) = (column as f32 + 0.5, row as f32 + 0.5);
                    let t = (((px - ax) * dx + (py - ay) * dy) / length).clamp(0.0, 1.0);
                    let (cx, cy) = (ax + dx * t, ay + dy * t);
                    let radius = ra + (rb - ra) * t;
                    if (px - cx).powi(2) + (py - cy).powi(2) <= radius * radius {
                        let at = row * self.n + column;
                        if keep.is_none_or(|keep| keep(self, at)) {
                            self.colour[at] = colour;
                        }
                    }
                }
            }
        }
    }

    /// The outline of a closed shape as a line of even width.
    fn outline(&mut self, outline: &[Point], width: f32) {
        let mut points = outline.to_vec();
        if let Some(first) = outline.first() {
            points.push(*first);
        }
        let radii = vec![width / 2.0; points.len()];
        self.stroke(&points, &radii, INK, None);
    }

    fn index_of(&self, point: Point) -> Option<usize> {
        let n = self.n as f32;
        let point = self.seen(point);
        let (x, y) = ((point.0 * n).floor(), (point.1 * n).floor());
        if x < 0.0 || y < 0.0 || x >= n || y >= n {
            return None;
        }
        Some(y as usize * self.n + x as usize)
    }

    /// The picture at `size` pixels: each pixel is the mean of its block of
    /// samples; outside the rounded tile it is transparent.
    fn finished(&self, size: u32) -> RgbaImage {
        let block = self.n / size as usize;
        let n = self.n as f32;
        let radius = CORNER * n;
        let inside = |column: usize, row: usize| {
            let (x, y) = (column as f32 + 0.5, row as f32 + 0.5);
            let dx = (radius - x).max(x - (n - radius)).max(0.0);
            let dy = (radius - y).max(y - (n - radius)).max(0.0);
            dx * dx + dy * dy <= radius * radius
        };
        RgbaImage::from_fn(size, size, |x, y| {
            let mut sum = [0u32; 3];
            let mut covered = 0u32;
            for row in 0..block {
                for column in 0..block {
                    let (sx, sy) = (x as usize * block + column, y as usize * block + row);
                    if inside(sx, sy) {
                        let colour = self.colour[sy * self.n + sx];
                        for channel in 0..3 {
                            sum[channel] += u32::from(colour[channel]);
                        }
                        covered += 1;
                    }
                }
            }
            if covered == 0 {
                return Rgba([0, 0, 0, 0]);
            }
            let total = (block * block) as u32;
            let mean = |channel: usize| ((sum[channel] + covered / 2) / covered) as u8;
            let alpha = ((covered * 255 + total / 2) / total) as u8;
            Rgba([mean(0), mean(1), mean(2), alpha])
        })
    }
}

// Parts of the drawing; a stroke stays inside the part it starts in.
const PAN_RIM: u8 = 1;
const PAN_FLOOR: u8 = 2;
const PAN_GRIP: u8 = 3;
const STICK: u8 = 4;
const BRISTLES: u8 = 5;

/// A frame of its own for each object: a point `along` its axis and
/// `across` it.
#[derive(Clone, Copy)]
struct Axes {
    origin: Point,
    along: Point,
    across: Point,
}

impl Axes {
    fn at(&self, along: f32, across: f32) -> Point {
        (
            self.origin.0 + self.along.0 * along + self.across.0 * across,
            self.origin.1 + self.along.1 * along + self.across.1 * across,
        )
    }

    /// `point` as (along, across).
    fn of(&self, point: Point) -> (f32, f32) {
        let (dx, dy) = (point.0 - self.origin.0, point.1 - self.origin.1);
        (
            dx * self.along.0 + dy * self.along.1,
            dx * self.across.0 + dy * self.across.1,
        )
    }
}

/// The broom: from the top of its stick, right of the middle, down to the
/// ends of the bristles, lower left. Across points to the right, away from
/// the light.
const BROOM: Axes = Axes {
    origin: (0.566, 0.046),
    along: (-0.2825, 0.9593),
    across: (0.9593, 0.2825),
};
/// Half the width of the stick.
const STICK_HALF: f32 = 0.0195;
/// Where the binding sits on the stick, and where the bristles begin and
/// end, along the broom.
const BINDING_FROM: f32 = 0.468;
const BRISTLES_FROM: f32 = 0.528;
const BRISTLES_TO: f32 = 0.850;
/// The rows of stitching that hold the bristles flat, as parts of their
/// length.
const STITCHING: [f32; 2] = [0.20, 0.38];

/// The dustpan, seen from above: from the middle of its open edge, lower
/// left, to the end of its grip, upper right.
const PAN: Axes = Axes {
    origin: (0.656, 0.806),
    along: (0.5, -0.8660),
    across: (0.8660, 0.5),
};

/// How far along its length (0 to 1) a point of the bristles is.
fn bristle_part(along: f32) -> f32 {
    ((along - BRISTLES_FROM) / (BRISTLES_TO - BRISTLES_FROM)).clamp(0.0, 1.0)
}

/// Half the width of the bristles at a part of their length: they spread
/// quickly below the binding and slowly after.
fn bristle_half(part: f32) -> f32 {
    0.050 + 0.158 * (1.0 - (1.0 - part.clamp(0.0, 1.0)).powf(2.2))
}

/// How fast the bristles spread, per unit of length along the broom.
fn bristle_spread(part: f32) -> f32 {
    0.158 * 2.2 * (1.0 - part.clamp(0.0, 1.0)).powf(1.2) / (BRISTLES_TO - BRISTLES_FROM)
}

/// The outline of the bristles: two flaring sides and the uneven ends.
fn bristles_outline(sequence: &mut Sequence, teeth: usize, depth: f32) -> Vec<Point> {
    let mut outline = Vec::new();
    for step in 0..=20 {
        let part = step as f32 / 20.0;
        let along = BRISTLES_FROM + part * (BRISTLES_TO - BRISTLES_FROM);
        outline.push(BROOM.at(along, -bristle_half(part)));
    }
    for tooth in 1..teeth {
        let side = tooth as f32 / teeth as f32 * 2.0 - 1.0;
        // The ends bulge a little in the middle, and no two are level.
        let bulge = 0.020 * (1.0 - side * side);
        let uneven = if tooth % 2 == 0 {
            depth * (0.1 + 0.9 * sequence.next())
        } else {
            -depth * (0.2 + 0.8 * sequence.next())
        };
        outline.push(BROOM.at(BRISTLES_TO + bulge + uneven, side * bristle_half(1.0)));
    }
    for step in (0..=20).rev() {
        let part = step as f32 / 20.0;
        let along = BRISTLES_FROM + part * (BRISTLES_TO - BRISTLES_FROM);
        outline.push(BROOM.at(along, bristle_half(part)));
    }
    outline
}

/// The stick: a long bar with a round top.
fn stick_outline(half: f32) -> Vec<Point> {
    let mut outline = vec![BROOM.at(BINDING_FROM + 0.02, -half)];
    for step in 0..=12 {
        let angle = std::f32::consts::PI * (1.0 + step as f32 / 12.0);
        outline.push(BROOM.at(half - half * angle.sin().abs(), half * angle.cos()));
    }
    outline.push(BROOM.at(BINDING_FROM + 0.02, half));
    outline
}

/// The binding between stick and bristles.
fn binding_outline() -> Vec<Point> {
    vec![
        BROOM.at(BINDING_FROM, -0.031),
        BROOM.at(BINDING_FROM, 0.031),
        BROOM.at(BRISTLES_FROM + 0.012, bristle_half(0.0) + 0.006),
        BROOM.at(BRISTLES_FROM + 0.012, -bristle_half(0.0) - 0.006),
    ]
}

/// A row of stitching across the bristles: it sags in the middle, as on a
/// bundle that is round at the top.
fn stitching_row(part: f32) -> Vec<Point> {
    let half = bristle_half(part) + 0.004;
    (0..=16)
        .map(|step| {
            let side = step as f32 / 16.0 * 2.0 - 1.0;
            let along = BRISTLES_FROM + part * (BRISTLES_TO - BRISTLES_FROM);
            BROOM.at(along + 0.012 * (1.0 - side * side), side * half)
        })
        .collect()
}

fn pan_shape(points: &[(f32, f32, bool)]) -> Vec<Point> {
    let outline: Vec<Vertex> = points
        .iter()
        .map(|&(along, across, sharp)| Vertex {
            at: PAN.at(along, across),
            sharp,
        })
        .collect();
    rounded(&outline, 4)
}

/// The dustpan's body: wide at the open edge, narrower and round at the
/// back.
const PAN_BODY: [(f32, f32, bool); 6] = [
    (0.000, -0.190, true),
    (0.000, 0.190, true),
    (0.200, 0.152, false),
    (0.252, 0.112, false),
    (0.252, -0.112, false),
    (0.200, -0.152, false),
];
/// Its floor, inside the raised rim.
const PAN_INSIDE: [(f32, f32, bool); 6] = [
    (0.000, -0.158, true),
    (0.000, 0.158, true),
    (0.184, 0.124, false),
    (0.218, 0.090, false),
    (0.218, -0.090, false),
    (0.184, -0.124, false),
];
/// Its grip.
const PAN_GRIP_SHAPE: [(f32, f32, bool); 6] = [
    (0.240, -0.036, true),
    (0.240, 0.036, true),
    (0.385, 0.036, false),
    (0.418, 0.020, false),
    (0.418, -0.020, false),
    (0.385, -0.036, false),
];
/// Where the grip has its hole for a hook.
const PAN_HOLE: (f32, f32) = (0.378, 0.0);

fn smooth_step(from: f32, to: f32, value: f32) -> f32 {
    let t = ((value - from) / (to - from)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// How dark the drawing is at a point of a part, from 0 (bare paper) to 1.
/// The light comes from the upper left.
fn tone(part: u8, point: Point) -> f32 {
    let dark = match part {
        STICK => {
            let (_, across) = BROOM.of(point);
            0.07 + 0.62 * smooth_step(-0.1, 1.0, across / STICK_HALF)
        }
        BRISTLES => {
            let (along, across) = BROOM.of(point);
            let part = bristle_part(along);
            let side = across / bristle_half(part);
            // Darker away from the light, at both edges, and in the shade
            // under the binding and under each row of stitching.
            let mut dark = 0.20 + 0.30 * smooth_step(-0.2, 1.0, side);
            dark += 0.22 * smooth_step(0.72, 1.0, side.abs());
            dark += 0.40 * smooth_step(0.11, 0.0, part);
            for row in STITCHING {
                dark += 0.34
                    * smooth_step(row + 0.15, row + 0.03, part)
                    * smooth_step(row, row + 0.03, part);
            }
            dark - 0.12 * smooth_step(0.75, 1.0, part)
        }
        PAN_FLOOR => {
            let (along, across) = PAN.of(point);
            0.20 + 0.50 * smooth_step(0.02, 0.21, along) + 0.16 * smooth_step(0.0, 0.15, across)
        }
        PAN_RIM => {
            let (along, across) = PAN.of(point);
            0.05 + 0.34 * smooth_step(0.02, 0.16, across) + 0.2 * smooth_step(0.2, 0.25, along)
        }
        PAN_GRIP => {
            let (_, across) = PAN.of(point);
            0.08 + 0.55 * smooth_step(-0.2, 1.0, across / 0.036)
        }
        _ => 0.0,
    };
    dark.clamp(0.0, 1.0)
}

/// The direction of the strokes at a point of a part, and how long they are
/// there compared with the others.
fn grain(part: u8, point: Point) -> (Point, f32) {
    match part {
        STICK => (BROOM.along, 1.5),
        BRISTLES => {
            // Each bristle runs from the binding to its own place at the
            // ends: the further from the middle, the more it leans out.
            let (along, across) = BROOM.of(point);
            let part = bristle_part(along);
            let lean = across / bristle_half(part) * bristle_spread(part);
            let (dx, dy) = (
                BROOM.along.0 + BROOM.across.0 * lean,
                BROOM.along.1 + BROOM.across.1 * lean,
            );
            let length = (dx * dx + dy * dy).sqrt().max(1e-4);
            ((dx / length, dy / length), 1.7)
        }
        PAN_RIM => {
            let (along, _) = PAN.of(point);
            if along > 0.2 {
                (PAN.across, 0.7)
            } else {
                (PAN.along, 0.7)
            }
        }
        PAN_GRIP => (PAN.along, 1.0),
        _ => (PAN.along, 1.0),
    }
}

/// How the strokes are drawn at one size class.
#[derive(Clone, Copy)]
struct Hatching {
    /// Distance between strokes, as a part of the side.
    spacing: f32,
    /// Length of a stroke.
    length: f32,
    /// How much ink a tone of 1 puts down (1: all black).
    weight: f32,
    /// Widest half width of a stroke.
    widest: f32,
}

/// Shades the drawing as an engraving does: strokes on a staggered grid,
/// each following the grain of its part, as wide as the tone under it asks
/// for.
fn hatch(canvas: &mut Canvas, hatching: Hatching, sequence: &mut Sequence) {
    let rows = (1.0 / hatching.spacing).ceil() as usize + 2;
    // Widths run in from a point, swell and run out again.
    let swell = [0.12_f32, 0.72, 1.0, 0.8, 0.42, 0.08];
    for row in 0..rows {
        for column in 0..rows {
            let shift = if row % 2 == 0 { 0.0 } else { 0.5 };
            let start = (
                (column as f32 + shift + 0.36 * sequence.around()) * hatching.spacing,
                (row as f32 + 0.36 * sequence.around()) * hatching.spacing,
            );
            let stretch = 0.72 + 0.56 * sequence.next();
            let bend = 0.10 * sequence.around();
            let Some(at) = canvas.index_of(start) else {
                continue;
            };
            let part = canvas.part[at];
            if part == 0 || tone(part, start) < 0.05 {
                continue;
            }
            let (_, longer) = grain(part, start);
            let length = hatching.length * longer * stretch;
            let step = length / (swell.len() - 1) as f32;
            let mut points = Vec::with_capacity(swell.len());
            let mut radii = Vec::with_capacity(swell.len());
            // The stroke starts half its length before its place.
            let ((dx, dy), _) = grain(part, start);
            let mut here = (start.0 - dx * length / 2.0, start.1 - dy * length / 2.0);
            for (index, grow) in swell.iter().enumerate() {
                let inside = canvas
                    .index_of(here)
                    .is_some_and(|at| canvas.part[at] == part);
                let weight = if inside { tone(part, here) } else { 0.0 };
                // As much ink as the tone asks for, over the room one
                // stroke has.
                let half = hatching.weight * weight * hatching.spacing * hatching.spacing
                    / (hatching.length * longer)
                    / 2.0;
                points.push(here);
                radii.push((half * grow * 1.5).min(hatching.widest));
                let ((dx, dy), _) = grain(part, here);
                let turn = bend * index as f32 / swell.len() as f32;
                here = (
                    here.0 + (dx - dy * turn) * step,
                    here.1 + (dy + dx * turn) * step,
                );
            }
            let keep = move |canvas: &Canvas, at: usize| canvas.part[at] == part;
            canvas.stroke(&points, &radii, INK, Some(&keep));
        }
    }
}

/// Fills a shape with paper, draws its outline and names its part.
fn shape(canvas: &mut Canvas, outline: &[Point], line: f32, part: u8) {
    canvas.outline(outline, line);
    canvas.fill(outline, Paint::Colour(CREAM));
    canvas.fill(outline, Paint::Part(part));
}

/// The dustpan without shading.
fn draw_pan(canvas: &mut Canvas, line: f32) {
    shape(canvas, &pan_shape(&PAN_GRIP_SHAPE), line, PAN_GRIP);
    shape(canvas, &pan_shape(&PAN_BODY), line, PAN_RIM);
    let inside = pan_shape(&PAN_INSIDE);
    canvas.outline(&inside, line * 0.6);
    canvas.fill(&inside, Paint::Colour(CREAM));
    canvas.fill(&inside, Paint::Part(PAN_FLOOR));
}

/// The open edge of the pan, a firm line, and the hole in its grip.
fn finish_pan(canvas: &mut Canvas, line: f32, hole: f32) {
    let edge = [PAN.at(0.0, -0.190), PAN.at(0.0, 0.190)];
    canvas.stroke(&edge, &[line * 0.7, line * 0.7], INK, None);
    if hole > 0.0 {
        let at = PAN.at(PAN_HOLE.0, PAN_HOLE.1);
        canvas.ellipse(at, hole + line * 0.5, hole + line * 0.5, Paint::Colour(INK));
        canvas.ellipse(at, hole, hole, Paint::Colour(TILE));
    }
}

/// The binding and the rows of stitching, which stay black.
fn finish_broom(canvas: &mut Canvas, line: f32, windings: bool) {
    let binding = binding_outline();
    canvas.outline(&binding, line);
    canvas.fill(&binding, Paint::Colour(INK));
    if windings {
        // The cord of the binding, turn by turn.
        for turn in 0..4 {
            let along = BINDING_FROM + 0.012 + 0.015 * turn as f32;
            let half = 0.027 + 0.006 * turn as f32;
            canvas.stroke(
                &[BROOM.at(along, -half), BROOM.at(along + 0.004, half)],
                &[line * 0.16, line * 0.16],
                CREAM,
                None,
            );
        }
    }
    for part in STITCHING {
        let row = stitching_row(part);
        let radii = vec![line * 0.62; row.len()];
        canvas.stroke(&row, &radii, INK, None);
    }
}

/// The drawing with shading: `line` is the width of the outlines.
fn engraved(n: usize, hatching: Hatching, line: f32, dust: bool) -> Canvas {
    let mut canvas = Canvas::new(n);
    let mut sequence = Sequence(0x00C1_EA2C_2AF7_0001);
    draw_pan(&mut canvas, line);
    if dust {
        // What is being swept up: a few crumbs before the pan.
        let crumbs = [
            (0.560, 0.930, 0.0090),
            (0.598, 0.952, 0.0065),
            (0.630, 0.922, 0.0080),
            (0.674, 0.950, 0.0060),
        ];
        for (x, y, radius) in crumbs {
            let grow = radius + line * 0.45;
            canvas.ellipse((x, y), grow, grow, Paint::Colour(INK));
            canvas.ellipse((x, y), radius, radius, Paint::Colour(CREAM));
        }
    }
    shape(&mut canvas, &stick_outline(STICK_HALF), line, STICK);
    let bristles = bristles_outline(&mut sequence, 46, 0.014);
    shape(&mut canvas, &bristles, line, BRISTLES);
    hatch(&mut canvas, hatching, &mut sequence);
    finish_pan(&mut canvas, line, 0.0125);
    finish_broom(&mut canvas, line, true);
    canvas
}

/// The flat drawing for 16, 24 and 32 px: the same two objects seen
/// closer (the stick runs out of the tile at the top), with a stouter
/// stick and shade in place of strokes. `bristles` draws three bristles
/// that stand for all of them, where there is room.
fn flat(n: usize, line: f32, zoom: f32, bristles: bool) -> Canvas {
    let mut canvas = Canvas::new(n);
    canvas.zoom = zoom;
    canvas.centre = (0.5, 0.78);
    let mut sequence = Sequence(0x00C1_EA2C_2AF7_0002);
    draw_pan(&mut canvas, line);
    for index in 0..n * n {
        if canvas.part[index] == PAN_FLOOR {
            canvas.colour[index] = SHADE;
        }
    }
    shape(&mut canvas, &stick_outline(0.030), line, STICK);
    let outline = bristles_outline(&mut sequence, 8, 0.0);
    shape(&mut canvas, &outline, line, BRISTLES);
    if bristles {
        for side in [-0.5_f32, 0.0, 0.5] {
            let from = BROOM.at(BRISTLES_FROM + 0.09, side * bristle_half(0.26));
            let to = BROOM.at(BRISTLES_TO - 0.02, side * bristle_half(1.0));
            canvas.stroke(&[from, to], &[line * 0.36, line * 0.36], INK, None);
        }
    }
    finish_pan(&mut canvas, line, 0.0);
    let binding = binding_outline();
    canvas.outline(&binding, line * 1.4);
    canvas.fill(&binding, Paint::Colour(INK));
    canvas
}

/// The icon at every size, each drawing made once.
fn draw_all() -> Vec<(u32, RgbaImage)> {
    let tiny = flat(1536, 0.040, 1.22, false);
    let small = flat(1536, 0.034, 1.12, true);
    let medium = engraved(
        1536,
        Hatching {
            spacing: 0.034,
            length: 0.075,
            weight: 1.0,
            widest: 0.012,
        },
        0.022,
        false,
    );
    let full = engraved(
        2048,
        Hatching {
            spacing: 0.0150,
            length: 0.055,
            weight: 1.0,
            widest: 0.0058,
        },
        0.0105,
        true,
    );
    HICOLOR_SIZES
        .iter()
        .map(|&size| {
            let drawing = match size {
                0..=20 => &tiny,
                21..=40 => &small,
                41..=96 => &medium,
                _ => &full,
            };
            (size, drawing.finished(size))
        })
        .collect()
}

fn png_bytes(image: &RgbaImage) -> Result<Vec<u8>, image::ImageError> {
    let mut bytes = Vec::new();
    // The drawing is fine lines: the strongest compression is worth its time.
    let encoder = PngEncoder::new_with_quality(
        Cursor::new(&mut bytes),
        CompressionType::Best,
        FilterType::Adaptive,
    );
    encoder.write_image(
        image.as_raw(),
        image.width(),
        image.height(),
        ExtendedColorType::Rgba8,
    )?;
    Ok(bytes)
}

/// A 32-bit device-independent bitmap as an icon directory entry stores it:
/// the header with doubled height, the pixels bottom-up as BGRA, then the
/// 1-bit mask (all zero, the alpha channel is used).
fn dib_bytes(image: &RgbaImage) -> Vec<u8> {
    let size = image.width();
    let mut bytes = Vec::new();
    bytes.extend_from_slice(&40u32.to_le_bytes());
    bytes.extend_from_slice(&(size as i32).to_le_bytes());
    bytes.extend_from_slice(&((size * 2) as i32).to_le_bytes());
    bytes.extend_from_slice(&1u16.to_le_bytes());
    bytes.extend_from_slice(&32u16.to_le_bytes());
    bytes.extend_from_slice(&[0u8; 24]);
    for y in (0..size).rev() {
        for x in 0..size {
            let [r, g, b, a] = image.get_pixel(x, y).0;
            bytes.extend_from_slice(&[b, g, r, a]);
        }
    }
    let mask_row = size.div_ceil(32) * 4;
    bytes.resize(bytes.len() + (mask_row * size) as usize, 0);
    bytes
}

fn ico_bytes(pictures: &[(u32, RgbaImage)]) -> Result<Vec<u8>, image::ImageError> {
    let mut entries: Vec<(u32, Vec<u8>)> = Vec::new();
    for (size, image) in pictures {
        if !ICO_SIZES.contains(size) {
            continue;
        }
        // The 256 px picture is stored as PNG, the smaller ones as bitmaps,
        // which every reader of the format understands.
        let data = if *size >= 256 {
            png_bytes(image)?
        } else {
            dib_bytes(image)
        };
        entries.push((*size, data));
    }
    let mut bytes = Vec::new();
    bytes.extend_from_slice(&0u16.to_le_bytes());
    bytes.extend_from_slice(&1u16.to_le_bytes());
    bytes.extend_from_slice(&(entries.len() as u16).to_le_bytes());
    let mut offset = 6 + 16 * entries.len() as u32;
    for (size, data) in &entries {
        // 0 stands for 256 in the one-byte size fields.
        let edge = if *size >= 256 { 0 } else { *size as u8 };
        bytes.extend_from_slice(&[edge, edge, 0, 0]);
        bytes.extend_from_slice(&1u16.to_le_bytes());
        bytes.extend_from_slice(&32u16.to_le_bytes());
        bytes.extend_from_slice(&(data.len() as u32).to_le_bytes());
        bytes.extend_from_slice(&offset.to_le_bytes());
        offset += data.len() as u32;
    }
    for (_, data) in entries {
        bytes.extend_from_slice(&data);
    }
    Ok(bytes)
}

/// `icon` laid over a ground of one colour, at `left`, `top`, each of its
/// pixels drawn as a square of `zoom` pixels.
fn lay_over(ground: &mut RgbaImage, icon: &RgbaImage, left: u32, top: u32, zoom: u32) {
    for (x, y, pixel) in icon.enumerate_pixels() {
        let alpha = u32::from(pixel.0[3]);
        for dy in 0..zoom {
            for dx in 0..zoom {
                let (px, py) = (left + x * zoom + dx, top + y * zoom + dy);
                if px >= ground.width() || py >= ground.height() {
                    continue;
                }
                let under = ground.get_pixel(px, py).0;
                let mix = |channel: usize| {
                    ((u32::from(pixel.0[channel]) * alpha
                        + u32::from(under[channel]) * (255 - alpha)
                        + 127)
                        / 255) as u8
                };
                ground.put_pixel(px, py, Rgba([mix(0), mix(1), mix(2), 255]));
            }
        }
    }
}

/// Writes the previews: every size on a light and on a dark ground, and a
/// sheet with all sizes side by side, the small ones also enlarged.
fn write_previews(
    folder: &Path,
    pictures: &[(u32, RgbaImage)],
) -> Result<(), Box<dyn std::error::Error>> {
    std::fs::create_dir_all(folder)?;
    let grounds = [("light", [0xF3, 0xF3, 0xF3]), ("dark", [0x20, 0x20, 0x20])];
    for (name, colour) in grounds {
        for (size, icon) in pictures {
            let margin = (*size / 4).max(8);
            let side = size + 2 * margin;
            let ground = Rgba([colour[0], colour[1], colour[2], 255]);
            let mut picture = RgbaImage::from_pixel(side, side, ground);
            lay_over(&mut picture, icon, margin, margin, 1);
            picture.save(folder.join(format!("icon-{size}-{name}.png")))?;
        }
    }
    // The sheet: per ground one row at true size and one row with the small
    // sizes enlarged to about 128 px.
    let gap = 24;
    let true_width: u32 = pictures.iter().map(|(size, _)| size + gap).sum::<u32>() + gap;
    let small: Vec<&(u32, RgbaImage)> = pictures.iter().filter(|(size, _)| *size <= 64).collect();
    let zoom_of = |size: u32| (128 / size).max(1);
    let zoom_width: u32 = small
        .iter()
        .map(|(size, _)| size * zoom_of(*size) + gap)
        .sum::<u32>()
        + gap;
    let width = true_width.max(zoom_width);
    let band = 512 + gap + 128 + 2 * gap;
    let mut sheet = RgbaImage::new(width, band * 2);
    for (index, (_, colour)) in grounds.iter().enumerate() {
        let top = band * index as u32;
        for y in top..top + band {
            for x in 0..width {
                sheet.put_pixel(x, y, Rgba([colour[0], colour[1], colour[2], 255]));
            }
        }
        let mut left = gap;
        for (size, icon) in pictures {
            lay_over(&mut sheet, icon, left, top + gap + (512 - size), 1);
            left += size + gap;
        }
        let mut left = gap;
        for (size, icon) in &small {
            let zoom = zoom_of(*size);
            lay_over(&mut sheet, icon, left, top + gap + 512 + gap, zoom);
            left += size * zoom + gap;
        }
    }
    sheet.save(folder.join("icon-sheet.png"))?;
    Ok(())
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let assets = Path::new(env!("CARGO_MANIFEST_DIR")).join("assets");
    std::fs::create_dir_all(&assets)?;
    let pictures = draw_all();
    for (size, picture) in &pictures {
        let folder = assets
            .join("app-icon")
            .join("hicolor")
            .join(format!("{size}x{size}"))
            .join("apps");
        std::fs::create_dir_all(&folder)?;
        let png = png_bytes(picture)?;
        std::fs::write(folder.join(format!("{BUNDLE}.png")), &png)?;
        if *size == 512 {
            std::fs::write(assets.join("icon.png"), &png)?;
            println!("icon.png: {} bytes", png.len());
        }
    }
    let ico = ico_bytes(&pictures)?;
    std::fs::write(assets.join("icon.ico"), &ico)?;
    println!("icon.ico: {} bytes", ico.len());
    if let Some(folder) = std::env::args().nth(1) {
        write_previews(Path::new(&folder), &pictures)?;
        println!("previews written to {folder}");
    }
    Ok(())
}
