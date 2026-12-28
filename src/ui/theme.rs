//! The look of the interface: the tokens of ArtCraft's suite themes
//! (`craft-theme`), mapped onto egui.
//!
//! Colours, corner radii, spacing, control sizes and type sizes are read
//! from the theme the ArtCraft apps on this PC show (`craft-theme-store`
//! reads the suite's `selection.json`; nothing is written to it), or from
//! the suite's default theme when there is no such choice. CleanCraft lays
//! its own accent, [`ACCENT`], over that theme, as the theme model lets a
//! user do. The mapping follows the family's own egui bridge: panel, raised
//! and sunken surfaces, normal and muted text, divider and border lines.
//!
//! `docs/ui-notes.md`, "Look", lists which token each part of the window
//! takes.

use std::sync::{Arc, LazyLock};
use std::time::{Duration, Instant};

use craft_theme::{
    AppDefaults, AppId, AppSizes, Appearance, ComponentSet, Contrast, ContrastChoice, Mode,
    ModeChoice, MotionChoice, Rgba, Selection, Size, SystemAppearance, ThemeDef, ThemeId,
    ThemePair, Tokens, TypeRole, ensure_contrast, over, resolve_sized, text_contrast_min,
    theme_for,
};
use craft_theme_store::{Scope, StoreOptions, SuiteClient, SuiteDir, SuiteWatch};
use eframe::egui::{
    self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Id, Shadow, Stroke,
    TextStyle, Vec2,
};

use crate::engine::settings::Theme as ThemeSetting;

/// The accent (brand) colour: the seed the accent colours of every theme
/// are derived from, and the fill of the main button in the light look.
pub const ACCENT: Color32 = Color32::from_rgb(0x1F, 0x7A, 0x6B);
/// The accent colour for text on a light background (`accent.text` of the
/// suite's default theme with [`ACCENT`], light, standard contrast).
pub const ACCENT_INK_LIGHT: Color32 = Color32::from_rgb(0x24, 0x6B, 0x5E);
/// The accent colour for text on a dark background (the same token, dark).
pub const ACCENT_INK_DARK: Color32 = Color32::from_rgb(0x9F, 0xE5, 0xD5);

const ACCENT_SEED: Rgba = Rgba([0x1F, 0x7A, 0x6B, 0xFF]);

/// CleanCraft's name in the suite's theme model: a theme can carry
/// overrides for one app, and the suite's choice can differ per app.
pub const APP_ID: &str = "cleancraft";

/// The font family of semibold text (titles, headings, emphasised text).
pub const SEMIBOLD: &str = "cleancraft-semibold";

const INTER_REGULAR: &[u8] = include_bytes!("../../assets/fonts/inter/Inter-Regular.ttf");
const INTER_SEMIBOLD: &[u8] = include_bytes!("../../assets/fonts/inter/Inter-SemiBold.ttf");

