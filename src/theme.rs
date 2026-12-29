use egui::*;
use std::cell::Cell;
use std::sync::Arc;
thread_local! {
 static DARK:Cell<bool>=const {Cell::new(false)};
 static EN:Cell<bool>=const {Cell::new(false)};
}
pub fn dark() -> bool {
    DARK.get()
}
pub fn english() -> bool {
    EN.get()
}
pub fn tr<'a>(zh: &'a str, en: &'a str) -> &'a str {
    if english() {
        en
    } else {
        zh
    }
}
pub fn app_name() -> &'static str {
    "TianMark"
}
pub fn window_title() -> String {
    format!("{} · Markdown", app_name())
}
pub fn palette(a: [u8; 3], b: [u8; 3]) -> Color32 {
    let [r, g, b] = if dark() { b } else { a };
    Color32::from_rgb(r, g, b)
}
pub fn ink() -> Color32 {
    palette([24, 26, 28], [241, 243, 244])
}
pub fn body_color() -> Color32 {
    palette([41, 45, 48], [218, 222, 225])
}
pub fn gray() -> Color32 {
    palette([72, 81, 85], [189, 198, 203])
}
pub fn muted() -> Color32 {
    palette([101, 113, 118], [158, 169, 174])
}
pub fn blue() -> Color32 {
    palette([9, 106, 201], [117, 185, 255])
}
pub fn tint() -> Color32 {
    palette([225, 240, 253], [37, 62, 84])
}
pub fn paper() -> Color32 {
    palette([251, 251, 251], [30, 33, 36])
}
pub fn bg() -> Color32 {
    palette([240, 242, 243], [41, 46, 50])
}
pub fn rail() -> Color32 {
    palette([241, 248, 250], [22, 29, 33])
}
pub fn line() -> Color32 {
    palette([228, 232, 234], [54, 62, 67])
}
pub fn selected() -> Color32 {
    palette([227, 236, 240], [47, 59, 65])
}
pub fn surface() -> Color32 {
    palette([255, 255, 255], [38, 43, 47])
}
pub const WHITE: Color32 = Color32::WHITE;
pub fn logo_image() -> ColorImage {
    static LOGO: std::sync::OnceLock<ColorImage> = std::sync::OnceLock::new();
    LOGO.get_or_init(|| {
        let png = image::load_from_memory(include_bytes!("../assets/window.png"))
            .unwrap()
            .into_rgba8();
        ColorImage::from_rgba_unmultiplied([96, 96], &png)
    })
    .clone()
}
pub fn bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("bold".into()))
}
pub fn font(size: f32) -> FontId {
    FontId::proportional(size)
}
pub fn setup(ctx: &Context) {
    let mut fonts = FontDefinitions::default();
    let dir = std::path::PathBuf::from(std::env::var_os("WINDIR").unwrap_or("C:\\Windows".into()))
        .join("Fonts");
    // System font files are mapped read-only, shared for the lifetime of the process.
    static REGULAR: std::sync::OnceLock<memmap2::Mmap> = std::sync::OnceLock::new();
    static HEAVY: std::sync::OnceLock<memmap2::Mmap> = std::sync::OnceLock::new();
    for (slot, key, paths) in [
        (
            &REGULAR,
            "regular",
            [
                "MiSans-Regular.ttf",
                "HarmonyOS_Sans_SC_Regular.ttf",
                "msyh.ttc",
                "Deng.ttf",
            ],
        ),
        (
            &HEAVY,
            "heavy",
            [
                "MiSans-Bold.ttf",
                "HarmonyOS_Sans_SC_Bold.ttf",
                "msyhbd.ttc",
                "Dengb.ttf",
            ],
        ),
    ] {
        if slot.get().is_none() {
            if let Some(mapped) = paths.iter().find_map(|p| {
                let file = std::fs::File::open(dir.join(p)).ok()?;
                unsafe { memmap2::Mmap::map(&file).ok() }
            }) {
                let _ = slot.set(mapped);
            }
        }
        if let Some(bytes) = slot.get() {
            fonts
                .font_data
                .insert(key.into(), Arc::new(FontData::from_static(bytes)));
        }
    }
    if fonts.font_data.contains_key("regular") {
        fonts
            .families
            .get_mut(&FontFamily::Proportional)
            .unwrap()
            .insert(0, "regular".into());
        fonts
            .families
            .get_mut(&FontFamily::Monospace)
            .unwrap()
            .push("regular".into());
    }
    let mut names = fonts.families[&FontFamily::Proportional].clone();
    if fonts.font_data.contains_key("heavy") {
        names.insert(0, "heavy".into())
    }
    fonts.families.insert(bold(16.).family, names);
    ctx.set_fonts(fonts);
    apply(ctx, false, false);
}
pub fn apply(ctx: &Context, night: bool, en: bool) {
    DARK.set(night);
    EN.set(en);
    let mut style = Style {
        visuals: if dark() {
            Visuals::dark()
        } else {
            Visuals::light()
        },
        ..Default::default()
    };
    style.visuals.override_text_color = Some(ink());
    style.visuals.panel_fill = rail();
    style.interaction.resize_grab_radius_side = 6.;
    style.visuals.faint_bg_color = bg();
    style.visuals.extreme_bg_color = surface();
    style.visuals.window_stroke = Stroke::new(1_f32, line());
    style.visuals.widgets.noninteractive.bg_stroke = Stroke::new(1_f32, line());
    style.visuals.widgets.noninteractive.fg_stroke = Stroke::new(1_f32, gray());
    style.visuals.widgets.inactive.weak_bg_fill = bg();
    style.visuals.widgets.hovered.weak_bg_fill = selected();
    style.visuals.widgets.hovered.bg_stroke = Stroke::new(1_f32, line());
    style.visuals.widgets.hovered.fg_stroke = Stroke::new(1.5_f32, blue().gamma_multiply(0.72));
    style.visuals.widgets.active.fg_stroke = Stroke::new(2_f32, blue());
    style.visuals.widgets.active.weak_bg_fill = tint();
    style.visuals.hyperlink_color = blue();
    style.visuals.text_cursor.stroke = Stroke::new(1.45_f32, blue());
    style.visuals.text_cursor.on_duration = 0.65;
    style.visuals.text_cursor.off_duration = 0.4;
    style.visuals.text_cursor.blink = ctx.style().visuals.text_cursor.blink;
    style.visuals.window_shadow = Shadow {
        offset: [0, 7],
        blur: 26,
        spread: 0,
        color: Color32::from_black_alpha(if night { 85 } else { 26 }),
    };
    style.visuals.popup_shadow = style.visuals.window_shadow;
    style.visuals.window_fill = paper();
    style.visuals.selection.bg_fill = palette([194, 225, 252], [46, 83, 117]);
    style.visuals.selection.stroke = Stroke::new(1.5_f32, blue());
    style.spacing.item_spacing = vec2(6., 5.);
    style.spacing.button_padding = vec2(12., 7.);
    style.text_styles.insert(TextStyle::Body, font(15.));
    style.text_styles.insert(TextStyle::Button, font(14.));
    style.visuals.window_corner_radius = 16.into();
    ctx.set_style(style);
}

