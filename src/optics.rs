//! Scalar optical power per wavelength. All internal powers are W, currents A,
//! voltages V. Time is in ns in the filter equations (frequencies in GHz).
use crate::wiring::{BOARD, Net};
use std::{
    array,
    f64::consts::{PI, TAU},
};

pub const STEPS: usize = 64;
pub const LANES: usize = 8;
pub type Matrix = [[f64; LANES]; LANES];
pub const fn weights(identity: bool) -> Matrix {
    let mut m = [[0.; LANES]; LANES];
    let mut r = 0;
    while r < LANES {
        let mut c = 0;
        while c < LANES {
            m[r][c] = if identity {
                if r == c { 1. } else { 0. }
            } else if (r & c).count_ones() % 2 == 0 {
                1.
            } else {
                -1.
            };
            c += 1;
        }
        r += 1;
    }
    m
}
pub const MIX: Matrix = weights(false);
pub const IDENTITY: Matrix = weights(true);
pub const STAGES: [&str; 6] = ["DAC", "RF", "MZM", "PIN", "TIA", "ADC"];
const V_PI: f64 = 3.;
const RESPONSIVITY: f64 = 0.8;
const ADC_RANGE: f64 = 0.5; // bipolar, VREF / 2
const FLIGHT_PS: f64 = 62.5;

#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    pub rate: f64,
    pub power_mw: f64,
    pub loss_db: f64,
    pub gain: f64,
    pub bias: f64,
    pub poles: [f64; 6],
    pub matrix: Matrix,
    pub enabled: [bool; LANES],
    pub noise: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            rate: 32.,
            power_mw: 5.,
            loss_db: 6.,
            gain: 400.,
            bias: 0.,
            poles: [45., 55., 70., 50., 40., 45.],
            matrix: MIX,
            enabled: [true; LANES],
            noise: false,
        }
    }
}