/// The colours and sizes of the look that is shown.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Palette {
    /// True in the dark look.
    pub dark: bool,
    /// True in the high-contrast form of the theme.
    pub high_contrast: bool,
    /// True while things may move: Windows' "Animation effects" are on and
    /// the suite's choice does not reduce motion.
    pub motion: bool,

    /// The page area (`surface.panel`).
    pub background: Color32,
    /// Cards, tables, lists and fields (`surface.sunken`).
    pub surface: Color32,
    /// The navigation column (`surface.background`).
    pub navigation: Color32,
    /// The bar at the top of the window (`surface.title`).
    pub bar: Color32,
    /// Dialogs and pop-ups (`surface.raised`).
    pub raised: Color32,
    /// Resting fill of neutral badges and tracks (`surface.control`).
    pub control: Color32,
    /// Fill under the pointer (`state.hover`).
    pub hover: Color32,
    /// Text on [`Palette::hover`]: `text.normal`, moved where a theme's
    /// hover fill is too close to it.
    pub on_hover: Color32,
    /// Fill while pressed (`state.pressed`).
    pub pressed: Color32,
    /// Fill of the selected entry (`state.selected`).
    pub selected: Color32,
    /// Text on [`Palette::selected`] (`text.on_selected`).
    pub on_selected: Color32,
    /// What dims the window behind a dialog (`surface.scrim`).
    pub scrim: Color32,

    /// Normal text (`text.normal`).
    pub ink: Color32,
    /// Secondary text (`text.muted`).
    pub ink_weak: Color32,
    /// Text of a control that is turned off (`text.disabled`).
    pub ink_disabled: Color32,

    /// Frames of cards and tables (`line.border`).
    pub border: Color32,
    /// Lines between rows and areas (`line.divider`).
    pub divider: Color32,
    /// The edge of fields and check boxes (`line.control_edge`).
    pub control_edge: Color32,
    /// The outline of an ordinary button (`line.button_edge`).
    pub button_edge: Color32,
    /// The ring around the control that has the keyboard (`line.focus`).
    pub focus: Color32,
    /// The line around the window when it draws its own frame (`line.frame`).
    pub frame: Color32,

    /// Fill of the main button (`surface.primary`).
    pub accent: Color32,
    /// The main button under the pointer (`surface.primary_hover`).
    pub accent_hover: Color32,
    /// The main button while pressed (`surface.primary_pressed`).
    pub accent_pressed: Color32,
    /// The main button turned off (`surface.primary_disabled`).
    pub accent_disabled: Color32,
    /// Text on [`Palette::accent`] (`text.on_primary`).
    pub on_accent: Color32,
    /// Accent-coloured text (`accent.text`).
    pub accent_ink: Color32,
    /// A soft accent fill (`accent.soft`).
    pub accent_soft: Color32,
    /// Checked marks and the bar of the open page (`accent.indicator`).
    pub accent_mark: Color32,
    /// The tick on [`Palette::accent_mark`] (`text.on_accent_indicator`).
    pub on_accent_mark: Color32,

    /// "safe", success (`status.good.text`).
    pub good: Color32,
    /// Background of a "good" badge or box (`status.good.soft`).
    pub good_soft: Color32,
    /// Frame of a "good" box (`status.good.border`).
    pub good_border: Color32,
    /// "review first", warnings (`status.warn.text`).
    pub warn: Color32,
    /// Background of a warning badge or box (`status.warn.soft`).
    pub warn_soft: Color32,
    /// Frame of a warning box (`status.warn.border`).
    pub warn_border: Color32,
    /// Permanent deletion, errors (`status.bad.text`).
    pub danger: Color32,
    /// Background of a danger box (`status.bad.soft`).
    pub danger_soft: Color32,
    /// Frame of a danger box (`status.bad.border`).
    pub danger_border: Color32,
    /// Information boxes (`status.info.text`).
    pub info: Color32,
    /// Background of an information box (`status.info.soft`).
    pub info_soft: Color32,
    /// Frame of an information box (`status.info.border`).
    pub info_border: Color32,

    /// The accent as the colour of a symbol or a text on
    /// [`Palette::accent_soft`] (`accent.text`).
    pub accent_on_soft: Color32,
    /// Eight tints that tell categories apart (`data.series`), each moved
    /// until it reads on the surfaces and on its own soft fill.
    pub series: [Color32; 8],
    /// The soft fill behind a symbol in the tint of the same index: the
    /// tint laid thinly over the card surface.
    pub series_soft: [Color32; 8],
    /// The bar of the running month in the chart: the accent as it reads
    /// on the surfaces (`accent.text`), at least 3:1 against the card.
    pub chart: Color32,
    /// The bars of the months before it: the same accent, quieter, and
    /// still at least 3:1 against the card.
    pub chart_quiet: Color32,
    /// The colour of cast shadows (`surface.shadow`).
    pub shadow: Color32,

    /// Fill of the close button under the pointer (`caption.close_hover`).
    pub close_hover: Color32,
    /// The cross on [`Palette::close_hover`] (`caption.close_text`).
    pub close_text: Color32,

    /// Corner radius of small marks (`shape.radius.sm`).
    pub radius_small: u8,
    /// Corner radius of fields and check boxes (`shape.radius.control`).
    pub radius_control: u8,
    /// Corner radius of cards and boxes (`shape.radius.surface`).
    pub radius_surface: u8,
    /// Corner radius of dialogs (`shape.radius.window`).
    pub radius_window: u8,
    /// Corner radius of buttons (`shape.radius.button`): 255 is a pill.
    pub radius_button: u8,

    /// Height of the bar at the top of the window (`size.bar.title`).
    pub bar_height: f32,
    /// Height of buttons and fields (`size.control.md`).
    pub control_height: f32,
    /// Height of small buttons inside rows (`size.control.sm`).
    pub control_small: f32,
    /// Height of one row of a table or list (`size.row.item`).
    pub row_height: f32,
    /// Least width of a dialog button (`size.dialog.button`).
    pub dialog_button: f32,
    /// Side of a check box (`size.icon.md`).
    pub check_size: f32,
    /// Padding inside controls (`space.pad.control`).
    pub pad_control: f32,
    /// Padding inside cards and boxes (`space.pad.regular`).
    pub pad_regular: f32,
    /// Padding inside dialogs (`space.pad.roomy`).
    pub pad_dialog: f32,
    /// Gap between things in a row (`space.gap.stack`).
    pub gap: f32,
    /// Gap between rows (`space.gap.row`).
    pub gap_row: f32,
    /// Gap between sections (`space.gap.section`).
    pub gap_section: f32,
    /// Width of thin lines (`stroke.thin`).
    pub line: f32,
    /// Width of the focus ring (`stroke.focus`).
    pub focus_width: f32,

    /// Size of small print and badges (`typography.caption`).
    pub caption: f32,
    /// Size of control labels (`typography.label`).
    pub label: f32,
    /// Size of body text (`typography.body`).
    pub body: f32,
    /// Size of card and dialog titles (`typography.title`).
    pub title: f32,
    /// Size of page headings (`typography.heading`).
    pub heading: f32,
    /// Size of large numbers (`typography.body_large` and half again).
    pub figure: f32,
    /// Size of paths and code (`typography.mono`).
    pub mono: f32,
}

fn radius(value: f32) -> u8 {
    value.round().clamp(0.0, 255.0) as u8
}

