use std::cell::RefCell;
use std::collections::VecDeque;
use std::rc::Rc;

use gtk4 as gtk;
use gtk4::cairo;
use gtk4::prelude::*;

#[derive(Clone)]
pub struct Sparkline {
    area: gtk::DrawingArea,
    samples: Rc<RefCell<SampleBuffer>>,
}

struct SampleBuffer {
    capacity: usize,
    data: VecDeque<(f64, f64)>,
}

impl Sparkline {
    pub fn new(capacity: usize) -> Self {
        let area = gtk::DrawingArea::builder()
            .content_height(108)
            .hexpand(true)
            .build();
        area.add_css_class("amz-spark");

        let samples = Rc::new(RefCell::new(SampleBuffer {
            capacity,
            data: VecDeque::with_capacity(capacity),
        }));

        let samples_ref = Rc::clone(&samples);
        area.set_draw_func(move |widget, cr, width, height| {
            let fg = widget.color();
            let buf = samples_ref.borrow();
            draw_sparkline(cr, width, height, buf.capacity, &buf.data, fg);
        });

        Self { area, samples }
    }

    pub fn widget(&self) -> &gtk::DrawingArea {
        &self.area
    }

    pub fn push(&self, rx_bps: f64, tx_bps: f64) {
        let rx = if rx_bps.is_finite() {
            rx_bps.max(0.0)
        } else {
            0.0
        };
        let tx = if tx_bps.is_finite() {
            tx_bps.max(0.0)
        } else {
            0.0
        };

        {
            let mut buf = self.samples.borrow_mut();
            if buf.capacity > 0 {
                while buf.data.len() >= buf.capacity {
                    buf.data.pop_front();
                }
                buf.data.push_back((rx, tx));
            }
        }
        self.area.queue_draw();
    }

    pub fn clear(&self) {
        let mut buf = self.samples.borrow_mut();
        if !buf.data.is_empty() {
            buf.data.clear();
            drop(buf);
            self.area.queue_draw();
        }
    }

    pub fn peak_bps(&self) -> f64 {
        self.samples
            .borrow()
            .data
            .iter()
            .fold(0.0_f64, |acc, &(r, t)| acc.max(r).max(t))
    }
}

