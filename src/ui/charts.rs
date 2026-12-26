use super::{Panel, theme::*};
use eframe::egui::*;
use vision::optics::Settings;

fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let interp = |x: u8, y: u8| (x as f32 * (1. - t) + y as f32 * t) as u8;
    Color32::from_rgb(
        interp(a.r(), b.r()),
        interp(a.g(), b.g()),
        interp(a.b(), b.b()),
    )
}
fn text(p: &Painter, pt: Pos2, align: Align2, s: impl ToString, c: Color32, size: f32) {
    p.text(pt, align, s.to_string(), FontId::monospace(size), c);
}

pub(super) fn grid(panel: &mut Panel, ui: &mut Ui) {
    let (area, _) = ui.allocate_exact_size(vec2(ui.available_width(), 268.), Sense::hover());
    let p = ui.painter_at(area);
    p.rect_filled(area, 9, BACK);
    let (l, r, t) = (area.left() + 14., area.right() - 14., area.top() + 14.);
    let cell = ((r - l - 355.) / 8.).clamp(27., 44.);
    let middle = area.center().x;
    let x0 = middle - cell * 4.;
    let x1 = middle + cell * 4.;
    text(
        &p,
        pos2(l, t),
        Align2::LEFT_CENTER,
        "MZM    /    mW",
        GRAY,
        12.,
    );
    text(
        &p,
        pos2(r, t),
        Align2::RIGHT_CENTER,
        "RETURN   /   y",
        GRAY,
        12.,
    );
    let latest = panel.history.back();
    let bar = x0 - l - 100.;
    for i in 0..8 {
        let x = x0 + (i as f32 + 0.5) * cell;
        text(
            &p,
            pos2(x, t),
            Align2::CENTER_CENTER,
            format!("x{i}"),
            if panel.col == i { MINT } else { GRAY },
            12.,
        );
        let y = t + 26. + 29.3 * i as f32;
        let mw = panel.processor.probe(&format!("O_MOD{i}")) * 1000.;
        let on = panel.cfg.enabled[i];
        let color = if on { BLUE } else { GRAY };
        let laser = Rect::from_center_size(pos2((l + x0 - 15.) / 2., y), vec2(x0 - l - 12., 25.));
        if ui
            .interact(laser, ui.id().with(("laser", i)), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand)
            .on_hover_text(format!(
                "LD{}  /  {} nm\nClick to switch this carrier {}",
                i + 1,
                1548 + 2 * i,
                if on { "off" } else { "on" }
            ))
            .clicked()
        {
            panel.cfg.enabled[i] = !on;
        }
        let intensity = (mw / panel.cfg.power_mw) as f32;
        p.circle_filled(pos2(l + 3., y), 4., if on { BLUE } else { LINE });
        text(
            &p,
            pos2(l + 15., y),
            Align2::LEFT_CENTER,
            format!("x{i}"),
            color,
            13.,
        );
        text(
            &p,
            pos2(l + 81., y),
            Align2::RIGHT_CENTER,
            if on { format!("{mw:.2}") } else { "OFF".into() },
            color,
            12.,
        );
        let a = pos2(l + 89., y);
        let b = pos2(x0 - 12., y);
        p.line_segment([a, b], Stroke::new(3_f32, LINE));
        p.line_segment(
            [a, a + vec2(bar * intensity, 0.)],
            Stroke::new(3_f32, color),
        );
        p.circle_filled(a + vec2(bar * intensity, 0.), 3., color);
        for j in 0..8 {
            let w = panel.cfg.matrix[i][j];
            let center = pos2(x0 + (j as f32 + 0.5) * cell, y);
            let rect = Rect::from_center_size(center, vec2(cell - 4., 25.));
            let resp = ui.interact(rect, ui.id().with(("weight", i, j)), Sense::click());
            if resp.clicked() {
                panel.row = i;
                panel.col = j;
            }
            if resp.double_clicked() {
                panel.cfg.matrix[i][j] = -w;
            }
            let selected = i == panel.row && j == panel.col;
            let accent = if w > 0. { MINT } else { PEACH };
            let base = if i == panel.row || j == panel.col {
                LINE
            } else {
                CARD
            };
            let fill = mix(base, accent, 0.55 * w.abs() as f32);
            p.rect_filled(rect, 4, fill);
            if selected || resp.hovered() {
                p.rect_stroke(
                    rect,
                    4,
                    Stroke::new(if selected { 2_f32 } else { 1_f32 }, INK),
                    StrokeKind::Inside,
                );
            }
            let s = if w == 0. {
                "0".to_string()
            } else if w.abs() == 1. {
                format!("{w:+.0}")
            } else {
                format!("{w:.2}").replace("0.", ".")
            };
            text(
                &p,
                center,
                Align2::CENTER_CENTER,
                s,
                if w.abs() > 0.72 { BACK } else { INK },
                if w.abs() == 1. { 14. } else { 11. },
            );
            resp.on_hover_cursor(CursorIcon::PointingHand)
                .on_hover_text(format!(
                    "W{}    x{j} → y{i}     {w:+.2}\nClick to select. Double-click to invert.",
                    8 * i + j + 1
                ));
        }
        let start = x1 + 13.;
        let end = r - 88.;
        let mid = (start + end) / 2.;
        let v = latest.map_or(0., |a| a.actual[i] as f32);
        let clipped = latest.is_some_and(|a| a.reading.clipped[i]);
        let c = if clipped { PEACH } else { MINT };
        let rect = Rect::from_min_max(pos2(x1 + 7., y - 12.), pos2(r + 6., y + 12.));
        let response = ui.interact(rect, ui.id().with(("output", i)), Sense::click());
        if response.clicked() {
            panel.row = i;
        }
        if panel.row == i || response.hovered() {
            p.rect_filled(rect, 4, Color32::from_rgb(32, 55, 65));
        }
        p.line_segment([pos2(start, y), pos2(end, y)], Stroke::new(3_f32, LINE));
        p.vline(mid, (y - 5.)..=(y + 5.), Stroke::new(1_f32, GRAY));
        p.line_segment(
            [
                pos2(mid, y),
                pos2(mid + (v / 8.).clamp(-1., 1.) * (end - mid), y),
            ],
            Stroke::new(3_f32, c),
        );
        text(
            &p,
            pos2(r - 31., y),
            Align2::RIGHT_CENTER,
            if latest.is_some() {
                format!("{v:+.2}")
            } else {
                "—".into()
            },
            c,
            13.,
        );
        text(
            &p,
            pos2(r, y),
            Align2::RIGHT_CENTER,
            format!("y{i}"),
            if i == panel.row { MINT } else { GRAY },
            13.,
        );
        if let Some(a) = latest {
            response
                .on_hover_cursor(CursorIcon::PointingHand)
                .on_hover_text(format!(
                    "ADC{}  code {}    ideal {:+.3}\nClick to show row on the scope.",
                    i + 1,
                    a.reading.code[i],
                    a.ideal[i]
                ));
        }
    }
}