impl Palette {
    /// The palette of resolved theme tokens.
    pub fn from_tokens(tokens: &Tokens, mode: Mode, contrast: Contrast) -> Palette {
        let c = &tokens.color;
        let panel = c.surface.panel;
        let opaque = |colour: Rgba, on: Rgba| -> Rgba { over(colour, on) };
        let paint = |colour: Rgba| -> Color32 {
            let [r, g, b, _] = opaque(colour, panel).0;
            Color32::from_rgb(r, g, b)
        };
        // Text is drawn on all of these, so one ink has to read on each.
        let surfaces = [
            c.surface.panel,
            c.surface.sunken,
            c.surface.background,
            c.surface.title,
            c.surface.raised,
        ];
        let least = text_contrast_min(contrast);
        let readable = |ink: Rgba, extra: &[Rgba]| -> Color32 {
            let mut ink = opaque(ink, panel);
            // Two rounds: moving the ink for one surface can only help on
            // the others, which lie on the same side of it.
            for _ in 0..2 {
                for surface in surfaces.iter().chain(extra) {
                    ink = ensure_contrast(ink, opaque(*surface, panel), least);
                }
            }
            paint(ink)
        };
        let status = |s: &craft_theme::StatusColors| -> (Color32, Color32, Color32) {
            (readable(s.text, &[s.soft]), paint(s.soft), paint(s.border))
        };
        let (good, good_soft, good_border) = status(&c.status.good);
        let (warn, warn_soft, warn_border) = status(&c.status.warn);
        let (danger, danger_soft, danger_border) = status(&c.status.bad);
        let (info, info_soft, info_border) = status(&c.status.info);
        let on_selected = {
            let ink = ensure_contrast(
                opaque(c.text.on_selected, c.state.selected),
                opaque(c.state.selected, panel),
                least,
            );
            paint(ink)
        };
        let on_hover = paint(ensure_contrast(
            opaque(c.text.normal, panel),
            opaque(c.state.hover, panel),
            least,
        ));
        let ty = |role: TypeRole| tokens.typography.get(role).size;
        let soft_of = |index: usize| -> Rgba {
            let [r, g, b, _] = opaque(c.data.series[index], panel).0;
            // Thinner in the high-contrast form, so that even a white or
            // black symbol keeps 7:1 on its tile.
            let thin = match (mode, contrast) {
                (Mode::Dark, Contrast::High) => 36,
                (Mode::Dark, _) => 62,
                (_, Contrast::High) => 22,
                _ => 34,
            };
            over(Rgba([r, g, b, thin]), opaque(c.surface.sunken, panel))
        };
        let series: [Color32; 8] =
            std::array::from_fn(|index| readable(c.data.series[index], &[soft_of(index)]));
        let series_soft: [Color32; 8] = std::array::from_fn(|index| paint(soft_of(index)));
        let chart = readable(c.accent.text, &[]);
        let chart_quiet = if contrast == Contrast::High {
            chart
        } else {
            let [r, g, b, _] = opaque(c.accent.text, panel).0;
            let card = opaque(c.surface.sunken, panel);
            // Thinned over the card, then moved back until a bar of it is
            // still a graphic that can be seen (WCAG 2 non-text contrast).
            paint(ensure_contrast(over(Rgba([r, g, b, 170]), card), card, 3.0))
        };
        Palette {
            dark: mode == Mode::Dark,
            high_contrast: contrast == Contrast::High,
            motion: true,
            background: paint(c.surface.panel),
            surface: paint(c.surface.sunken),
            navigation: paint(c.surface.background),
            bar: paint(c.surface.title),
            raised: paint(c.surface.raised),
            control: paint(c.surface.control),
            hover: paint(c.state.hover),
            on_hover,
            pressed: paint(c.state.pressed),
            selected: paint(c.state.selected),
            on_selected,
            scrim: {
                let [r, g, b, a] = c.surface.scrim.0;
                Color32::from_rgba_unmultiplied(r, g, b, a)
            },
            ink: readable(c.text.normal, &[]),
            ink_weak: readable(c.text.muted, &[]),
            ink_disabled: paint(c.text.disabled),
            border: paint(c.line.border),
            // Rows are divided on cards too, so the line has to show on
            // their surface as well as on the page.
            divider: paint(ensure_contrast(
                ensure_contrast(opaque(c.line.divider, panel), panel, 1.25),
                opaque(c.surface.sunken, panel),
                1.25,
            )),
            control_edge: paint(c.line.control_edge),
            button_edge: paint(c.line.button_edge),
            focus: paint(c.line.focus),
            frame: paint(c.line.frame),
            accent: paint(c.surface.primary),
            accent_hover: paint(c.surface.primary_hover),
            accent_pressed: paint(c.surface.primary_pressed),
            accent_disabled: paint(c.surface.primary_disabled),
            on_accent: paint(c.text.on_primary),
            accent_ink: readable(c.accent.text, &[]),
            accent_soft: paint(c.accent.soft),
            accent_on_soft: readable(c.accent.text, &[c.accent.soft]),
            series,
            series_soft,
            chart,
            chart_quiet,
            shadow: {
                let [r, g, b, a] = c.surface.shadow.0;
                Color32::from_rgba_unmultiplied(r, g, b, a)
            },
            accent_mark: paint(c.accent.indicator),
            on_accent_mark: paint(c.text.on_accent_indicator),
            good,
            good_soft,
            good_border,
            warn,
            warn_soft,
            warn_border,
            danger,
            danger_soft,
            danger_border,
            info,
            info_soft,
            info_border,
            close_hover: paint(c.caption.close_hover),
            close_text: paint(c.caption.close_text),
            radius_small: radius(tokens.shape.radius.sm),
            radius_control: radius(tokens.shape.radius.control),
            radius_surface: radius(tokens.shape.radius.surface),
            radius_window: radius(tokens.shape.radius.window),
            radius_button: radius(tokens.shape.radius.button),
            bar_height: tokens.size.bar.title,
            control_height: tokens.size.control.md,
            control_small: tokens.size.control.sm,
            row_height: tokens.size.row.item,
            dialog_button: tokens.size.dialog.button,
            check_size: tokens.size.icon.md,
            pad_control: tokens.space.pad.control,
            pad_regular: tokens.space.pad.regular,
            pad_dialog: tokens.space.pad.roomy,
            gap: tokens.space.gap.stack,
            gap_row: tokens.space.gap.row,
            gap_section: tokens.space.gap.section,
            line: tokens.stroke.thin,
            focus_width: tokens.stroke.focus,
            caption: ty(TypeRole::Caption),
            label: ty(TypeRole::Label),
            body: ty(TypeRole::Body),
            title: ty(TypeRole::Title),
            heading: ty(TypeRole::Heading),
            figure: (ty(TypeRole::BodyLarge) * 1.4).round(),
            mono: ty(TypeRole::Mono),
        }
    }

