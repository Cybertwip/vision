use crate::{
    optics::{IDENTITY, LANES, OpticalPath, STEPS, Settings},
    processor::{Output, Processor},
    wiring::BOARD,
};
use std::{array, f64::consts::TAU, io::Write};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pattern {
    Wave,
    Walking,
    Random,
    Hold,
}

impl Pattern {
    pub const ALL: [Self; 4] = [Self::Wave, Self::Walking, Self::Random, Self::Hold];
    pub fn label(self) -> &'static str {
        match self {
            Self::Wave => "Sine",
            Self::Walking => "Walking 1",
            Self::Random => "Random",
            Self::Hold => "Manual",
        }
    }
    pub fn generate(self, t: u64, manual: u64) -> u64 {
        match self {
            Self::Hold => manual,
            Self::Walking => 1u64 << (t % 64),
            Self::Wave => u64::from_le_bytes(array::from_fn(|i| {
                let phase = (t % 64) as f64 / 64. * (i + 1) as f64 + i as f64 / 12.;
                (127.5 + 120. * (phase * TAU).sin()).round() as u8
            })),
            Self::Random => {
                let mut x = t.wrapping_add(1);
                for _ in 0..3 {
                    x ^= x << 13;
                    x ^= x >> 7;
                    x ^= x << 17;
                }
                x
            }
        }
    }
}

/// Fractional host service. No accumulation of unlimited credit during idle time.
#[derive(Default)]
pub struct Host {
    tx: f64,
    rx: f64,
    pending: Option<u64>,
}
impl Host {
    fn grant(credits: &mut f64, capacity: f64, rate: f64) -> bool {
        *credits += (capacity / (rate * 8.)).clamp(0., 1.);
        if *credits >= 1. - 1e-12 {
            *credits -= 1.;
            true
        } else {
            false
        }
    }
    pub fn step(
        &mut self,
        p: &mut Processor,
        next: Option<u64>,
        tx_gbs: f64,
        rx_gbs: f64,
    ) -> Option<Output> {
        let rate = p.settings().rate;
        if self.pending.is_none() && Self::grant(&mut self.tx, tx_gbs, rate) {
            self.pending = next;
        }
        let tick = p.tick(self.pending, Self::grant(&mut self.rx, rx_gbs, rate));
        if tick.accepted {
            self.pending = None;
        }
        tick.output
    }
}

pub fn write_header(mut out: impl Write) -> std::io::Result<()> {
    write!(out, "index,tx_slot,rx_slot,latency_ps,tx_hex,rx_hex")?;
    for i in 0..LANES {
        write!(out, ",x{i},ideal{i},adc{i},actual{i},clip{i}")?;
    }
    writeln!(out)
}
pub fn write_row(mut out: impl Write, cfg: &Settings, y: &Output) -> std::io::Result<()> {
    write!(
        out,
        "{},{},{},{:.4},{:016X},{:016X}",
        y.input.index,
        y.input.sent,
        y.received,
        y.latency() as f64 * cfg.period_ps(),
        y.input.word,
        y.word()
    )?;
    for (i, x) in y.input.word.to_le_bytes().into_iter().enumerate() {
        write!(
            out,
            ",{x},{:.7},{},{:.7},{}",
            y.ideal[i], y.reading.code[i], y.actual[i], y.reading.clipped[i] as u8
        )?;
    }
    writeln!(out)
}

/// Synchronous detection of the fundamental before quantization. Drive the
/// identity path at a coherent FFT bin. Count the baseband input amplitude
/// at the digital interface and output over all 64 substeps of each slot.
pub fn sweep_point(cfg: &Settings, bin: usize, period: usize) -> f64 {
    assert!(bin > 0 && bin * 2 < period);
    let cfg = Settings {
        matrix: IDENTITY,
        bias: 0.,
        enabled: [true; LANES],
        noise: false,
        ..cfg.clone()
    };
    let mut nets = vec![0.; BOARD.nets.len()];
    let mut path = OpticalPath::new(&cfg, &mut nets);
    let omega = TAU * bin as f64 / period as f64;
    let mut x = (0., 0.);
    let mut y = (0., 0.);
    for t in 0..(period + 64) {
        let phase = omega * t as f64;
        let drive = (127.5 + 36. * phase.sin()).round() as u8;
        path.advance(&cfg, &mut nets, [drive; LANES]);
        if t < 64 {
            continue;
        }
        x.0 += phase.cos() * drive as f64 / 255.;
        x.1 += phase.sin() * drive as f64 / 255.;
        for (i, v) in path.samples.iter().enumerate() {
            let a = phase + omega * (i + 1) as f64 / STEPS as f64;
            y.0 += a.cos() * v[0];
            y.1 += a.sin() * v[0];
        }
    }
    y.0.hypot(y.1) / x.0.hypot(x.1) / STEPS as f64 / cfg.scale()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn default_chain_clears_10_ghz() {
        let cfg = Settings::default();
        assert!(cfg.bandwidth() > 10.);
        for bin in [19, 20, 24] {
            let a = sweep_point(&cfg, bin, 64);
            let f = bin as f64 * cfg.rate / 64.;
            assert!((a - cfg.magnitude(f)).abs() < 0.035, "{f} GHz {a}");
            assert_eq!(a.powi(2) > 0.5, f < 10.91);
        }
        assert!(Settings { rate: 25., ..cfg }.bandwidth() < 10.);
    }
    #[test]
    fn host_limits_throughput_without_drops() {
        let mut host = Host::default();
        let mut p = Processor::new(Settings::default());
        for _ in 0..1024 {
            let w = p.stats.sent;
            if let Some(y) = host.step(&mut p, Some(w), 256., 64.) {
                assert_eq!(y.input.word, p.stats.received - 1);
            }
        }
        assert!((7.8..=8.).contains(&p.stats.throughput(32.)));
        assert!(p.stats.stalls > 0);
    }
    #[test]
    fn signs_extinction_saturation_and_noise() {
        let run = |cfg: Settings| {
            let mut p = Processor::new(cfg);
            (0..48)
                .filter_map(|_| p.tick(Some(0xff00), true).output)
                .map(|y| y.reading)
                .collect::<Vec<_>>()
        };
        let base = Settings::default();
        let y = run(base.clone());
        assert_eq!(&y.last().unwrap().code[..4], &[13, -13, 13, -13]);
        let mut off = base.clone();
        off.enabled[1] = false;
        assert_eq!(run(off).last().unwrap().code, [0; 8]);
        let sat = Settings {
            gain: 1500.,
            power_mw: 15.,
            loss_db: 0.,
            ..base.clone()
        };
        assert!(run(sat).last().unwrap().clipped.iter().all(|&clip| clip));
        let noisy = Settings {
            noise: true,
            gain: 1500.,
            ..base
        };
        let codes = || {
            run(noisy.clone())
                .into_iter()
                .map(|y| y.code)
                .collect::<Vec<_>>()
        };
        assert_eq!(codes(), codes());
        assert!(codes().windows(2).any(|w| w[0] != w[1]));
    }
}