#[derive(Clone, Copy)]
pub enum Icon {
    Book,
    Panel,
    File,
    Add,
    Folder,
    Pen,
    Split,
    Search,
    Save,
    Lock,
    List,
    More,
    Check,
    Clock,
    Close,
    Up,
    Down,
    Settings,
}
pub fn draw(p: &Painter, mid: Pos2, icon: Icon, size: f32, c: Color32) {
    use Icon::*;
    let pt = |x: f32, y: f32| mid + vec2(x - 12., y - 12.) * (size / 24.);
    let s = Stroke::new(size * 0.078, c);
    let line = |coords: &[(f32, f32)]| {
        p.add(Shape::line(
            coords.iter().map(|&(x, y)| pt(x, y)).collect(),
            s,
        ));
    };
    let rect = |x, y, x1, y1| {
        p.rect_stroke(
            Rect::from_min_max(pt(x, y), pt(x1, y1)),
            2,
            s,
            StrokeKind::Middle,
        );
    };
    match icon {
        Settings => {
            p.circle_stroke(mid, size * 0.145, s);
            let mut edge = Vec::new();
            for i in 0..=32 {
                let radius = if matches!(i % 4, 1 | 2) { 0.44 } else { 0.34 };
                edge.push(
                    mid + Vec2::angled(i as f32 * std::f32::consts::TAU / 32.) * size * radius,
                );
            }
            p.add(Shape::line(edge, s));
        }
        Book => {
            line(&[
                (12., 6.),
                (8., 4.),
                (2., 4.),
                (2., 19.),
                (8., 19.),
                (12., 21.),
                (16., 19.),
                (22., 19.),
                (22., 4.),
                (16., 4.),
                (12., 6.),
                (12., 21.),
            ]);
        }
        Panel | Split => {
            rect(2., 3., 22., 21.);
            let x = if matches!(icon, Panel) { 9. } else { 12. };
            line(&[(x, 3.), (x, 21.)]);
        }
        File | Add => {
            line(&[
                (5., 2.),
                (14., 2.),
                (20., 8.),
                (20., 22.),
                (5., 22.),
                (5., 2.),
                (7., 2.),
            ]);
            line(&[(14., 2.), (14., 8.), (20., 8.)]);
            line(&[(9., 14.), (16., 14.)]);
            if matches!(icon, Add) {
                line(&[(12.5, 10.5), (12.5, 17.5)]);
            } else {
                line(&[(9., 18.), (15., 18.)]);
            }
        }
        Folder => {
            line(&[
                (2., 10.),
                (2., 5.),
                (9., 5.),
                (11., 7.),
                (20., 7.),
                (20., 10.),
            ]);
            line(&[(2., 10.), (22., 10.), (20., 20.), (3., 20.), (2., 10.)]);
        }
        Pen => {
            line(&[
                (3., 21.),
                (4., 16.),
                (17., 3.),
                (21., 7.),
                (8., 20.),
                (3., 21.),
            ]);
            line(&[(14., 6.), (18., 10.)]);
        }
        Save => {
            line(&[
                (3., 3.),
                (16., 3.),
                (21., 8.),
                (21., 21.),
                (3., 21.),
                (3., 3.),
                (5., 3.),
            ]);
            line(&[(8., 3.), (8., 9.), (15., 9.), (15., 3.)]);
            rect(7., 14., 17., 21.);
        }
        Search => {
            p.circle_stroke(pt(10., 10.), size * 0.30, s);
            line(&[(15., 15.), (21., 21.)]);
        }
        Lock => {
            rect(4., 10., 20., 21.);
            line(&[
                (7., 10.),
                (7., 6.),
                (9., 3.),
                (15., 3.),
                (17., 6.),
                (17., 10.),
            ]);
            line(&[(12., 14.), (12., 17.)]);
        }
        Clock => {
            p.circle_stroke(mid, size * 0.39, s);
            line(&[(12., 6.), (12., 12.), (16., 14.)]);
        }
        List => {
            for y in [6., 12., 18.] {
                line(&[(8., y), (21., y)]);
                p.circle_filled(pt(3., y), 1.4, c);
            }
        }
        Check => line(&[(4., 12.), (10., 18.), (21., 6.)]),
        More => {
            for x in [5., 12., 19.] {
                p.circle_filled(pt(x, 12.), size * 0.09, c);
            }
        }
        Close => {
            line(&[(6., 6.), (18., 18.)]);
            line(&[(18., 6.), (6., 18.)]);
        }
        Up => line(&[(5., 15.), (12., 8.), (19., 15.)]),
        Down => line(&[(5., 9.), (12., 16.), (19., 9.)]),
    }
}