    /// A corner radius for egui.
    pub fn corner(radius: u8) -> CornerRadius {
        CornerRadius::same(radius)
    }
}

/// The suite's default theme with CleanCraft's accent, resolved for
/// `mode` and `contrast` in the comfortable size.
fn default_palette(mode: Mode, contrast: Contrast) -> Palette {
    let defaults = app_defaults();
    // No look-up: the pair names the suite's default, which is built in.
    let (theme, _) = theme_for(&defaults.theme, mode, &defaults, &mut |_| None);
    let appearance = Appearance {
        mode,
        contrast,
        size: Size::Comfortable,
        text_size: craft_theme::TextSize::default(),
        reduced_motion: false,
    };
    let resolved = resolve_sized(
        &theme.with_accent(ACCENT_SEED),
        appearance,
        None,
        &defaults.sizes,
    );
    Palette::from_tokens(&resolved.tokens, resolved.variant_used, contrast)
}

static FALLBACK: LazyLock<Palette> =
    LazyLock::new(|| default_palette(Mode::Light, Contrast::Standard));

fn palette_store() -> Id {
    Id::unique("cleancraft-palette")
}

/// The palette of the look that is shown.
pub fn palette_of(ctx: &egui::Context) -> Palette {
    ctx.data(|data| data.get_temp::<Palette>(palette_store()))
        .unwrap_or(*FALLBACK)
}

/// The palette of the look a `Ui` is drawn in.
pub fn palette(ui: &egui::Ui) -> Palette {
    palette_of(ui.ctx())
}

/// The semibold font family.
pub fn semibold() -> FontFamily {
    FontFamily::Name(SEMIBOLD.into())
}

/// The text style of card and dialog titles.
pub fn title_style() -> TextStyle {
    TextStyle::Name("cleancraft-title".into())
}

/// The text style of emphasised body text.
pub fn strong_style() -> TextStyle {
    TextStyle::Name("cleancraft-strong".into())
}

fn stroke(width: f32, colour: Color32) -> Stroke {
    Stroke::new(width, colour)
}

fn visuals(p: &Palette) -> egui::Visuals {
    let mut v = if p.dark {
        egui::Visuals::dark()
    } else {
        egui::Visuals::light()
    };
    let control = Palette::corner(p.radius_control);
    v.dark_mode = p.dark;
    v.override_text_color = None;
    v.panel_fill = p.background;
    v.window_fill = p.raised;
    v.window_stroke = stroke(p.line, p.border);
    v.window_corner_radius = Palette::corner(p.radius_window);
    v.menu_corner_radius = Palette::corner(p.radius_surface);
    v.extreme_bg_color = p.surface;
    v.faint_bg_color = p.control;
    v.code_bg_color = p.control;
    v.hyperlink_color = p.accent_ink;
    v.warn_fg_color = p.warn;
    v.error_fg_color = p.danger;
    v.selection.bg_fill = p.selected;
    v.selection.stroke = stroke(1.0, p.on_selected);
    v.weak_text_color = Some(p.ink_weak);
    v.text_cursor.stroke = stroke(2.0, p.ink);
    let shade = if p.dark { 150 } else { 50 };
    v.window_shadow = Shadow {
        offset: [0, 10],
        blur: 32,
        spread: 0,
        color: Color32::from_black_alpha(shade),
    };
    v.popup_shadow = Shadow {
        offset: [0, 6],
        blur: 20,
        spread: 0,
        color: Color32::from_black_alpha(shade),
    };

    v.widgets.noninteractive.bg_fill = p.background;
    v.widgets.noninteractive.weak_bg_fill = p.background;
    v.widgets.noninteractive.bg_stroke = stroke(p.line, p.divider);
    v.widgets.noninteractive.fg_stroke = stroke(1.0, p.ink);
    v.widgets.noninteractive.corner_radius = control;

    // What egui draws itself are fields: drop-down boxes, text fields,
    // the headers of folding sections. Buttons and check boxes are drawn by
    // `widgets`, with the theme's own shapes.
    v.widgets.inactive.bg_fill = p.control;
    v.widgets.inactive.weak_bg_fill = p.surface;
    v.widgets.inactive.bg_stroke = stroke(p.line, p.control_edge);
    v.widgets.inactive.fg_stroke = stroke(1.0, p.ink);
    v.widgets.inactive.corner_radius = control;

    v.widgets.hovered.bg_fill = p.hover;
    v.widgets.hovered.weak_bg_fill = p.hover;
    v.widgets.hovered.bg_stroke = stroke(p.line, p.button_edge);
    v.widgets.hovered.fg_stroke = stroke(1.0, p.on_hover);
    v.widgets.hovered.corner_radius = control;
    v.widgets.hovered.expansion = 0.0;

    // egui draws a control that has the keyboard in this state: the ring.
    v.widgets.active.bg_fill = p.hover;
    v.widgets.active.weak_bg_fill = p.hover;
    v.widgets.active.bg_stroke = stroke(p.focus_width, p.focus);
    v.widgets.active.fg_stroke = stroke(1.0, p.on_hover);
    v.widgets.active.corner_radius = control;
    v.widgets.active.expansion = 0.0;

    v.widgets.open.bg_fill = p.surface;
    v.widgets.open.weak_bg_fill = p.surface;
    v.widgets.open.bg_stroke = stroke(p.line, p.button_edge);
    v.widgets.open.fg_stroke = stroke(1.0, p.ink);
    v.widgets.open.corner_radius = control;
    v
}