fn axes(ui: &mut Ui, h: f32) -> (Painter, Rect, Response) {
    let (area, response) = ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::hover());
    let paint = ui.painter_at(area);
    paint.rect_filled(area, 8, BACK);
    let r = Rect::from_min_max(area.min + vec2(46., 14.), area.max - vec2(18., 23.));
    for i in 0..=12 {
        paint.vline(
            r.left() + r.width() * i as f32 / 12.,
            r.y_range(),
            Stroke::new(0.7_f32, LINE),
        );
    }
    for i in 0..=4 {
        paint.hline(
            r.x_range(),
            r.top() + r.height() * i as f32 / 4.,
            Stroke::new(0.7_f32, LINE),
        );
    }
    (paint, r, response)
}
pub(super) fn scope(panel: &Panel, ui: &mut Ui) {
    let (p, r, response) = axes(ui, 155.);
    let len = panel.history.len();
    let row = panel.row;
    let max = panel
        .history
        .iter()
        .map(|y| y.ideal[row].abs().max(y.actual[row].abs()))
        .fold(1., f64::max)
        .ceil() as f32;
    for k in [-1., 0., 1.] {
        text(
            &p,
            pos2(r.left() - 8., r.center().y - k * r.height() * 0.5),
            Align2::RIGHT_CENTER,
            format!("{:.0}", max * k),
            GRAY,
            11.,
        );
    }
    let x = |i: usize| r.right() - r.width() * (len - 1 - i) as f32 / (super::HISTORY - 1) as f32;
    for ideal in [true, false] {
        let pts: Vec<_> = panel
            .history
            .iter()
            .enumerate()
            .map(|(i, a)| {
                let v = if ideal { a.ideal[row] } else { a.actual[row] };
                pos2(x(i), r.center().y - v as f32 * r.height() / (2. * max))
            })
            .collect();
        if let Some(last) = pts.last() {
            let color = if ideal { BLUE } else { MINT };
            p.circle_filled(*last, 3.2, color);
            p.add(Shape::line(
                pts,
                Stroke::new(if ideal { 1.5_f32 } else { 2.1_f32 }, color),
            ));
        }
    }
    text(
        &p,
        r.left_bottom() + vec2(0., 12.),
        Align2::LEFT_CENTER,
        format!("{len} returned vectors"),
        GRAY,
        11.,
    );
    text(
        &p,
        r.right_bottom() + vec2(0., 12.),
        Align2::RIGHT_CENTER,
        "latest",
        GRAY,
        11.,
    );
    if let Some(cursor) = response.hover_pos()
        && len > 0
        && cursor.x >= x(0)
    {
        let i = ((r.right() - cursor.x).max(0.) / r.width() * (super::HISTORY - 1) as f32).round()
            as usize;
        let index = (len - 1).saturating_sub(i);
        p.vline(x(index), r.y_range(), Stroke::new(1_f32, GRAY));
        let a = &panel.history[index];
        response.on_hover_text(format!(
            "Vector {}   y{row}\nADC {:+.4}   ideal {:+.4}\nError {:+.4}",
            a.input.index,
            a.actual[row],
            a.ideal[row],
            a.actual[row] - a.ideal[row]
        ));
    }
}

