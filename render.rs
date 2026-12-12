use crate::config::{hex_rgb, Config};
use crate::model::Model;
use ab_glyph::{point, Font, FontVec, PxScale, ScaleFont};
use tiny_skia::{
    Color, FillRule, GradientStop, LinearGradient, Paint, Path, PathBuilder, PixmapMut, Point,
    Rect, Shader, SpreadMode, Stroke, Transform,
};

// ------------------------------------------------------------------ fonts
pub struct Fonts {
    pub regular: FontVec,
    pub bold: FontVec,
}

pub fn load_fonts(name: &str) -> Option<Fonts> {
    let (r, b) = match name.trim().to_lowercase().as_str() {
        "consolas" => ("consola.ttf", "consolab.ttf"),
        "cascadia mono" => ("CascadiaMono.ttf", "CascadiaMono.ttf"),
        "courier new" => ("cour.ttf", "courbd.ttf"),
        "lucida console" => ("lucon.ttf", "lucon.ttf"),
        "segoe ui" => ("segoeui.ttf", "segoeuib.ttf"),
        "bahnschrift" => ("bahnschrift.ttf", "bahnschrift.ttf"),
        "arial" => ("arial.ttf", "arialbd.ttf"),
        "verdana" => ("verdana.ttf", "verdanab.ttf"),
        _ => ("consola.ttf", "consolab.ttf"),
    };
    let windir = std::env::var("WINDIR").unwrap_or_else(|_| "C:\\Windows".to_string());
    let load = |f: &str| -> Option<FontVec> {
        let data = std::fs::read(format!("{}\\Fonts\\{}", windir, f)).ok()?;
        FontVec::try_from_vec(data).ok()
    };
    let regular = load(r).or_else(|| load("consola.ttf")).or_else(|| load("arial.ttf"))?;
    let bold = load(b).or_else(|| load(r)).or_else(|| load("consola.ttf")).or_else(|| load("arial.ttf"))?;
    Some(Fonts { regular, bold })
}

fn text_width(font: &FontVec, s: &str, px: f32) -> f32 {
    let sc = font.as_scaled(PxScale::from(px));
    s.chars().map(|c| sc.h_advance(font.glyph_id(c))).sum()
}

fn text_height(font: &FontVec, px: f32) -> f32 {
    let sc = font.as_scaled(PxScale::from(px));
    sc.ascent() - sc.descent()
}

// ------------------------------------------------------------------ canvas
struct Cv<'a> {
    pm: PixmapMut<'a>,
    s: f32,
    ts: Transform,
}

impl<'a> Cv<'a> {
    fn fill(&mut self, path: &Path, paint: &Paint) {
        self.pm.fill_path(path, paint, FillRule::Winding, self.ts, None);
    }
    fn stroke(&mut self, path: &Path, paint: &Paint, width: f32) {
        let mut st = Stroke::default();
        st.width = width;
        self.pm.stroke_path(path, paint, &st, self.ts, None);
    }
}

fn solid(c: [u8; 3], a: f32) -> Paint<'static> {
    let mut p = Paint::default();
    p.set_color_rgba8(c[0], c[1], c[2], (a.clamp(0.0, 1.0) * 255.0).round() as u8);
    p.anti_alias = true;
    p
}

fn grad(x1: f32, y1: f32, x2: f32, y2: f32, stops: &[(f32, [u8; 3], f32)]) -> Paint<'static> {
    let gs: Vec<GradientStop> = stops
        .iter()
        .map(|(pos, c, a)| {
            GradientStop::new(*pos, Color::from_rgba8(c[0], c[1], c[2], (a.clamp(0.0, 1.0) * 255.0).round() as u8))
        })
        .collect();
    let shader = LinearGradient::new(
        Point::from_xy(x1, y1),
        Point::from_xy(x2, y2),
        gs,
        SpreadMode::Pad,
        Transform::identity(),
    )
    .unwrap_or(Shader::SolidColor(Color::TRANSPARENT));
    let mut p = Paint::default();
    p.shader = shader;
    p.anti_alias = true;
    p
}