impl Settings {
    pub fn period_ps(&self) -> f64 {
        1000. / self.rate
    }
    pub fn flight_slots(&self) -> usize {
        (FLIGHT_PS / self.period_ps()).ceil() as usize
    }
    pub fn transmission(&self) -> f64 {
        10_f64.powf(-self.loss_db / 10.)
    }
    /// Nominal differential volts for one full-scale unit product. Calibration
    /// stays fixed if a carrier is disabled or the MZM bias is mistuned.
    pub fn scale(&self) -> f64 {
        self.power_mw * 1e-3 * self.transmission() / LANES as f64 * RESPONSIVITY * self.gain
    }
    pub fn product(&self, x: [u8; LANES]) -> [f64; LANES] {
        self.matrix.map(|row| {
            row.into_iter()
                .zip(x)
                .map(|(w, a)| w * a as f64 / 255.)
                .sum()
        })
    }
    /// Linearized around half intensity, including DAC zero-order hold.
    pub fn magnitude(&self, ghz: f64) -> f64 {
        if ghz == 0. {
            return 1.;
        }
        let a = PI * ghz / self.rate;
        self.poles.iter().fold((a.sin() / a).abs(), |h, fc| {
            h / (1. + (ghz / fc).powi(2)).sqrt()
        })
    }
    pub fn bandwidth(&self) -> f64 {
        let (mut lo, mut hi) = (0., self.rate * 0.5);
        for _ in 0..48 {
            let mid = (lo + hi) / 2.;
            if self.magnitude(mid).powi(2) > 0.5 {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        (lo + hi) / 2.
    }
    pub fn valid(&self) -> bool {
        (5.0..=100.0).contains(&self.rate)
            && (0.1..=15.).contains(&self.power_mw)
            && (0.0..=20.).contains(&self.loss_db)
            && (50.0..=1500.).contains(&self.gain)
            && (-0.5..=0.5).contains(&self.bias)
            && self.poles.iter().all(|v| (5.0..=150.).contains(v))
            && self
                .matrix
                .iter()
                .flatten()
                .all(|v| (-1.0..=1.0).contains(v))
    }
}

#[derive(Default, Clone, Copy)]
struct Pole {
    old_input: f64,
    state: f64,
}
impl Pole {
    // Exact held input for the first pole. Use the interval midpoint of
    // successive endpoint samples for each following continuous-time stage.
    fn step(&mut self, v: f64, k: f64) -> f64 {
        self.state += ((v + self.old_input) * 0.5 - self.state) * k;
        self.old_input = v;
        self.state
    }
}

struct Encoder {
    dac: Net,
    rf_in: Net,
    rf: Net,
    drive: Net,
    bias: Net,
    set: Net,
    cw: Net,
    light: Net,
    modulated: Net,
    splitter: Net,
    taps: [Net; LANES],
    dac_state: f64,
    rf_pole: Pole,
    eo_pole: Pole,
}
impl Encoder {
    fn new(i: usize) -> Self {
        let b = &*BOARD;
        let (a, m, l, s) = (
            b.part("A", i),
            b.part("M", i),
            b.part("LD", i),
            b.part("S", i),
        );
        Self {
            dac: b.part("DA", i).pin("VOUT"),
            rf_in: a.pin("VIN"),
            rf: a.pin("RF"),
            drive: m.pin("RF"),
            bias: m.pin("BIAS"),
            set: l.pin("ISET"),
            cw: l.pin("LIGHT"),
            light: m.pin("LIGHT"),
            modulated: m.pin("MOD"),
            splitter: s.pin("IN"),
            taps: array::from_fn(|r| s.pin(&format!("OUT{r}"))),
            dac_state: 0.,
            rf_pole: Pole::default(),
            eo_pole: Pole::default(),
        }
    }
    fn step(&mut self, n: &mut [f64], target: f64, k: &[f64; 6], transmission: f64) {
        self.dac_state += (target - self.dac_state) * k[0];
        n[self.dac] = self.dac_state;
        n[self.rf] = self.rf_pole.step(V_PI * n[self.rf_in], k[1]);
        let voltage = self.eo_pole.step(n[self.drive] + n[self.bias], k[2]);
        n[self.cw] = n[self.set];
        n[self.modulated] =
            n[self.light] * transmission * (PI * voltage / (2. * V_PI)).sin().powi(2);
        for &out in &self.taps {
            n[out] = n[self.splitter] / LANES as f64;
        }
    }
}

struct Weight {
    input: Net,
    trim: Net,
    plus: Net,
    minus: Net,
}
impl Weight {
    fn new(i: usize) -> Self {
        let w = BOARD.part("W", i);
        Self {
            input: w.pin("IN"),
            trim: w.pin("TRIM"),
            plus: w.pin("PLUS"),
            minus: w.pin("MINUS"),
        }
    }
    fn step(&self, n: &mut [f64]) {
        // Calibrated two-port MZI. w = cos(phase), so no power is
        // manufactured by a negative coefficient or a fan-out.
        let power = n[self.input];
        n[self.plus] = power * (1. + n[self.trim]) * 0.5;
        n[self.minus] = power - n[self.plus];
    }
}

struct Branch {
    inputs: [Net; LANES],
    sum: Net,
    light: Net,
    current: Net,
    diode: Pole,
}
impl Branch {
    fn new(i: usize) -> Self {
        let (mux, pd) = (BOARD.part("MX", i), BOARD.part("PD", i));
        Self {
            inputs: array::from_fn(|c| mux.pin(&format!("L{c}"))),
            sum: mux.pin("SUM"),
            light: pd.pin("LIGHT"),
            current: pd.pin("I"),
            diode: Pole::default(),
        }
    }
    fn step(&mut self, n: &mut [f64], delay: &mut f64, k: f64, t: f64) {
        // Different carriers add in power. The delay line sits at the mux
        // output. On exit 'delay' holds the sample for the next round trip.
        let power = self.inputs.iter().map(|&i| n[i]).sum::<f64>() * t;
        n[self.sum] = std::mem::replace(delay, power);
        n[self.current] = self.diode.step(n[self.light] * RESPONSIVITY, k);
    }
}
struct Receiver {
    plus: Net,
    minus: Net,
    voltage: Net,
    input: Net,
    tia: Pole,
    adc: Pole,
}
impl Receiver {
    fn new(i: usize) -> Self {
        let t = BOARD.part("T", i);
        Self {
            plus: t.pin("IP"),
            minus: t.pin("IN"),
            voltage: t.pin("VOUT"),
            input: BOARD.part("AD", i).pin("VIN"),
            tia: Pole::default(),
            adc: Pole::default(),
        }
    }
    fn step(&mut self, n: &mut [f64], k: &[f64; 6], gain: f64) -> f64 {
        n[self.voltage] = self.tia.step(gain * (n[self.plus] - n[self.minus]), k[4]);
        self.adc.step(n[self.input], k[5])
    }
}

pub struct OpticalPath {
    encoders: [Encoder; LANES],
    weights: [Weight; LANES * LANES],
    branches: [Branch; 2 * LANES],
    receivers: [Receiver; LANES],
    delay: Vec<[[f64; 2 * LANES]; STEPS]>,
    cursor: usize,
    k: [f64; 6],
    loss: f64,
    lut: [f64; 256],
    seed: u64,
    /// Continuous ADC front end, before quantization. Available for sweeps.
    pub samples: [[f64; LANES]; STEPS],
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Reading {
    pub code: [i8; LANES],
    pub clipped: [bool; LANES],
}
impl Reading {
    pub fn calibrated(&self, cfg: &Settings) -> [f64; LANES] {
        self.code.map(|c| c as f64 * ADC_RANGE / 128. / cfg.scale())
    }
}

impl OpticalPath {
    pub fn new(cfg: &Settings, n: &mut [f64]) -> Self {
        assert!(cfg.valid());
        let bias = &BOARD.parts["U6"];
        for i in 0..LANES {
            n[bias.pin(&format!("ILD{i}"))] = if cfg.enabled[i] {
                cfg.power_mw * 1e-3
            } else {
                0.
            };
            n[bias.pin(&format!("BIAS{i}"))] = cfg.bias;
            for c in 0..LANES {
                n[bias.pin(&format!("W{i}{c}"))] = cfg.matrix[i][c];
            }
        }
        Self {
            encoders: array::from_fn(Encoder::new),
            weights: array::from_fn(Weight::new),
            branches: array::from_fn(Branch::new),
            receivers: array::from_fn(Receiver::new),
            delay: vec![[[0.; 2 * LANES]; STEPS]; cfg.flight_slots()],
            cursor: 0,
            k: cfg
                .poles
                .map(|f| 1. - (-TAU * f / (cfg.rate * STEPS as f64)).exp()),
            loss: cfg.transmission().sqrt(),
            // 8-bit calibrated LUT pre-distorts the sin^2 transfer curve.
            lut: array::from_fn(|x| {
                (255. * 2. / PI * (x as f64 / 255.).sqrt().asin()).round() / 255.
            }),
            seed: 173219,
            samples: [[0.; LANES]; STEPS],
        }
    }

    pub fn advance(&mut self, cfg: &Settings, n: &mut [f64], x: [u8; LANES]) -> Reading {
        let target = x.map(|x| self.lut[x as usize]);
        for (sample, flight) in self.samples.iter_mut().zip(&mut self.delay[self.cursor]) {
            for (tx, v) in self.encoders.iter_mut().zip(target) {
                tx.step(n, v, &self.k, self.loss);
            }
            for w in &self.weights {
                w.step(n);
            }
            for (b, d) in self.branches.iter_mut().zip(flight) {
                b.step(n, d, self.k[3], self.loss);
            }
            for (a, rx) in sample.iter_mut().zip(&mut self.receivers) {
                *a = rx.step(n, &self.k, cfg.gain);
            }
        }
        self.cursor = (self.cursor + 1) % self.delay.len();
        let mut reading = Reading::default();
        for (i, rx) in self.receivers.iter().enumerate() {
            let mut v = self.samples[STEPS - 1][i];
            if cfg.noise {
                // Independent per-sample input-referred shot and TIA noise.
                let bandwidth = cfg.poles[3].min(cfg.poles[4]).min(cfg.poles[5]) * 1e9;
                let density =
                    2. * 1.602176634e-19 * (n[rx.plus] + n[rx.minus]) + (12e-12_f64).powi(2);
                let sigma = cfg.gain * (density * bandwidth).sqrt();
                v += sigma * gaussian(&mut self.seed);
            }
            reading.clipped[i] = v.abs() > ADC_RANGE;
            reading.code[i] = (v * 128. / ADC_RANGE).round().clamp(-128., 127.) as i8;
        }
        reading
    }
}

fn gaussian(seed: &mut u64) -> f64 {
    let mut uniform = || {
        *seed ^= *seed << 13;
        *seed ^= *seed >> 7;
        *seed ^= *seed << 17;
        ((*seed >> 11) as f64 + 0.5) / (1u64 << 53) as f64
    };
    (-2. * uniform().ln()).sqrt() * (TAU * uniform()).cos()
}