fn style(p: &Palette) -> egui::Style {
    let mut style = egui::Style {
        visuals: visuals(p),
        ..egui::Style::default()
    };
    if !p.motion {
        // Nothing eases in or out while Windows' animation effects are off.
        style.animation_time = 0.0;
    }
    let regular = |size: f32| FontId::new(size, FontFamily::Proportional);
    let strong = |size: f32| FontId::new(size, semibold());
    style.text_styles = [
        (TextStyle::Small, regular(p.caption)),
        (TextStyle::Body, regular(p.body)),
        (TextStyle::Button, regular(p.label)),
        (TextStyle::Heading, strong(p.heading)),
        (
            TextStyle::Monospace,
            FontId::new(p.mono - 1.0, FontFamily::Monospace),
        ),
        (title_style(), strong(p.title)),
        (strong_style(), strong(p.body)),
    ]
    .into();
    style.spacing.item_spacing = Vec2::new(p.gap, p.gap_row);
    style.spacing.button_padding = Vec2::new(p.pad_regular, 5.0);
    style.spacing.interact_size = Vec2::new(40.0, p.control_height);
    style.spacing.icon_width = p.check_size;
    style.spacing.icon_width_inner = p.check_size - 8.0;
    style.spacing.combo_width = 150.0;
    style.spacing.menu_margin = egui::Margin::same(6);
    style.spacing.window_margin = egui::Margin::same(p.pad_dialog.round() as i8);
    style.spacing.scroll.floating = false;
    style.spacing.scroll.bar_width = 10.0;
    // The handle takes the colour of a control, not of text.
    style.spacing.scroll.foreground_color = false;
    style
}

/// The fonts: Inter, the interface face of the ArtCraft apps, before
/// egui's own faces, which stay as fall-backs for signs Inter has not.
fn fonts() -> FontDefinitions {
    let mut fonts = FontDefinitions::default();
    fonts.font_data.insert(
        String::from("Inter-Regular"),
        Arc::new(FontData::from_static(INTER_REGULAR)),
    );
    fonts.font_data.insert(
        String::from("Inter-SemiBold"),
        Arc::new(FontData::from_static(INTER_SEMIBOLD)),
    );
    let mut regular = vec![String::from("Inter-Regular")];
    let mut semibold_chain = vec![String::from("Inter-SemiBold")];
    if let Some(chain) = fonts.families.get(&FontFamily::Proportional) {
        regular.extend(chain.iter().cloned());
        semibold_chain.extend(chain.iter().cloned());
    }
    fonts.families.insert(FontFamily::Proportional, regular);
    fonts.families.insert(semibold(), semibold_chain);
    fonts
}

/// What CleanCraft shows when nothing is chosen for the suite.
fn app_defaults() -> AppDefaults {
    AppDefaults {
        theme: ThemePair::same(ThemeId::suite_default()),
        mode: ModeChoice::System,
        size: Size::Comfortable,
        sizes: AppSizes::default(),
        set: ComponentSet::default(),
    }
}

/// What the last applied look was made from.
#[derive(Debug, Clone, PartialEq)]
struct Shown {
    selection: Selection,
    mode: Mode,
    contrast: Contrast,
    motion: bool,
    generation: u64,
}

/// What Windows says about the two accessibility settings the look follows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WindowsLook {
    /// A contrast theme is turned on.
    pub high_contrast: bool,
    /// "Animation effects" are on.
    pub animation_effects: bool,
}

/// Whether anything may move: the suite's choice decides, and where that
/// choice follows the system, Windows' "Animation effects" do.
fn motion_allowed(choice: MotionChoice, windows_animation_effects: bool) -> bool {
    !choice.reduced(Some(!windows_animation_effects))
}

/// Keeps the look current: follows the suite's theme choice, CleanCraft's
/// own theme setting, and what Windows reports (light or dark, contrast,
/// animation effects).
pub struct Theming {
    client: SuiteClient,
    app: Option<AppId>,
    defaults: AppDefaults,
    shown: Option<Shown>,
    /// A contrast that is shown whatever Windows reports (page renders).
    pub forced_contrast: Option<Contrast>,
    /// Set to decide whether things move instead of asking Windows (the
    /// page renders show the finished state of everything).
    pub forced_motion: Option<bool>,
    /// Set to use these answers instead of asking Windows: a test or a
    /// page render must come out the same on every PC.
    pub fixed_windows: Option<WindowsLook>,
    windows_motion: Option<(Instant, bool)>,
    windows_contrast: Option<(Instant, bool)>,
}

impl Theming {
    /// Installs the fonts and prepares the look. With `follow_suite`, the
    /// theme choice of the ArtCraft apps on this PC is read and followed
    /// while the window is open (a small local file, checked twice a
    /// second by `craft-theme-store`); without, only the built-in themes
    /// are used and no file is read (demo mode, tests, page renders).
    pub fn new(ctx: &egui::Context, follow_suite: bool) -> Theming {
        ctx.set_fonts(fonts());
        let client = if follow_suite {
            let wake = ctx.clone();
            SuiteClient::new(SuiteWatch::open(
                &SuiteDir::resolve(false),
                StoreOptions::new(concat!("CleanCraft ", env!("CARGO_PKG_VERSION"))),
                move || wake.request_repaint(),
            ))
        } else {
            SuiteClient::memory()
        };
        Theming {
            client,
            app: AppId::parse(APP_ID).ok(),
            defaults: app_defaults(),
            shown: None,
            forced_contrast: None,
            forced_motion: None,
            fixed_windows: None,
            windows_motion: None,
            windows_contrast: None,
        }
    }

    /// True when Windows has a contrast theme turned on; asked once a
    /// second at most.
    fn windows_high_contrast(&mut self) -> bool {
        if let Some(fixed) = self.fixed_windows {
            return fixed.high_contrast;
        }
        let now = Instant::now();
        if let Some((asked, answer)) = self.windows_contrast
            && now.duration_since(asked) < Duration::from_secs(1)
        {
            return answer;
        }
        let answer = crate::engine::win::sys::high_contrast();
        self.windows_contrast = Some((now, answer));
        answer
    }