pub(super) fn response(ui: &mut Ui, cfg: &Settings) {
    let (p, r, _) = axes(ui, 178.);
    let limit = cfg.rate * 0.5;
    let x = |f: f64| r.left() + r.width() * (f / limit) as f32;
    let y = |d: f64| r.top() + r.height() * (-d / 12.).clamp(0., 1.) as f32;
    let points = (0..=200)
        .map(|i| {
            let f = limit * i as f64 / 200.;
            pos2(x(f), y(20. * cfg.magnitude(f).log10()))
        })
        .collect();
    for d in [0., -3., -6., -9., -12.] {
        text(
            &p,
            pos2(r.left() - 7., y(d)),
            Align2::RIGHT_CENTER,
            format!("{d:.0}"),
            GRAY,
            11.,
        );
    }
    p.add(Shape::line(points, Stroke::new(2.4_f32, MINT)));
    let bw = cfg.bandwidth();
    p.vline(x(bw), r.y_range(), Stroke::new(1_f32, BLUE));
    p.circle_filled(pos2(x(bw), y(-3.01)), 4., BLUE);
    if limit >= 10. {
        p.vline(x(10.), r.y_range(), Stroke::new(1_f32, PEACH));
    }
    text(
        &p,
        r.left_bottom() + vec2(0., 12.),
        Align2::LEFT_CENTER,
        "0 GHz",
        GRAY,
        11.,
    );
    text(
        &p,
        r.right_bottom() + vec2(0., 12.),
        Align2::RIGHT_CENTER,
        format!("{limit:.1} GHz"),
        GRAY,
        11.,
    );
    text(
        &p,
        r.left_bottom() + vec2(6., -10.),
        Align2::LEFT_CENTER,
        format!("-3 dB   {bw:.2} GHz"),
        BLUE,
        12.,
    );
}