fn rrect(x: f32, y: f32, w: f32, h: f32, r: [f32; 4]) -> Option<Path> {
    let (mut tl, mut tr, mut br, mut bl) = (r[0].max(0.0), r[1].max(0.0), r[2].max(0.0), r[3].max(0.0));
    let f = [
        1.0f32,
        w / (tl + tr).max(0.001),
        w / (bl + br).max(0.001),
        h / (tl + bl).max(0.001),
        h / (tr + br).max(0.001),
    ]
    .iter()
    .cloned()
    .fold(1.0f32, f32::min);
    tl *= f;
    tr *= f;
    br *= f;
    bl *= f;
    let k = 0.5523f32;
    let mut pb = PathBuilder::new();
    pb.move_to(x + tl, y);
    pb.line_to(x + w - tr, y);
    pb.cubic_to(x + w - tr + tr * k, y, x + w, y + tr - tr * k, x + w, y + tr);
    pb.line_to(x + w, y + h - br);
    pb.cubic_to(x + w, y + h - br + br * k, x + w - br + br * k, y + h, x + w - br, y + h);
    pb.line_to(x + bl, y + h);
    pb.cubic_to(x + bl - bl * k, y + h, x, y + h - bl + bl * k, x, y + h - bl);
    pb.line_to(x, y + tl);
    pb.cubic_to(x, y + tl - tl * k, x + tl - tl * k, y, x + tl, y);
    pb.close();
    pb.finish()
}

fn draw_text(cv: &mut Cv, font: &FontVec, s: &str, x: f32, y: f32, size: f32, rgb: [u8; 3], alpha: f32) {
    let sc_f = cv.s;
    let px = size * sc_f;
    let scaled = font.as_scaled(PxScale::from(px));
    let mut cx = x * sc_f;
    let base = y * sc_f + scaled.ascent();
    let w = cv.pm.width() as i32;
    let h = cv.pm.height() as i32;
    for ch in s.chars() {
        let id = font.glyph_id(ch);
        let g = id.with_scale_and_position(PxScale::from(px), point(cx, base));
        cx += scaled.h_advance(id);
        if let Some(og) = font.outline_glyph(g) {
            let b = og.px_bounds();
            let bx = b.min.x as i32;
            let by = b.min.y as i32;
            let data = cv.pm.data_mut();
            og.draw(|gx, gy, c| {
                let ix = bx + gx as i32;
                let iy = by + gy as i32;
                if ix < 0 || iy < 0 || ix >= w || iy >= h {
                    return;
                }
                let i = ((iy * w + ix) * 4) as usize;
                let sa = (c * alpha).clamp(0.0, 1.0);
                let inv = 1.0 - sa;
                for k in 0..3 {
                    data[i + k] = (rgb[k] as f32 * sa + data[i + k] as f32 * inv).round().min(255.0) as u8;
                }
                data[i + 3] = (255.0 * sa + data[i + 3] as f32 * inv).round().min(255.0) as u8;
            });
        }
    }
}

fn clip_text(font: &FontVec, s: &str, px: f32, max_w: f32) -> String {
    if text_width(font, s, px) <= max_w {
        return s.to_string();
    }
    let mut out = String::new();
    for ch in s.chars() {
        let mut t = out.clone();
        t.push(ch);
        t.push('\u{2026}');
        if text_width(font, &t, px) > max_w {
            break;
        }
        out.push(ch);
    }
    out.push('\u{2026}');
    out
}

