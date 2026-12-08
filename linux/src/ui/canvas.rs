//! Cairo + PangoCairo drawing abstraction used for both the live GTK4 details card
//! and headless PNG snapshots (`--snapshot`).

use cairo::{Context, Format, ImageSurface, LineCap, LineJoin, LinearGradient, RadialGradient};
use gtk4::pango;
use std::f64::consts::{FRAC_PI_2, TAU};
use std::path::Path;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rgba(pub f32, pub f32, pub f32, pub f32);

impl Rgba {
    pub const fn hex(rgb: u32, a: f32) -> Rgba {
        Rgba(
            ((rgb >> 16) & 255) as f32 / 255.0,
            ((rgb >> 8) & 255) as f32 / 255.0,
            (rgb & 255) as f32 / 255.0,
            a,
        )
    }

    pub const fn alpha(self, a: f32) -> Rgba {
        Rgba(self.0, self.1, self.2, self.3 * a)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Align {
    Left,
    Center,
    Right,
}

#[derive(Clone)]
pub enum Brush {
    Solid(Rgba),
    Linear {
        x0: f64,
        y0: f64,
        x1: f64,
        y1: f64,
        stops: Vec<(f64, Rgba)>,
    },
    Radial {
        cx: f64,
        cy: f64,
        rx: f64,
        ry: f64,
        stops: Vec<(f64, Rgba)>,
    },
}

fn pango_weight(w: u32) -> pango::Weight {
    match w {
        0..=449 => pango::Weight::Normal,
        450..=549 => pango::Weight::Medium,
        550..=674 => pango::Weight::Semibold,
        675..=749 => pango::Weight::Bold,
        _ => pango::Weight::Ultrabold,
    }
}

fn make_font_desc(px: f32, weight: u32) -> pango::FontDescription {
    let mut fd = pango::FontDescription::new();
    fd.set_family("Sans");
    fd.set_weight(pango_weight(weight));
    // Pango absolute size takes device pixels * pango::SCALE (1024).
    fd.set_absolute_size((px as f64) * (pango::SCALE as f64));
    fd
}

pub struct Canvas<'a> {
    pub cr: &'a Context,
    pub alpha: f32,
}

impl<'a> Canvas<'a> {
    pub fn new(cr: &'a Context) -> Canvas<'a> {
        // Explicit crisp font options so fractional and HiDPI renders never look soft.
        if let Ok(mut fo) = cairo::FontOptions::new() {
            fo.set_antialias(cairo::Antialias::Gray);
            fo.set_hint_style(cairo::HintStyle::Slight);
            fo.set_hint_metrics(cairo::HintMetrics::On);
            cr.set_font_options(&fo);
        }
        cr.set_antialias(cairo::Antialias::Best);
        Canvas { cr, alpha: 1.0 }
    }

    pub fn solid(&self, c: Rgba) -> Brush {
        Brush::Solid(c)
    }

    pub fn linear(&self, x0: f32, y0: f32, x1: f32, y1: f32, stops: &[(f32, Rgba)]) -> Brush {
        Brush::Linear {
            x0: x0 as f64,
            y0: y0 as f64,
            x1: x1 as f64,
            y1: y1 as f64,
            stops: stops.iter().map(|(o, c)| (*o as f64, *c)).collect(),
        }
    }

    pub fn radial(&self, cx: f32, cy: f32, rx: f32, ry: f32, stops: &[(f32, Rgba)]) -> Brush {
        Brush::Radial {
            cx: cx as f64,
            cy: cy as f64,
            rx: rx as f64,
            ry: ry as f64,
            stops: stops.iter().map(|(o, c)| (*o as f64, *c)).collect(),
        }
    }

    fn apply_brush(&self, b: &Brush) {
        let a = self.alpha as f64;
        match b {
            Brush::Solid(c) => {
                self.cr.set_source_rgba(c.0 as f64, c.1 as f64, c.2 as f64, (c.3 as f64) * a);
            }
            Brush::Linear { x0, y0, x1, y1, stops } => {
                let g = LinearGradient::new(*x0, *y0, *x1, *y1);
                for (off, c) in stops {
                    g.add_color_stop_rgba(*off, c.0 as f64, c.1 as f64, c.2 as f64, (c.3 as f64) * a);
                }
                let _ = self.cr.set_source(&g);
            }
            Brush::Radial { cx, cy, rx, ry, stops } => {
                let r = rx.max(*ry).max(1.0);
                let g = RadialGradient::new(0.0, 0.0, 0.0, 0.0, 0.0, r);
                for (off, c) in stops {
                    g.add_color_stop_rgba(*off, c.0 as f64, c.1 as f64, c.2 as f64, (c.3 as f64) * a);
                }
                let mut m = cairo::Matrix::identity();
                m.scale(r / rx.max(1.0), r / ry.max(1.0));
                m.translate(-cx, -cy);
                g.set_matrix(m);
                let _ = self.cr.set_source(&g);
            }
        }
    }

    pub fn rounded_rect_path(&self, x: f32, y: f32, w: f32, h: f32, r: f32) {
        let (x, y, w, h) = (x as f64, y as f64, w as f64, h as f64);
        let r = (r as f64).min(w / 2.0).min(h / 2.0).max(0.0);
        self.cr.new_sub_path();
        if r <= 0.01 {
            self.cr.rectangle(x, y, w, h);
            return;
        }
        self.cr.arc(x + w - r, y + r, r, -FRAC_PI_2, 0.0);
        self.cr.arc(x + w - r, y + h - r, r, 0.0, FRAC_PI_2);
        self.cr.arc(x + r, y + h - r, r, FRAC_PI_2, std::f64::consts::PI);
        self.cr.arc(x + r, y + r, r, std::f64::consts::PI, 3.0 * FRAC_PI_2);
        self.cr.close_path();
    }

    pub fn fill_rect(&self, x: f32, y: f32, w: f32, h: f32, r: f32, c: Rgba) {
        self.fill_rect_brush(x, y, w, h, r, &Brush::Solid(c));
    }

    pub fn fill_rect_brush(&self, x: f32, y: f32, w: f32, h: f32, r: f32, b: &Brush) {
        if w <= 0.0 || h <= 0.0 {
            return;
        }
        self.rounded_rect_path(x, y, w, h, r);
        self.apply_brush(b);
        let _ = self.cr.fill();
    }

    pub fn stroke_rect(&self, x: f32, y: f32, w: f32, h: f32, r: f32, lw: f32, c: Rgba) {
        self.rounded_rect_path(x, y, w, h, r);
        self.apply_brush(&Brush::Solid(c));
        self.cr.set_line_width(lw as f64);
        let _ = self.cr.stroke();
    }

    pub fn fill_circle(&self, cx: f32, cy: f32, r: f32, c: Rgba) {
        self.cr.new_sub_path();
        self.cr.arc(cx as f64, cy as f64, r as f64, 0.0, TAU);
        self.apply_brush(&Brush::Solid(c));
        let _ = self.cr.fill();
    }

    pub fn stroke_circle(&self, cx: f32, cy: f32, r: f32, lw: f32, c: Rgba) {
        self.stroke_circle_brush(cx, cy, r, lw, &Brush::Solid(c));
    }

    pub fn stroke_circle_brush(&self, cx: f32, cy: f32, r: f32, lw: f32, b: &Brush) {
        self.cr.new_sub_path();
        self.cr.arc(cx as f64, cy as f64, r as f64, 0.0, TAU);
        self.apply_brush(b);
        self.cr.set_line_width(lw as f64);
        self.cr.set_dash(&[], 0.0);
        let _ = self.cr.stroke();
    }

    /// Clockwise rounded-cap arc starting at 12 o'clock for `frac` in [0, 1].
    pub fn arc(&self, cx: f32, cy: f32, r: f32, frac: f32, lw: f32, b: &Brush) {
        let f = frac.clamp(0.0, 1.0) as f64;
        if f <= 0.001 {
            return;
        }
        self.cr.new_sub_path();
        if f >= 0.999 {
            self.cr.arc(cx as f64, cy as f64, r as f64, 0.0, TAU);
        } else {
            self.cr.arc(cx as f64, cy as f64, r as f64, -FRAC_PI_2, -FRAC_PI_2 + f * TAU);
        }
        self.apply_brush(b);
        self.cr.set_line_width(lw as f64);
        self.cr.set_line_cap(LineCap::Round);
        self.cr.set_dash(&[], 0.0);
        let _ = self.cr.stroke();
    }

    pub fn line(&self, x0: f32, y0: f32, x1: f32, y1: f32, lw: f32, b: &Brush) {
        self.line_styled(x0, y0, x1, y1, lw, b, None);
    }

    pub fn line_styled(&self, x0: f32, y0: f32, x1: f32, y1: f32, lw: f32, b: &Brush, dash: Option<&[f64]>) {
        self.cr.new_sub_path();
        self.cr.move_to(x0 as f64, y0 as f64);
        self.cr.line_to(x1 as f64, y1 as f64);
        self.apply_brush(b);
        self.cr.set_line_width(lw as f64);
        self.cr.set_line_cap(if dash.is_some() { LineCap::Butt } else { LineCap::Round });
        match dash {
            Some(d) => self.cr.set_dash(d, 0.0),
            None => self.cr.set_dash(&[], 0.0),
        }
        let _ = self.cr.stroke();
        self.cr.set_dash(&[], 0.0);
    }

    pub fn polyline(&self, pts: &[(f32, f32)], lw: f32, b: &Brush) {
        if pts.len() < 2 {
            return;
        }
        self.cr.new_sub_path();
        self.cr.move_to(pts[0].0 as f64, pts[0].1 as f64);
        for &(x, y) in &pts[1..] {
            self.cr.line_to(x as f64, y as f64);
        }
        self.apply_brush(b);
        self.cr.set_line_width(lw as f64);
        self.cr.set_line_cap(LineCap::Round);
        self.cr.set_line_join(LineJoin::Round);
        self.cr.set_dash(&[], 0.0);
        let _ = self.cr.stroke();
    }

    pub fn fill_polygon(&self, pts: &[(f32, f32)], b: &Brush) {
        if pts.len() < 3 {
            return;
        }
        self.cr.new_sub_path();
        self.cr.move_to(pts[0].0 as f64, pts[0].1 as f64);
        for &(x, y) in &pts[1..] {
            self.cr.line_to(x as f64, y as f64);
        }
        self.cr.close_path();
        self.apply_brush(b);
        let _ = self.cr.fill();
    }

    fn make_layout(&self, s: &str, px: f32, weight: u32) -> pango::Layout {
        let layout = pangocairo::functions::create_layout(self.cr);
        let fd = make_font_desc(px, weight);
        layout.set_font_description(Some(&fd));
        layout.set_text(s);
        let attrs = pango::AttrList::new();
        attrs.insert(pango::AttrFontFeatures::new("tnum=1"));
        layout.set_attributes(Some(&attrs));
        layout
    }

    pub fn text_width(&self, s: &str, px: f32, weight: u32) -> f32 {
        let layout = self.make_layout(s, px, weight);
        let (w, _) = layout.pixel_size();
        w as f32
    }

    pub fn wrapped_height(&self, s: &str, px: f32, weight: u32, max_w: f32, line_h: f32) -> f32 {
        let layout = self.make_layout(s, px, weight);
        layout.set_width((max_w as i32) * pango::SCALE);
        layout.set_wrap(pango::WrapMode::WordChar);
        let spacing = ((line_h - px * 1.2).max(0.0) * pango::SCALE as f32) as i32;
        layout.set_spacing(spacing);
        let (_, h) = layout.pixel_size();
        h as f32
    }

    /// Draws single-line text vertically centered in `(x, y, w, h)` and returns measured width.
    pub fn text(&self, s: &str, px: f32, weight: u32, x: f32, y: f32, w: f32, h: f32, align: Align, b: &Brush) -> f32 {
        let layout = self.make_layout(s, px, weight);
        layout.set_ellipsize(pango::EllipsizeMode::End);
        layout.set_width((w.max(1.0) as i32) * pango::SCALE);
        let (tw, th) = layout.pixel_size();
        let dx = match align {
            Align::Left => x as f64,
            Align::Center => x as f64 + (w as f64 - tw as f64) / 2.0,
            Align::Right => x as f64 + (w as f64 - tw as f64),
        };
        let dy = y as f64 + (h as f64 - th as f64) / 2.0;
        let _ = self.cr.save();
        self.cr.move_to(dx, dy);
        match b {
            Brush::Solid(_) => {
                self.apply_brush(b);
                pangocairo::functions::show_layout(self.cr, &layout);
            }
            _ => {
                pangocairo::functions::layout_path(self.cr, &layout);
                self.apply_brush(b);
                let _ = self.cr.fill();
            }
        }
        let _ = self.cr.restore();
        tw as f32
    }

    /// Draws a big ring percentage (`"52"` at `27px` + `"%"` at `15px` at 80% alpha) centered in `(x, y, w, h)`.
    pub fn ring_pct_text(&self, num: &str, x: f32, y: f32, w: f32, h: f32, fg: Rgba) {
        let layout = pangocairo::functions::create_layout(self.cr);
        let fd = make_font_desc(27.0, 700);
        layout.set_font_description(Some(&fd));
        let full = format!("{num}%");
        layout.set_text(&full);
        let attrs = pango::AttrList::new();
        attrs.insert(pango::AttrFontFeatures::new("tnum=1"));
        let start = num.len() as u32;
        let end = full.len() as u32;
        let mut sz = pango::AttrSize::new_size_absolute((15.0 * pango::SCALE as f32) as i32);
        sz.set_start_index(start);
        sz.set_end_index(end);
        attrs.insert(sz);
        let mut wt = pango::AttrInt::new_weight(pango::Weight::Semibold);
        wt.set_start_index(start);
        wt.set_end_index(end);
        attrs.insert(wt);
        let mut fa = pango::AttrInt::new_foreground_alpha((0.8 * 65535.0) as u16);
        fa.set_start_index(start);
        fa.set_end_index(end);
        attrs.insert(fa);
        layout.set_attributes(Some(&attrs));

        let (tw, th) = layout.pixel_size();
        let dx = x as f64 + (w as f64 - tw as f64) / 2.0;
        let dy = y as f64 + (h as f64 - th as f64) / 2.0;
        let _ = self.cr.save();
        self.cr.move_to(dx, dy);
        self.apply_brush(&Brush::Solid(fg));
        pangocairo::functions::show_layout(self.cr, &layout);
        let _ = self.cr.restore();
    }

    pub fn text_wrapped(&self, s: &str, px: f32, weight: u32, x: f32, y: f32, w: f32, line_h: f32, b: &Brush) {
        let layout = self.make_layout(s, px, weight);
        layout.set_width((w.max(1.0) as i32) * pango::SCALE);
        layout.set_wrap(pango::WrapMode::WordChar);
        let spacing = ((line_h - px * 1.2).max(0.0) * pango::SCALE as f32) as i32;
        layout.set_spacing(spacing);
        let _ = self.cr.save();
        self.cr.move_to(x as f64, y as f64);
        self.apply_brush(b);
        pangocairo::functions::show_layout(self.cr, &layout);
        let _ = self.cr.restore();
    }
}

/// Measures text using a tiny scratch Cairo surface (for layout height calculations outside `draw`).
pub fn measure_wrapped_height(s: &str, px: f32, weight: u32, max_w: f32, line_h: f32) -> f32 {
    let Ok(surf) = ImageSurface::create(Format::ARgb32, 1, 1) else {
        return line_h * 3.0;
    };
    let Ok(cr) = Context::new(&surf) else {
        return line_h * 3.0;
    };
    Canvas::new(&cr).wrapped_height(s, px, weight, max_w, line_h)
}

/// Renders a scene directly to a PNG file (at `scale`x resolution, e.g. 2.0 for crisp retina PNGs).
/// Works completely headless without any X11/Wayland display server.
pub fn render_png<F>(w: f32, h: f32, scale: f64, out_path: &Path, draw: F) -> std::io::Result<()>
where
    F: FnOnce(&mut Canvas<'_>),
{
    let pw = (w as f64 * scale).ceil() as i32;
    let ph = (h as f64 * scale).ceil() as i32;
    let surf = ImageSurface::create(Format::ARgb32, pw.max(1), ph.max(1))
        .map_err(|e| std::io::Error::other(e.to_string()))?;
    let cr = Context::new(&surf).map_err(|e| std::io::Error::other(e.to_string()))?;
    cr.scale(scale, scale);
    let mut c = Canvas::new(&cr);
    draw(&mut c);
    drop(cr);
    if let Some(parent) = out_path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let mut file = std::fs::File::create(out_path)?;
    surf.write_to_png(&mut file)
        .map_err(|e| std::io::Error::other(e.to_string()))
}