    /// True while Windows' "Animation effects" are on; asked once a second
    /// at most.
    fn windows_animation_effects(&mut self) -> bool {
        if let Some(fixed) = self.fixed_windows {
            return fixed.animation_effects;
        }
        let now = Instant::now();
        if let Some((asked, answer)) = self.windows_motion
            && now.duration_since(asked) < Duration::from_secs(1)
        {
            return answer;
        }
        let answer = crate::engine::win::sys::animation_effects();
        self.windows_motion = Some((now, answer));
        answer
    }

    /// Applies the look for `setting` if anything it is made from changed.
    /// Call once at the start of every frame. Returns true when the look
    /// changed.
    pub fn update(&mut self, ctx: &egui::Context, setting: ThemeSetting) -> bool {
        self.client.sync();
        let scope = match &self.app {
            Some(app) => Scope::App(app.clone()),
            None => Scope::Suite,
        };
        let mut selection = self.client.shown(&scope).with_defaults(&self.defaults);
        // CleanCraft's own setting decides between light and dark; "Follow
        // Windows" leaves it to the suite's choice, which is Windows' own
        // unless the user set the ArtCraft apps to one of the two.
        match setting {
            ThemeSetting::System => {}
            ThemeSetting::Light => selection.mode = ModeChoice::Light,
            ThemeSetting::Dark => selection.mode = ModeChoice::Dark,
        }
        let system = SystemAppearance {
            mode: ctx.system_theme().map(|theme| match theme {
                egui::Theme::Dark => Mode::Dark,
                egui::Theme::Light => Mode::Light,
            }),
            contrast: None,
            reduced_motion: None,
        };
        let mode = match selection.mode {
            ModeChoice::Light => Mode::Light,
            ModeChoice::Dark => Mode::Dark,
            ModeChoice::System => system.mode.unwrap_or(Mode::Light),
        };
        let contrast = match (self.forced_contrast, selection.contrast) {
            (Some(forced), _) => forced,
            (None, ContrastChoice::Standard) => Contrast::Standard,
            (None, ContrastChoice::High) => Contrast::High,
            (None, ContrastChoice::System) => {
                if self.windows_high_contrast() {
                    Contrast::High
                } else {
                    Contrast::Standard
                }
            }
        };
        let motion = match self.forced_motion {
            Some(forced) => forced,
            None => {
                let effects = self.windows_animation_effects();
                motion_allowed(selection.motion, effects)
            }
        };
        let shown = Shown {
            selection,
            mode,
            contrast,
            motion,
            generation: self.client.snapshot().generation,
        };
        if self.shown.as_ref() == Some(&shown) {
            return false;
        }
        let client = &self.client;
        let (theme, _unknown): (ThemeDef, _) =
            theme_for(&shown.selection.theme, mode, &self.defaults, &mut |id| {
                client.theme(id)
            });
        let appearance = Appearance {
            mode,
            contrast,
            size: shown.selection.size,
            text_size: shown.selection.text_size,
            reduced_motion: !motion,
        };
        let resolved = resolve_sized(
            &theme.with_accent(ACCENT_SEED),
            appearance,
            self.app.as_ref(),
            &self.defaults.sizes,
        );
        // A theme with one variant only shows that one in both modes.
        let mut palette = Palette::from_tokens(&resolved.tokens, resolved.variant_used, contrast);
        palette.motion = motion;
        let egui_theme = if palette.dark {
            egui::Theme::Dark
        } else {
            egui::Theme::Light
        };
        // Both of egui's styles get the look: which of the two egui takes
        // for a frame is settled when the frame starts, and the look is
        // this module's to decide, not egui's.
        let look = style(&palette);
        ctx.set_style_of(egui::Theme::Light, look.clone());
        ctx.set_style_of(egui::Theme::Dark, look);
        ctx.set_theme(egui_theme);
        ctx.data_mut(|data| data.insert_temp(palette_store(), palette));
        self.shown = Some(shown);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use craft_theme::{TextSize, contrast_ratio};

    fn ratio(a: Color32, b: Color32) -> f64 {
        contrast_ratio(Rgba::from(a), Rgba::from(b))
    }

    fn appearances() -> Vec<(Mode, Contrast)> {
        vec![
            (Mode::Light, Contrast::Standard),
            (Mode::Light, Contrast::High),
            (Mode::Dark, Contrast::Standard),
            (Mode::Dark, Contrast::High),
        ]
    }

    /// Text keeps the 4.5:1 contrast of WCAG 2 level AA (7:1 in the
    /// high-contrast form) against every surface it is drawn on, in every
    /// built-in suite theme with CleanCraft's accent, light and dark.
    #[test]
    fn text_is_readable_in_every_built_in_theme() {
        for theme in craft_theme::builtins() {
            let theme = theme.with_accent(ACCENT_SEED);
            for (mode, contrast) in appearances() {
                let appearance = Appearance {
                    mode,
                    contrast,
                    size: Size::Comfortable,
                    text_size: TextSize::default(),
                    reduced_motion: false,
                };
                let resolved = resolve_sized(&theme, appearance, None, &AppSizes::default());
                let p = Palette::from_tokens(&resolved.tokens, resolved.variant_used, contrast);
                let least = text_contrast_min(contrast) - 0.05;
                let name = format!("{} {mode:?} {contrast:?}", theme.id.as_str());
                for surface in [p.background, p.surface, p.navigation, p.bar, p.raised] {
                    for (what, ink) in [
                        ("ink", p.ink),
                        ("weak", p.ink_weak),
                        ("accent", p.accent_ink),
                        ("good", p.good),
                        ("warn", p.warn),
                        ("danger", p.danger),
                        ("info", p.info),
                    ] {
                        assert!(
                            ratio(ink, surface) >= least,
                            "{name}: {what} {ink:?} on {surface:?} is {:.2}",
                            ratio(ink, surface)
                        );
                    }
                }
                for (what, ink, fill) in [
                    ("good box", p.good, p.good_soft),
                    ("warn box", p.warn, p.warn_soft),
                    ("danger box", p.danger, p.danger_soft),
                    ("info box", p.info, p.info_soft),
                    ("selected entry", p.on_selected, p.selected),
                    ("hovered row", p.on_hover, p.hover),
                ] {
                    assert!(
                        ratio(ink, fill) >= least,
                        "{name}: {what} {ink:?} on {fill:?} is {:.2}",
                        ratio(ink, fill)
                    );
                }
                assert!(
                    ratio(p.on_accent, p.accent) >= 4.45,
                    "{name}: main button {:.2}",
                    ratio(p.on_accent, p.accent)
                );
            }
        }
    }

    /// The tints of the symbol tiles, of the bars and of the chart: each
    /// reads as text (4.5:1, or 7:1 in the high-contrast form) on its own
    /// soft tile and on every surface it is drawn on, the accent reads on
    /// its soft fill (the selected navigation entry, the accent tiles), the
    /// quiet tile reads too, and a tint is a mark of its own: in the
    /// standard form no two of the eight are the same colour.
    #[test]
    fn the_tints_of_tiles_and_bars_are_readable_in_every_built_in_theme() {
        for theme in craft_theme::builtins() {
            let theme = theme.with_accent(ACCENT_SEED);
            for (mode, contrast) in appearances() {
                let appearance = Appearance {
                    mode,
                    contrast,
                    size: Size::Comfortable,
                    text_size: TextSize::default(),
                    reduced_motion: false,
                };
                let resolved = resolve_sized(&theme, appearance, None, &AppSizes::default());
                let p = Palette::from_tokens(&resolved.tokens, resolved.variant_used, contrast);
                let least = text_contrast_min(contrast) - 0.05;
                let name = format!("{} {mode:?} {contrast:?}", theme.id.as_str());
                for index in 0..p.series.len() {
                    let ink = p.series[index];
                    let soft = p.series_soft[index];
                    for (what, under) in [
                        ("its tile", soft),
                        ("card", p.surface),
                        ("page", p.background),
                        ("raised", p.raised),
                        ("navigation", p.navigation),
                    ] {
                        assert!(
                            ratio(ink, under) >= least,
                            "{name}: tint {index} {ink:?} on {what} {under:?} is {:.2}",
                            ratio(ink, under)
                        );
                    }
                }
                assert!(
                    ratio(p.accent_on_soft, p.accent_soft) >= least,
                    "{name}: accent on its soft fill is {:.2}",
                    ratio(p.accent_on_soft, p.accent_soft)
                );
                // The quiet tile: weak ink on the page colour.
                assert!(
                    ratio(p.ink_weak, p.background) >= least,
                    "{name}: quiet tile is {:.2}",
                    ratio(p.ink_weak, p.background)
                );
                // The chart's bars are graphics: 3:1 against the card
                // (WCAG 2 non-text contrast), the quieter months too.
                for (what, bar) in [("month", p.chart), ("earlier month", p.chart_quiet)] {
                    assert!(
                        ratio(bar, p.surface) >= 2.95,
                        "{name}: bar of the {what} {bar:?} on the card is {:.2}",
                        ratio(bar, p.surface)
                    );
                }
                if contrast == Contrast::Standard {
                    for a in 0..p.series.len() {
                        for b in (a + 1)..p.series.len() {
                            assert_ne!(
                                p.series[a], p.series[b],
                                "{name}: tints {a} and {b} are the same colour"
                            );
                        }
                    }
                }
            }
        }
    }

    /// Prints the colours of tiles, bars and chart in the default theme,
    /// for the table in `docs/ui-notes.md`.
    #[test]
    #[ignore = "prints colours for a reader; checks nothing"]
    fn show_the_tints_of_the_default_theme() {
        let hex = |c: Color32| format!("#{:02X}{:02X}{:02X}", c.r(), c.g(), c.b());
        for mode in [Mode::Light, Mode::Dark] {
            let p = default_palette(mode, Contrast::Standard);
            println!("{mode:?}");
            for index in 0..p.series.len() {
                println!(
                    "  tint {index}: {} on {}",
                    hex(p.series[index]),
                    hex(p.series_soft[index])
                );
            }
            println!(
                "  accent tile: {} on {}",
                hex(p.accent_on_soft),
                hex(p.accent_soft)
            );
            println!("  chart: {} and {}", hex(p.chart), hex(p.chart_quiet));
            println!("  divider: {}", hex(p.divider));
        }
    }

    /// The thin lines between rows can be seen on the card and on the page
    /// in the default theme, light and dark (they carry no meaning; the
    /// rows are told apart by their text).
    #[test]
    fn the_lines_between_rows_can_be_seen() {
        for mode in [Mode::Light, Mode::Dark] {
            let p = default_palette(mode, Contrast::Standard);
            for under in [p.surface, p.background] {
                assert!(
                    ratio(p.divider, under) >= 1.24,
                    "{mode:?}: divider {:?} on {under:?} is {:.2}",
                    p.divider,
                    ratio(p.divider, under)
                );
            }
        }
    }

    /// The documented accent values are the ones the default theme gives.
    #[test]
    fn the_documented_accent_colours_are_the_resolved_ones() {
        let light = default_palette(Mode::Light, Contrast::Standard);
        let dark = default_palette(Mode::Dark, Contrast::Standard);
        assert_eq!(light.accent, ACCENT);
        assert_eq!(light.accent_ink, ACCENT_INK_LIGHT);
        assert_eq!(dark.accent_ink, ACCENT_INK_DARK);
        assert!(!light.dark && dark.dark);
    }

    /// CleanCraft's name is one the theme model accepts, so a theme's
    /// overrides for it and a choice for it alone can apply.
    #[test]
    fn the_app_id_is_valid() {
        assert!(AppId::parse(APP_ID).is_ok());
    }

    /// A Windows with no contrast theme and with animation effects: the
    /// state the built-in palettes are made for. No test asks the PC it
    /// runs on.
    const PLAIN_WINDOWS: WindowsLook = WindowsLook {
        high_contrast: false,
        animation_effects: true,
    };

    fn theming_on(ctx: &egui::Context, windows: WindowsLook) -> Theming {
        let mut theming = Theming::new(ctx, false);
        theming.fixed_windows = Some(windows);
        theming
    }

    /// Without a suite choice the look is the suite's default theme, and
    /// CleanCraft's own setting picks light or dark.
    #[test]
    fn the_theme_setting_picks_light_or_dark() {
        let ctx = egui::Context::default();
        let mut theming = theming_on(&ctx, PLAIN_WINDOWS);
        assert!(theming.update(&ctx, ThemeSetting::Dark));
        assert!(palette_of(&ctx).dark);
        assert_eq!(
            palette_of(&ctx),
            default_palette(Mode::Dark, Contrast::Standard)
        );
        assert!(!theming.update(&ctx, ThemeSetting::Dark), "nothing changed");
        assert!(theming.update(&ctx, ThemeSetting::Light));
        assert!(!palette_of(&ctx).dark);
        assert_eq!(
            palette_of(&ctx),
            default_palette(Mode::Light, Contrast::Standard)
        );
        theming.forced_contrast = Some(Contrast::High);
        assert!(theming.update(&ctx, ThemeSetting::Light));
        assert!(palette_of(&ctx).high_contrast);
        assert_eq!(
            palette_of(&ctx),
            default_palette(Mode::Light, Contrast::High)
        );
    }

    /// Windows' "Animation effects" reach the palette and egui's own
    /// easing, in both states, and change nothing else of the look.
    #[test]
    fn windows_animation_effects_decide_whether_anything_moves() {
        for (mode, setting) in [
            (Mode::Light, ThemeSetting::Light),
            (Mode::Dark, ThemeSetting::Dark),
        ] {
            let still = Palette {
                motion: false,
                ..default_palette(mode, Contrast::Standard)
            };
            let moving = default_palette(mode, Contrast::Standard);
            assert!(moving.motion, "the built-in palette moves");

            let ctx = egui::Context::default();
            let mut theming = theming_on(
                &ctx,
                WindowsLook {
                    animation_effects: false,
                    ..PLAIN_WINDOWS
                },
            );
            assert!(theming.update(&ctx, setting));
            assert_eq!(palette_of(&ctx), still, "effects off: only motion differs");
            assert_eq!(ctx.global_style().animation_time, 0.0);

            // Turned on while the window is open: the look follows.
            theming.fixed_windows = Some(PLAIN_WINDOWS);
            assert!(theming.update(&ctx, setting));
            assert_eq!(palette_of(&ctx), moving);
            assert!(ctx.global_style().animation_time > 0.0);
            assert!(!theming.update(&ctx, setting), "nothing changed");

            // And off again.
            theming.fixed_windows = Some(WindowsLook {
                animation_effects: false,
                ..PLAIN_WINDOWS
            });
            assert!(theming.update(&ctx, setting));
            assert_eq!(palette_of(&ctx), still);
            assert_eq!(ctx.global_style().animation_time, 0.0);
        }
    }

    /// A fixed answer (page renders, tests) wins over Windows either way.
    #[test]
    fn a_forced_motion_wins_over_windows() {
        for (effects, forced) in [(true, false), (false, true)] {
            let ctx = egui::Context::default();
            let mut theming = theming_on(
                &ctx,
                WindowsLook {
                    animation_effects: effects,
                    ..PLAIN_WINDOWS
                },
            );
            theming.forced_motion = Some(forced);
            theming.update(&ctx, ThemeSetting::Light);
            assert_eq!(palette_of(&ctx).motion, forced);
            assert_eq!(ctx.global_style().animation_time > 0.0, forced);
        }
    }

    /// The suite's motion choice: "reduced", "off" and "full" decide
    /// by themselves, "follow the system" takes Windows' setting.
    #[test]
    fn the_motion_choice_of_the_suite_and_windows() {
        assert!(motion_allowed(MotionChoice::System, true));
        assert!(!motion_allowed(MotionChoice::System, false));
        for effects in [true, false] {
            assert!(!motion_allowed(MotionChoice::Reduced, effects));
            assert!(!motion_allowed(MotionChoice::Off, effects));
            assert!(motion_allowed(MotionChoice::Full, effects));
        }
    }

    /// A contrast theme of Windows gives the high-contrast look, and its
    /// absence the standard one.
    #[test]
    fn a_contrast_theme_of_windows_gives_the_high_contrast_look() {
        let ctx = egui::Context::default();
        let mut theming = theming_on(
            &ctx,
            WindowsLook {
                high_contrast: true,
                ..PLAIN_WINDOWS
            },
        );
        assert!(theming.update(&ctx, ThemeSetting::Dark));
        assert_eq!(
            palette_of(&ctx),
            default_palette(Mode::Dark, Contrast::High)
        );
        theming.fixed_windows = Some(PLAIN_WINDOWS);
        assert!(theming.update(&ctx, ThemeSetting::Dark));
        assert_eq!(
            palette_of(&ctx),
            default_palette(Mode::Dark, Contrast::Standard)
        );
    }
}