// ------------------------------------------------------------------ dot matrix
fn glyph(c: char) -> Option<[&'static str; 7]> {
    Some(match c {
        '0' => ["01110", "10001", "10011", "10101", "11001", "10001", "01110"],
        '1' => ["00100", "01100", "00100", "00100", "00100", "00100", "01110"],
        '2' => ["01110", "10001", "00001", "00010", "00100", "01000", "11111"],
        '3' => ["11110", "00001", "00001", "01110", "00001", "00001", "11110"],
        '4' => ["00010", "00110", "01010", "10010", "11111", "00010", "00010"],
        '5' => ["11111", "10000", "11110", "00001", "00001", "10001", "01110"],
        '6' => ["00110", "01000", "10000", "11110", "10001", "10001", "01110"],
        '7' => ["11111", "00001", "00010", "00100", "01000", "01000", "01000"],
        '8' => ["01110", "10001", "10001", "01110", "10001", "10001", "01110"],
        '9' => ["01110", "10001", "10001", "01111", "00001", "00010", "01100"],
        ':' => ["0", "1", "0", "0", "0", "1", "0"],
        '-' => ["000", "000", "000", "111", "000", "000", "000"],
        _ => return None,
    })
}

fn dot_cells(text: &str, d: f32, gap: f32) -> (Vec<(f32, f32, bool)>, f32) {
    let p = d + gap;
    let mut col = 0usize;
    let mut cells = Vec::new();
    for ch in text.chars() {
        let g = match glyph(ch) {
            Some(g) => g,
            None => {
                col += 3;
                continue;
            }
        };
        let w = g[0].len();
        for (r, row) in g.iter().enumerate() {
            let bytes = row.as_bytes();
            for c in 0..w {
                cells.push((((col + c) as f32) * p, (r as f32) * p, bytes[c] == b'1'));
            }
        }
        col += w + 1;
    }
    let width = if col == 0 { 0.0 } else { ((col as f32 - 1.0) * p - gap).max(0.0) };
    (cells, width)
}

fn dots_width(text: &str, d: f32, gap: f32) -> f32 {
    dot_cells(text, d, gap).1
}

fn add_dot(pb: &mut PathBuilder, x: f32, y: f32, d: f32, square: bool) {
    if square {
        if let Some(r) = Rect::from_xywh(x, y, d, d) {
            pb.push_rect(r);
        }
    } else {
        pb.push_circle(x + d / 2.0, y + d / 2.0, d / 2.0);
    }
}

fn draw_dots(
    cv: &mut Cv,
    text: &str,
    x: f32,
    y: f32,
    d: f32,
    gap: f32,
    on: ([u8; 3], f32),
    off: Option<([u8; 3], f32)>,
    square: bool,
) {
    let (cells, _) = dot_cells(text, d, gap);
    let mut pon = PathBuilder::new();
    let mut poff = PathBuilder::new();
    for (cx, cy, lit) in cells {
        if lit {
            add_dot(&mut pon, x + cx, y + cy, d, square);
        } else if off.is_some() {
            add_dot(&mut poff, x + cx, y + cy, d, square);
        }
    }
    if let (Some(o), Some(path)) = (off, poff.finish()) {
        cv.fill(&path, &solid(o.0, o.1));
    }
    if let Some(path) = pon.finish() {
        cv.fill(&path, &solid(on.0, on.1));
    }
}

// ------------------------------------------------------------------ layout (design pixels)
pub struct Layout {
    pub w: f32,
    pub h: f32,
    pub gx: f32,
    pub gy: f32,
    pub gw: f32,
    pub gh: f32,
    pub cx: f32,
    pub cw: f32,
    pub header_y: f32,
    pub body_y: f32,
    pub bh: f32,
    pub aim_y: f32,
    pub lock: [f32; 4],
    pub menu: [f32; 4],
    pub grip: [f32; 4],
    pub aim: [f32; 4],
}