fn draw_sparkline(
    cr: &cairo::Context,
    width: i32,
    height: i32,
    capacity: usize,
    samples: &VecDeque<(f64, f64)>,
    fg: gtk::gdk::RGBA,
) {
    let pad_x = 4.0;
    let pad_top = 8.0;
    let pad_bottom = 6.0;
    let width_f = f64::from(width);
    let height_f = f64::from(height);
    let w = width_f - pad_x * 2.0;
    let h = height_f - pad_top - pad_bottom;
    if w <= 0.0 || h <= 0.0 {
        return;
    }

    let is_dark = (fg.red() + fg.green() + fg.blue()) / 3.0 > 0.5;
    let fg_r = f64::from(fg.red());
    let fg_g = f64::from(fg.green());
    let fg_b = f64::from(fg.blue());

    // Subtle adaptive horizontal grid lines
    cr.set_source_rgba(fg_r, fg_g, fg_b, if is_dark { 0.08 } else { 0.09 });
    cr.set_line_width(1.0);
    for frac in [0.0, 0.33, 0.66, 1.0] {
        let y = (pad_top + h * frac).round() + 0.5;
        cr.move_to(pad_x, y);
        cr.line_to(pad_x + w, y);
        let _ = cr.stroke();
    }

    if samples.is_empty() {
        cr.set_source_rgba(fg_r, fg_g, fg_b, 0.42);
        cr.select_font_face(
            "sans-serif",
            cairo::FontSlant::Normal,
            cairo::FontWeight::Normal,
        );
        cr.set_font_size(12.0);
        let msg = "Connect to see live traffic";
        if let Ok(ext) = cr.text_extents(msg) {
            let tx = pad_x + (w - ext.width()) * 0.5;
            let ty = pad_top + (h + ext.height()) * 0.5;
            cr.move_to(tx, ty);
            let _ = cr.show_text(msg);
        }
        return;
    }

    // Adwaita-harmonized palette: accent blue for RX, success green for TX
    let rx_rgb = if is_dark {
        (0.47, 0.68, 0.93)
    } else {
        (0.21, 0.52, 0.89)
    };
    let tx_rgb = if is_dark {
        (0.34, 0.85, 0.58)
    } else {
        (0.15, 0.64, 0.41)
    };

    let peak = samples
        .iter()
        .fold(1.0_f64, |acc, &(r, t)| acc.max(r).max(t))
        * 1.08; // 8% headroom so peaks don't clip the top stroke

    let n = samples.len();
    let denom = capacity.saturating_sub(1).max(1) as f64;
    let step = w / denom;
    let x0 = pad_x + w - step * (n.saturating_sub(1) as f64);
    let baseline = pad_top + h;

    let rx_pts: Vec<(f64, f64)> = samples
        .iter()
        .enumerate()
        .map(|(i, &(r, _))| (x0 + step * (i as f64), baseline - (r / peak) * h))
        .collect();
    let tx_pts: Vec<(f64, f64)> = samples
        .iter()
        .enumerate()
        .map(|(i, &(_, t))| (x0 + step * (i as f64), baseline - (t / peak) * h))
        .collect();

    draw_smooth_area(cr, &rx_pts, pad_top, baseline, rx_rgb, if is_dark { 0.26 } else { 0.20 });
    draw_smooth_area(cr, &tx_pts, pad_top, baseline, tx_rgb, if is_dark { 0.20 } else { 0.16 });

    draw_smooth_line(cr, &rx_pts, rx_rgb, 2.0);
    draw_smooth_line(cr, &tx_pts, tx_rgb, 1.8);
}

fn trace_smooth_curve(cr: &cairo::Context, pts: &[(f64, f64)]) {
    if pts.is_empty() {
        return;
    }
    cr.move_to(pts[0].0, pts[0].1);
    if pts.len() == 1 {
        return;
    }
    for pair in pts.windows(2) {
        let (x0, y0) = pair[0];
        let (x1, y1) = pair[1];
        let cx = (x0 + x1) * 0.5;
        cr.curve_to(cx, y0, cx, y1, x1, y1);
    }
}

fn draw_smooth_line(
    cr: &cairo::Context,
    pts: &[(f64, f64)],
    rgb: (f64, f64, f64),
    line_width: f64,
) {
    if pts.len() < 2 {
        return;
    }
    cr.set_source_rgba(rgb.0, rgb.1, rgb.2, 0.96);
    cr.set_line_width(line_width);
    cr.set_line_cap(cairo::LineCap::Round);
    cr.set_line_join(cairo::LineJoin::Round);
    trace_smooth_curve(cr, pts);
    let _ = cr.stroke();
}

fn draw_smooth_area(
    cr: &cairo::Context,
    pts: &[(f64, f64)],
    top: f64,
    baseline: f64,
    rgb: (f64, f64, f64),
    top_alpha: f64,
) {
    if pts.len() < 2 {
        return;
    }
    let grad = cairo::LinearGradient::new(0.0, top, 0.0, baseline);
    grad.add_color_stop_rgba(0.0, rgb.0, rgb.1, rgb.2, top_alpha);
    grad.add_color_stop_rgba(1.0, rgb.0, rgb.1, rgb.2, 0.01);
    let _ = cr.set_source(&grad);

    cr.move_to(pts[0].0, baseline);
    cr.line_to(pts[0].0, pts[0].1);
    for pair in pts.windows(2) {
        let (x0, y0) = pair[0];
        let (x1, y1) = pair[1];
        let cx = (x0 + x1) * 0.5;
        cr.curve_to(cx, y0, cx, y1, x1, y1);
    }
    if let Some(&(last_x, _)) = pts.last() {
        cr.line_to(last_x, baseline);
    }
    cr.close_path();
    let _ = cr.fill();
}