pub fn button(
    ui: &mut Ui,
    icon: Option<Icon>,
    label: &str,
    width: f32,
    active: bool,
    tip: &str,
) -> bool {
    let (r, resp) = ui.allocate_exact_size(vec2(width, 34.), Sense::click());
    let hover = resp.hovered();
    let p = ui.painter();
    let color = if active {
        blue()
    } else if hover {
        ink()
    } else {
        gray()
    };
    if hover || active {
        p.rect_filled(
            r,
            7,
            if active {
                tint()
            } else {
                line().gamma_multiply(0.52)
            },
        );
    }
    let offset = if icon.is_some() && !label.is_empty() {
        12.
    } else {
        0.
    };
    if let Some(ic) = icon {
        draw(
            p,
            r.center()
                - vec2(
                    if offset == 0. {
                        0.
                    } else {
                        p.layout_no_wrap(label.to_string(), font(14.), color)
                            .size()
                            .x
                            / 2.
                            + 3.
                    },
                    0.,
                ),
            ic,
            18.,
            color,
        );
    }
    if !label.is_empty() {
        p.text(
            r.center() + vec2(offset, 0.),
            Align2::CENTER_CENTER,
            label,
            if active { bold(14.) } else { font(14.) },
            color,
        );
    }
    resp.on_hover_cursor(CursorIcon::PointingHand)
        .on_hover_text(tip)
        .clicked()
}

pub fn label(ui: &mut Ui, s: &str, size: f32, color: Color32) {
    ui.add(Label::new(RichText::new(s).font(bold(size)).color(color)).truncate());
}
pub fn panel() -> Frame {
    Frame::new().fill(paper()).corner_radius(22).shadow(Shadow {
        offset: [0, 4],
        blur: 14,
        spread: 0,
        color: Color32::from_black_alpha(14),
    })
}