pub fn layout(cfg: &Config, n_rows: usize) -> Layout {
    let r = cfg.radius as f32;
    let pad = 22.0 + ((r - 32.0) / 2.0).max(0.0);
    let gx = 18.0;
    let gy = 18.0;
    let gw = if cfg.show_list { 600.0 } else { 330.0 };
    let cx = gx + 1.3 + pad;
    let cw = gw - 2.6 - 2.0 * pad;
    let header_y = gy + 1.3 + 18.0;
    let body_y = header_y + 16.0 + 14.0;
    let bh = if cfg.show_list { 172.0f32.max(n_rows as f32 * 22.0) } else { 172.0 };
    let aim_h = if cfg.show_aim { 55.0 } else { 0.0 };
    let aim_y = body_y + bh;
    let gh = (16.0 + 14.0 + bh + aim_h) + 36.0 + 2.6;
    let right = cx + cw;
    Layout {
        w: gw + 36.0,
        h: gh + 36.0,
        gx,
        gy,
        gw,
        gh,
        cx,
        cw,
        header_y,
        body_y,
        bh,
        aim_y,
        lock: [right - 63.0, header_y - 2.0, 26.0, 20.0],
        menu: [right - 34.0, header_y - 2.0, 34.0, 20.0],
        grip: [gx + gw - 12.0 - 22.0, gy + gh - 12.0 - 22.0, 22.0, 22.0],
        aim: [cx, aim_y + 26.0, cw, 29.0],
    }
}

