mod charts;
mod knob;
mod theme;
use eframe::egui::*;
use std::{
    collections::VecDeque,
    sync::{Arc, LazyLock},
    time::{Duration, Instant},
};
use theme::*;
use vision::{
    optics::{IDENTITY, MIX, STAGES, Settings},
    processor::{DEPTH, Output, Processor},
    wiring::BOARD,
    workload::{Host, Pattern, write_header, write_row},
};

static ICON: LazyLock<Arc<IconData>> = LazyLock::new(|| {
    Arc::new(
        eframe::icon_data::from_png_bytes(include_bytes!("../../assets/vision.png"))
            .expect("Vision app icon"),
    )
});
const HISTORY: usize = 128;

#[derive(PartialEq, Eq, Clone, Copy)]
enum Page {
    Processor,
    Link,
    Wiring,
}
struct Panel {
    logo: TextureHandle,
    processor: Processor,
    cfg: Settings,
    host: Host,
    history: VecDeque<Output>,
    page: Page,
    row: usize,
    col: usize,
    part: String,
    query: String,
    manual: [u8; 8],
    word_edit: String,
    source: Pattern,
    tx: f64,
    rx: f64,
    running: bool,
    next: Instant,
    speed: usize,
    copy_time: Option<Instant>,
}

impl Panel {
    fn new(ctx: &Context) -> Self {
        configure(ctx);
        let logo = ctx.load_texture(
            "chip",
            ColorImage::from_rgba_unmultiplied(
                [ICON.width as usize, ICON.height as usize],
                &ICON.rgba,
            ),
            TextureOptions::LINEAR.with_mipmap_mode(Some(TextureFilter::Linear)),
        );
        let mut panel = Self {
            logo,
            processor: Processor::new(Settings::default()),
            cfg: Settings::default(),
            host: Host::default(),
            history: VecDeque::new(),
            page: Page::Processor,
            row: 1,
            col: 3,
            part: "M1".into(),
            query: String::new(),
            manual: [255, 160, 80, 0, 255, 160, 80, 0],
            word_edit: String::new(),
            source: Pattern::Wave,
            tx: 256.,
            rx: 256.,
            running: true,
            next: Instant::now(),
            speed: 1,
            copy_time: None,
        };
        for _ in 0..144 {
            panel.step();
        }
        panel
    }
    fn reset(&mut self) {
        self.processor = Processor::new(self.cfg.clone());
        self.host = Host::default();
        self.history.clear();
    }
    fn step(&mut self) {
        let input = self
            .source
            .generate(self.processor.stats.sent, u64::from_le_bytes(self.manual));
        if let Some(out) = self
            .host
            .step(&mut self.processor, Some(input), self.tx, self.rx)
        {
            if self.history.len() >= HISTORY {
                self.history.pop_front();
            }
            self.history.push_back(out);
        }
    }
    fn header(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            ui.image((self.logo.id(), vec2(48., 48.)));
            ui.label(RichText::new("Vision 64").size(27.).strong());
            ui.add_space(13.);
            for (page, title) in [
                (Page::Processor, "Processor"),
                (Page::Link, "Link model"),
                (Page::Wiring, "Wiring"),
            ] {
                let selected = self.page == page;
                if ui
                    .add(
                        Button::new(RichText::new(title).color(if selected { MINT } else { GRAY }))
                            .fill(if selected {
                                Color32::from_rgb(25, 56, 58)
                            } else {
                                BACK
                            })
                            .stroke(Stroke::NONE)
                            .corner_radius(7),
                    )
                    .clicked()
                {
                    self.page = page;
                }
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui
                    .add(button("Reset", LINE, 72.))
                    .on_hover_text("Clear the buffers, metrics and traces. Keep the settings.")
                    .clicked()
                {
                    self.reset();
                }
                if ui
                    .add(button("Step", LINE, 68.))
                    .on_hover_text("Pause and advance one slot")
                    .clicked()
                {
                    self.running = false;
                    self.step();
                }
                if ui
                    .add(button(
                        if self.running { "Pause" } else { "Run" },
                        MINT,
                        92.,
                    ))
                    .clicked()
                {
                    self.running = !self.running;
                }
                let color = if self.running { MINT } else { PEACH };
                ui.label(
                    RichText::new(if self.running { "RUNNING" } else { "PAUSED" })
                        .monospace()
                        .color(color),
                );
                let (rect, _) = ui.allocate_exact_size(vec2(10., 10.), Sense::hover());
                ui.painter().circle_filled(rect.center(), 4., color);
            });
        });
    }
    fn metrics(&self, ui: &mut Ui) {
        let s = &self.processor.stats;
        let bw = self.cfg.bandwidth();
        let delivered = s.throughput(self.cfg.rate);
        let values = [
            (
                "SYMBOL PERIOD",
                format!("{:.2} ps", self.cfg.period_ps()),
                INK,
            ),
            (
                "MODEL  -3 dB",
                format!("{bw:.2} GHz"),
                if bw > 10. { MINT } else { PEACH },
            ),
            (
                "HOST RETURN",
                format!("{delivered:.2} Gvec/s"),
                if delivered > 10. { MINT } else { PEACH },
            ),
            ("MAC RATE", format!("{:.3} TMAC/s", delivered * 0.064), BLUE),
            (
                "LATENCY",
                self.history.back().map_or("—".into(), |v| {
                    format!("{:.1} ps", v.latency() as f64 * self.cfg.period_ps())
                }),
                INK,
            ),
            ("RMS ERROR", format!("{:.4}", s.rmse()), INK),
        ];
        Frame::new()
            .fill(CARD)
            .inner_margin(Margin::symmetric(18, 10))
            .corner_radius(10)
            .stroke(Stroke::new(1_f32, LINE))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.columns(6, |columns| {
                    for (ui, (name, value, color)) in columns.iter_mut().zip(values) {
                        ui.spacing_mut().item_spacing.y = 2.;
                        label(ui, name);
                        ui.label(RichText::new(value).size(21.).strong().color(color));
                    }
                });
            });
    }
    fn controls(&mut self, ui: &mut Ui) {
        card(ui, |ui| {
            heading(ui, "Operating point", "X1  /  LD1–8");
            ui.columns(2, |cols| {
                knob::show(
                    &mut cols[0],
                    "SYMBOL CLOCK",
                    &mut self.cfg.rate,
                    5.0..=100.,
                    " GHz",
                    MINT,
                );
                knob::show(
                    &mut cols[1],
                    "CW PER LANE",
                    &mut self.cfg.power_mw,
                    0.1..=15.,
                    " mW",
                    BLUE,
                );
            });
            ui.horizontal(|ui| {
                for rate in [12., 25., 32., 50., 100.] {
                    if ui
                        .selectable_label(
                            (self.cfg.rate - rate).abs() < 0.001,
                            format!("{rate:.0}"),
                        )
                        .clicked()
                    {
                        self.cfg.rate = rate;
                    }
                }
                label(ui, "GHz");
            });
        });
        card(ui, |ui| {
            heading(ui, "Host DMA", "64 BIT");
            ui.horizontal(|ui| {
                label(ui, "INPUT");
                ComboBox::from_id_salt("source")
                    .selected_text(self.source.label())
                    .width(138.)
                    .show_ui(ui, |ui| {
                        for p in Pattern::ALL {
                            ui.selectable_value(&mut self.source, p, p.label());
                        }
                    });
            });
            if self.source == Pattern::Hold {
                ui.horizontal(|ui| {
                    let editor = ui.add(
                        TextEdit::singleline(&mut self.word_edit)
                            .desired_width(177.)
                            .font(TextStyle::Monospace)
                            .hint_text(format!("{:016X}", u64::from_le_bytes(self.manual))),
                    );
                    let parsed = crate::hex(&self.word_edit).ok();
                    let apply = ui.add_enabled(parsed.is_some(), Button::new("Apply"));
                    if (apply.clicked()
                        || (editor.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter))))
                        && let Some(word) = parsed
                    {
                        self.manual = word.to_le_bytes();
                        self.word_edit.clear();
                    }
                });
                if !self.word_edit.is_empty() && crate::hex(&self.word_edit).is_err() {
                    ui.colored_label(PEACH, "Enter up to 16 hex digits.");
                }
                ui.spacing_mut().interact_size.x = 49.;
                for lane in self.manual.chunks_mut(4) {
                    ui.horizontal(|ui| {
                        for x in lane {
                            if ui.add(DragValue::new(x).speed(1.)).changed() {
                                self.word_edit.clear();
                            }
                        }
                    });
                }
                label(ui, "BYTES  0–7     /     LOW FIRST");
            }
            let (a, f, b) = self.processor.levels();
            for (name, count, v, color) in
                [("TX", a, &mut self.tx, MINT), ("RX", b, &mut self.rx, BLUE)]
            {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(name).color(color).monospace());
                    ui.spacing_mut().slider_width = ui.available_width() - 112.;
                    ui.add(Slider::new(v, 0.0..=800.).integer().suffix(" GB/s"));
                });
                ui.add(
                    ProgressBar::new(count as f32 / DEPTH as f32)
                        .fill(color.gamma_multiply(0.55))
                        .text(format!("FIFO     {count} / {DEPTH}"))
                        .desired_height(17.),
                );
            }
            label(
                ui,
                &format!("{f} IN FLIGHT    {} STALLS", self.processor.stats.stalls),
            );
            let bandwidth = self.cfg.rate * 8.;
            ui.colored_label(
                if self.tx.min(self.rx) < bandwidth {
                    PEACH
                } else {
                    GRAY
                },
                format!("Full rate needs {bandwidth:.1} GB/s each way."),
            );
        });
        card(ui, |ui| {
            ui.horizontal(|ui| {
                label(ui, "PLAYBACK");
                for (n, title) in [(1, "1×"), (4, "4×"), (32, "32×")] {
                    ui.selectable_value(&mut self.speed, n, title);
                }
            });
            label(
                ui,
                &format!(
                    "SLOT {:09}    /    {:.2} ns",
                    self.processor.stats.slots,
                    self.processor.stats.slots as f64 / self.cfg.rate
                ),
            );
        });
    }
    fn mesh(&mut self, ui: &mut Ui) {
        card(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new("Optical mesh").size(20.).strong());
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui
                        .selectable_label(self.cfg.matrix == IDENTITY, "Identity")
                        .clicked()
                    {
                        self.cfg.matrix = IDENTITY;
                    }
                    if ui
                        .selectable_label(self.cfg.matrix == MIX, "Hadamard")
                        .clicked()
                    {
                        self.cfg.matrix = MIX;
                    }
                    label(ui, "8 × 8");
                });
            });
            charts::grid(self, ui);
            ui.horizontal(|ui| {
                let k = 8 * self.row + self.col + 1;
                ui.monospace(format!("W{k}    x{}  →  y{}", self.col, self.row));
                ui.spacing_mut().slider_width = 132.;
                ui.add(
                    Slider::new(&mut self.cfg.matrix[self.row][self.col], -1.0..=1.)
                        .fixed_decimals(2)
                        .step_by(0.01),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.small_button("Probe pins").clicked() {
                        self.page = Page::Wiring;
                        self.part = format!("W{k}");
                        self.query.clear();
                    }
                    let a = self
                        .processor
                        .probe(&format!("O_S{}{}", self.row, self.col));
                    label(ui, &format!("{:.1} µW", a * 1e6));
                });
            });
        });
        card(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new("Host readback").size(19.).strong());
                ui.colored_label(MINT, format!("y{}   ADC", self.row));
                ui.colored_label(BLUE, "Ideal");
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let copied = self
                        .copy_time
                        .is_some_and(|t| t.elapsed() < Duration::from_secs(2));
                    if ui
                        .add_enabled(
                            !self.history.is_empty(),
                            Button::new(if copied { "Copied" } else { "Copy CSV" }),
                        )
                        .on_hover_text(
                            "Copy the last 128 returned vectors, including all eight channels",
                        )
                        .clicked()
                    {
                        let mut v = Vec::new();
                        write_header(&mut v).unwrap();
                        for y in &self.history {
                            write_row(&mut v, &self.cfg, y).unwrap();
                        }
                        ui.ctx().copy_text(String::from_utf8(v).unwrap());
                        self.copy_time = Some(Instant::now());
                        ui.ctx().request_repaint_after(Duration::from_secs(2));
                    }
                    let clips = self.processor.stats.clips;
                    if clips > 0 {
                        ui.colored_label(PEACH, format!("{clips} clipped"));
                    }
                });
            });
            charts::scope(self, ui);
            if let Some(y) = self.history.back() {
                ui.horizontal(|ui| {
                    ui.monospace(format!(
                        "TX  {:016X}     RX  {:016X}",
                        y.input.word,
                        y.word()
                    ));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        label(ui, &format!("VECTOR   {}", y.input.index));
                    });
                });
            } else {
                label(ui, "AWAITING FIRST RETURN");
            }
        });
    }
    fn link(&mut self, ui: &mut Ui) {
        card(ui, |ui| {
            heading(ui, "Small-signal response", "DAC HOLD  +  SIX POLES");
            charts::response(ui, &self.cfg);
            ui.label(if self.cfg.bandwidth() > 10. {
                "The modeled chain clears 10 GHz."
            } else {
                "The modeled chain falls below the 10 GHz goal."
            });
            ui.columns(2, |cols| {
                for (i, name) in STAGES.iter().enumerate() {
                    let ui = &mut cols[i % 2];
                    ui.horizontal(|ui| {
                        ui.add_sized([42., 24.], Label::new(*name));
                        ui.spacing_mut().slider_width = ui.available_width() - 110.;
                        ui.add(
                            Slider::new(&mut self.cfg.poles[i], 5.0..=150.)
                                .integer()
                                .suffix(" GHz"),
                        );
                    });
                }
            });
        });
        card(ui, |ui| {
            heading(ui, "Optical link", "MZM  /  WDM  /  BALANCED PIN");
            ui.horizontal_wrapped(|ui| {
                for (name, v, range, suffix) in [
                    ("Loss", &mut self.cfg.loss_db, 0.0..=20., " dB"),
                    ("TIA", &mut self.cfg.gain, 50.0..=1500., " Ω"),
                    ("Bias", &mut self.cfg.bias, -0.5..=0.5, " V"),
                ] {
                    ui.label(name);
                    ui.add(
                        DragValue::new(v)
                            .range(range.clone())
                            .suffix(suffix)
                            .speed((range.end() - range.start()) / 300.)
                            .fixed_decimals(3),
                    );
                }
                ui.checkbox(&mut self.cfg.noise, "Receiver noise");
            });
            ui.horizontal_wrapped(|ui| {
                label(ui, "CARRIERS  /  nm");
                for (i, on) in self.cfg.enabled.iter_mut().enumerate() {
                    ui.checkbox(on, format!("{}", 1548 + i * 2));
                }
            });
            ui.horizontal(|ui| {
                if ui.add(button("Restore defaults", LINE, 120.)).clicked() {
                    self.cfg = Settings::default();
                }
                ui.colored_label(GRAY, "Link or weight edits restart the pipeline.");
            });
            ui.colored_label(GRAY,"The module bandwidths are assumptions. The scope includes filtering, clipping and 8-bit quantization. The chart shows a linearized estimate before quantization.");
        });
    }
    fn wiring(&mut self, ui: &mut Ui) {
        let b = &*BOARD;
        card(ui, |ui| {
            heading(
                ui,
                "KiCad pin inspector",
                &format!(
                    "{} PARTS   /   {} NETS   /   {} PINS",
                    b.parts.len(),
                    b.nets.len(),
                    b.pin_count()
                ),
            );
            ui.horizontal(|ui| {
                ui.add(
                    TextEdit::singleline(&mut self.query)
                        .hint_text("Filter by reference, part or net")
                        .desired_width(245.),
                );
                if ui.small_button("Clear").clicked() {
                    self.query.clear();
                }
                ui.colored_label(GRAY, "Click a net to trace it. Hover for pins.");
            });
            let q = self.query.trim().to_ascii_lowercase();
            let fits = |s: &str| s.to_ascii_lowercase().contains(&q);
            let results: Vec<_> = b
                .parts
                .values()
                .filter(|p| {
                    if let Some(net) = q.strip_prefix('=') {
                        p.pins
                            .iter()
                            .any(|pin| b.nets[pin.net].name.eq_ignore_ascii_case(net))
                    } else {
                        fits(p.reference)
                            || fits(p.value)
                            || p.pins.iter().any(|pin| fits(b.nets[pin.net].name))
                    }
                })
                .collect();
            if !results.is_empty() && !results.iter().any(|p| p.reference == self.part) {
                self.part = results[0].reference.into();
            }
            ui.horizontal_top(|ui| {
                ui.vertical(|ui| {
                    ui.set_width(200.);
                    ScrollArea::vertical()
                        .id_salt("parts")
                        .max_height(464.)
                        .show(ui, |ui| {
                            if results.is_empty() {
                                ui.colored_label(GRAY, "No matches");
                            }
                            for part in results {
                                if ui
                                    .selectable_label(
                                        self.part == part.reference,
                                        format!("{}    {}", part.reference, part.model),
                                    )
                                    .clicked()
                                {
                                    self.part = part.reference.into();
                                }
                            }
                        });
                });
                ui.separator();
                ui.vertical(|ui| {
                    let p = &b.parts[self.part.as_str()];
                    ui.label(
                        RichText::new(format!("{}   {}", p.reference, p.value))
                            .color(MINT)
                            .size(18.),
                    );
                    ScrollArea::vertical()
                        .id_salt(("pins", &self.part))
                        .max_height(430.)
                        .show(ui, |ui| {
                            Grid::new(("inspect", &self.part))
                                .striped(true)
                                .spacing(vec2(16., 4.))
                                .show(ui, |ui| {
                                    for h in ["PIN", "FUNCTION", "NET", "SIGNAL", "TYPE"] {
                                        label(ui, h);
                                    }
                                    ui.end_row();
                                    for pin in &p.pins {
                                        let net = &b.nets[pin.net];
                                        ui.monospace(pin.num.to_string());
                                        ui.monospace(pin.name);
                                        let color = if net.name.starts_with("O_") {
                                            MINT
                                        } else {
                                            BLUE
                                        };
                                        if ui
                                            .add(
                                                Label::new(RichText::new(net.name).color(color))
                                                    .sense(Sense::click()),
                                            )
                                            .on_hover_cursor(CursorIcon::PointingHand)
                                            .on_hover_text(net.terminals.join("\n"))
                                            .clicked()
                                        {
                                            self.query = format!("={}", net.name);
                                        }
                                        ui.monospace(
                                            b.display(pin.net, self.processor.signals[pin.net]),
                                        );
                                        ui.colored_label(GRAY, pin.kind);
                                        ui.end_row();
                                    }
                                });
                        });
                });
            });
        });
    }
    fn show(&mut self, ctx: &Context) {
        if !ctx.wants_keyboard_input() && ctx.input(|i| i.key_pressed(Key::Space)) {
            self.running = !self.running;
        }
        if self.running {
            let now = Instant::now();
            if now >= self.next {
                for _ in 0..self.speed {
                    self.step();
                }
                self.next = now + Duration::from_millis(30);
            }
            ctx.request_repaint_after(self.next.saturating_duration_since(now));
        }
        CentralPanel::default()
            .frame(Frame::new().fill(BACK).inner_margin(18))
            .show(ctx, |ui| {
                self.header(ui);
                self.metrics(ui);
                ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.add_space(2.);
                        ui.horizontal_top(|ui| {
                            ui.vertical(|ui| {
                                ui.set_width(316.);
                                self.controls(ui);
                            });
                            ui.vertical(|ui| {
                                ui.set_width(ui.available_width());
                                match self.page {
                                    Page::Processor => self.mesh(ui),
                                    Page::Link => self.link(ui),
                                    Page::Wiring => self.wiring(ui),
                                }
                            });
                        });
                    });
            });
        if self.processor.settings() != &self.cfg {
            self.reset();
            ctx.request_repaint();
        }
    }
}

fn heading(ui: &mut Ui, title: &str, detail: &str) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(title).size(19.).strong());
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| label(ui, detail));
    });
}

impl eframe::App for Panel {
    fn update(&mut self, ctx: &Context, _: &mut eframe::Frame) {
        self.show(ctx);
    }
}

#[cfg(test)]
mod tests;

pub fn open() -> anyhow::Result<()> {
    let opts = eframe::NativeOptions {
        viewport: ViewportBuilder::default()
            .with_inner_size([1210., 832.])
            .with_min_inner_size([1060., 640.])
            .with_icon(ICON.clone()),
        ..Default::default()
    };
    eframe::run_native(
        "Vision 64",
        opts,
        Box::new(|cc| Ok(Box::new(Panel::new(&cc.egui_ctx)))),
    )
    .map_err(|e| anyhow::anyhow!("{e}"))
}