// ------------------------------------------------------------------ main render
pub fn render(pm: PixmapMut, s: f32, cfg: &Config, m: &Model, f: &Fonts, l: &Layout) {
    let mut cv = Cv { pm, s, ts: Transform::from_scale(s, s) };

    let text = hex_rgb(&cfg.text);
    let digits = hex_rgb(&cfg.digits);
    let accent = hex_rgb(&cfg.accent);
    let tint = hex_rgb(&cfg.tint);
    let edge = hex_rgb(&cfg.edge);
    let op = cfg.tint_opacity as f32;
    let sh = cfg.shine as f32;
    let r = cfg.radius as f32;
    let square = cfg.dot_shape == "Square";
    let off = if cfg.show_unlit { Some((text, 0.10f32)) } else { None };
    let (gx, gy, gw, gh) = (l.gx, l.gy, l.gw, l.gh);

    // soft drop shadow (stacked translucent layers, no blur filter needed)
    if cfg.shadow {
        for k in (0..=12).rev() {
            let g = k as f32 * 1.5;
            if let Some(p) = rrect(gx - g, gy - g + 4.0, gw + 2.0 * g, gh + 2.0 * g, [r + g; 4]) {
                cv.fill(&p, &solid([0, 0, 0], 0.028));
            }
        }
    }

    // glass body
    if let Some(p) = rrect(gx, gy, gw, gh, [r; 4]) {
        let paint = grad(
            gx, gy, gx + gw, gy + gh,
            &[(0.0, tint, (op * 1.45).min(1.0)), (0.55, tint, op * 0.85), (1.0, tint, op * 0.60)],
        );
        cv.fill(&p, &paint);
    }
    // top specular highlight
    if let Some(p) = rrect(
        gx + 1.3, gy + 1.3, gw - 2.6, 96.0,
        [(r - 2.0).max(0.0), (r - 2.0).max(0.0), r * 2.2, r * 2.2],
    ) {
        let paint = grad(0.0, gy + 1.3, 0.0, gy + 1.3 + 96.0, &[(0.0, edge, 0.20 * sh), (1.0, edge, 0.0)]);
        cv.fill(&p, &paint);
    }
    // edge light
    if let Some(p) = rrect(gx + 0.65, gy + 0.65, gw - 1.3, gh - 1.3, [(r - 0.65).max(0.0); 4]) {
        let paint = grad(
            gx, gy, gx + gw, gy + gh,
            &[(0.0, edge, 0.70 * sh), (0.40, edge, 0.10 * sh), (0.65, edge, 0.04 * sh), (1.0, edge, 0.40 * sh)],
        );
        cv.stroke(&p, &paint, 1.3);
    }

    let reg = &f.regular;
    let bold = &f.bold;
    let right = l.cx + l.cw;

    // ---- header
    let hy = l.header_y;
    if let Some(p) = {
        let mut pb = PathBuilder::new();
        pb.push_circle(l.cx + 4.5, hy + 8.0, 4.5);
        pb.finish()
    } {
        cv.fill(&p, &solid(accent, 1.0));
    }
    let th = text_height(reg, 11.0);
    draw_text(&mut cv, reg, &cfg.title.to_uppercase(), l.cx + 18.0, hy + (16.0 - th) / 2.0, 11.0, text, 0.55);

    // menu dots
    {
        let mut pb = PathBuilder::new();
        for i in 0..3 {
            pb.push_circle(l.menu[0] + 7.0 + i as f32 * 10.0, hy + 8.0, 1.9);
        }
        if let Some(p) = pb.finish() {
            cv.fill(&p, &solid(text, 0.55));
        }
    }
    // lock icon
    {
        let lc = if cfg.locked { accent } else { text };
        let la = if cfg.locked { 1.0 } else { 0.55 };
        let lx = l.lock[0] + 6.0;
        let ly = hy + 1.0;
        if let Some(body) = rrect(lx + 0.7, ly + 6.7, 10.6, 7.6, [1.8; 4]) {
            cv.stroke(&body, &solid(lc, la), 1.4);
        }
        let mut pb = PathBuilder::new();
        if cfg.locked {
            pb.move_to(lx + 3.5, ly + 6.5);
            pb.line_to(lx + 3.5, ly + 4.0);
            pb.cubic_to(lx + 3.5, ly + 0.0, lx + 9.5, ly + 0.0, lx + 9.5, ly + 4.0);
            pb.line_to(lx + 9.5, ly + 6.5);
        } else {
            pb.move_to(lx + 3.5, ly + 3.0);
            pb.cubic_to(lx + 3.5, ly - 1.0, lx + 9.5, ly - 1.0, lx + 9.5, ly + 3.0);
            pb.line_to(lx + 9.5, ly + 6.5);
        }
        if let Some(p) = pb.finish() {
            cv.stroke(&p, &solid(lc, la), 1.4);
        }
    }

    // ---- hero (days + hh:mm:ss)
    let hero_cx = if cfg.show_list { l.cx + 135.0 } else { l.cx + l.cw / 2.0 };
    let hero_y = l.body_y + (l.bh - 172.0) / 2.0;
    let nw = text_width(reg, &m.next_lbl, 11.0);
    draw_text(&mut cv, reg, &m.next_lbl, hero_cx - nw / 2.0, hero_y, 11.0, text, 0.55);
    let dw = dots_width(&m.days, 8.0, 3.0);
    draw_dots(&mut cv, &m.days, hero_cx - dw / 2.0, hero_y + 25.0, 8.0, 3.0, (digits, 1.0), off, square);
    let lw = text_width(reg, "DAYS", 11.0);
    draw_text(&mut cv, reg, "DAYS", hero_cx - lw / 2.0, hero_y + 109.0, 11.0, text, 0.55);
    let hw = dots_width(&m.hms, 3.6, 1.8);
    draw_dots(&mut cv, &m.hms, hero_cx - hw / 2.0, hero_y + 136.0, 3.6, 1.8, (accent, 1.0), off, square);

    // ---- exam list
    if cfg.show_list {
        if let Some(p) = Rect::from_xywh(l.cx + 270.0, l.body_y + 4.0, 1.0, l.bh - 8.0)
            .and_then(|r| { let mut pb = PathBuilder::new(); pb.push_rect(r); pb.finish() })
        {
            cv.fill(&p, &solid(text, 0.14));
        }
        let rx = l.cx + 271.0 + 26.0;
        let rw = l.cx + l.cw - rx;
        let n = m.rows.len() as f32;
        let mut y = l.body_y + (l.bh - n * 22.0) / 2.0;
        let name_w = rw - 18.0 - 54.0 - 62.0;
        for row in &m.rows {
            let mid = y + 11.0;
            let (fill_a, stroke_c, stroke_a) = match row.state {
                1 => (1.0f32, accent, 1.0f32),
                2 => (0.10, text, 0.10),
                _ => (0.0, text, 0.55),
            };
            let mut pb = PathBuilder::new();
            pb.push_circle(rx + 4.0, mid, 4.0);
            if let Some(p) = pb.finish() {
                if row.state == 1 {
                    cv.fill(&p, &solid(accent, fill_a));
                } else if row.state == 2 {
                    cv.fill(&p, &solid(text, fill_a));
                }
                cv.stroke(&p, &solid(stroke_c, stroke_a), 1.2);
            }
            let (name_font, name_col, name_a) = match row.state {
                1 => (bold, text, 1.0f32),
                2 => (reg, text, 0.55 * 0.5),
                _ => (reg, text, 1.0),
            };
            let nm = clip_text(name_font, &row.name, 12.0, name_w - 6.0);
            let h12 = text_height(name_font, 12.0);
            draw_text(&mut cv, name_font, &nm, rx + 18.0, mid - h12 / 2.0, 12.0, name_col, name_a);
            let h11 = text_height(reg, 11.0);
            draw_text(&mut cv, reg, &row.date, rx + 18.0 + name_w, mid - h11 / 2.0, 11.0, text, 0.55);
            let (dcol, da) = match row.state {
                1 => (accent, 1.0f32),
                2 => (text, 0.55),
                _ => (text, 1.0),
            };
            let dwid = text_width(bold, &row.days, 12.0);
            let hb = text_height(bold, 12.0);
            draw_text(&mut cv, bold, &row.days, rx + rw - dwid, mid - hb / 2.0, 12.0, dcol, da);
            y += 22.0;
        }
    }

    // ---- aim panel
    if cfg.show_aim {
        if let Some(p) = Rect::from_xywh(l.cx, l.aim_y + 14.0, l.cw, 1.0)
            .and_then(|r| { let mut pb = PathBuilder::new(); pb.push_rect(r); pb.finish() })
        {
            cv.fill(&p, &solid(text, 0.14));
        }
        let mid = l.aim_y + 26.0 + 14.5;
        let lbl = "MIN. MARK AIM";
        let h11 = text_height(reg, 11.0);
        draw_text(&mut cv, reg, lbl, l.cx, mid - h11 / 2.0, 11.0, text, 0.55);
        let lblw = text_width(reg, lbl, 11.0);
        let val = format!("{} / 500", cfg.aim);
        let h22 = text_height(bold, 22.0);
        let vx = l.cx + lblw + 16.0;
        draw_text(&mut cv, bold, &val, vx, mid - h22 / 2.0, 22.0, text, 1.0);
        let vw = text_width(bold, &val, 22.0);
        if cfg.show_list {
            let n = 30usize;
            let lit = ((cfg.aim as f32 / 500.0) * n as f32).round() as usize;
            let bx = vx + vw + 16.0;
            let mut pon = PathBuilder::new();
            let mut poff = PathBuilder::new();
            for i in 0..n {
                let x = bx + i as f32 * 8.0;
                if i < lit {
                    add_dot(&mut pon, x, mid - 2.5, 5.0, square);
                } else {
                    add_dot(&mut poff, x, mid - 2.5, 5.0, square);
                }
            }
            if let Some(p) = poff.finish() {
                cv.fill(&p, &solid(text, 0.10));
            }
            if let Some(p) = pon.finish() {
                cv.fill(&p, &solid(accent, 1.0));
            }
        }
        let pct = format!("{}%", (cfg.aim as f32 / 5.0).round() as i32);
        let h12 = text_height(bold, 12.0);
        let pw = text_width(bold, &pct, 12.0);
        draw_text(&mut cv, bold, &pct, right - pw, mid - h12 / 2.0, 12.0, accent, 1.0);
    }

    // ---- resize grip
    if !cfg.locked {
        let g = l.grip;
        let (rx, by) = (g[0] + g[2], g[1] + g[3]);
        let mut pb = PathBuilder::new();
        pb.push_circle(rx - 3.5, by - 3.5, 1.5);
        pb.push_circle(rx - 10.5, by - 3.5, 1.5);
        pb.push_circle(rx - 3.5, by - 10.5, 1.5);
        if let Some(p) = pb.finish() {
            cv.fill(&p, &solid(text, 0.55));
        }
    }
}
