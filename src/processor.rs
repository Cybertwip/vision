//! Ready/valid host and a credit-reserved optical pipeline.
//! An issued vector cannot be stopped mid-flight.
use crate::{
    optics::{LANES, OpticalPath, Reading, Settings},
    wiring::{BOARD, Byte},
};
use std::{array, collections::VecDeque};

pub const DEPTH: usize = 64;
pub const DAC_LATENCY: usize = 2;
pub const ADC_LATENCY: usize = 3;
type Word = [Byte; LANES];

struct Bus {
    drive: Word,
    sense: Word,
}
impl Bus {
    fn transfer(&self, n: &mut [f64], x: u64) -> u64 {
        for (byte, pins) in x.to_le_bytes().into_iter().zip(self.drive) {
            pins.drive(n, byte);
        }
        u64::from_le_bytes(self.sense.map(|pins| pins.read(n)))
    }
}

#[derive(Clone, Copy, Default, Debug)]
pub struct Input {
    pub index: u64,
    pub sent: u64,
    pub word: u64,
}
#[derive(Clone, Copy, Default, Debug)]
pub struct Output {
    pub input: Input,
    pub received: u64,
    pub reading: Reading,
    pub ideal: [f64; LANES],
    pub actual: [f64; LANES],
}
impl Output {
    pub fn word(&self) -> u64 {
        u64::from_le_bytes(self.reading.code.map(|v| v as u8))
    }
    pub fn latency(&self) -> u64 {
        self.received - self.input.sent
    }
}

#[derive(Default, Debug)]
pub struct Stats {
    pub slots: u64,
    pub sent: u64,
    pub issued: u64,
    pub received: u64,
    pub stalls: u64,
    pub clips: u64,
    squared_error: f64,
}
impl Stats {
    pub fn rmse(&self) -> f64 {
        (self.squared_error / (self.received.max(1) * LANES as u64) as f64).sqrt()
    }
    pub fn throughput(&self, rate: f64) -> f64 {
        rate * self.received as f64 / self.slots.max(1) as f64
    }
}
#[derive(Default)]
pub struct Tick {
    pub accepted: bool,
    pub output: Option<Output>,
}

struct Delay<T>(VecDeque<Option<T>>);
impl<T> Delay<T> {
    fn new(slots: usize) -> Self {
        Self((0..slots).map(|_| None).collect())
    }
    fn advance(&mut self, v: Option<T>) -> Option<T> {
        self.0.push_back(v);
        self.0.pop_front().unwrap()
    }
}

pub struct Processor {
    cfg: Settings,
    pub stats: Stats,
    pub signals: Vec<f64>,
    tx: Bus,
    din: Bus,
    dout: Bus,
    rx: Bus,
    input: VecDeque<Input>,
    output: VecDeque<Output>,
    reserved: usize,
    dac: Delay<Input>,
    tags: Delay<Input>,
    adc: Delay<(Input, Reading)>,
    path: OpticalPath,
}

impl Processor {
    pub fn new(cfg: Settings) -> Self {
        let b = &*BOARD;
        let word = |part: &str, prefix: &str| array::from_fn(|i| b.parts[part].byte(prefix, i));
        let mut n = vec![f64::NAN; b.nets.len()];
        // Ideal supplies and PLL. The SPI configuration has already latched
        // when slot zero begins. Clock probes report the frequency in GHz.
        for (s, v) in [
            ("VIN5", 5.),
            ("GND", 0.),
            ("VDD", 1.8),
            ("VANA", 3.3),
            ("VPD", 3.3),
            ("VREF", 1.),
            ("RST_N", 1.),
            ("CFG_SCK", 0.),
            ("CFG_CS_N", 1.),
            ("CFG_DATA", 0.),
            ("SLOT_CLK", cfg.rate),
            ("DAC_CLK", cfg.rate),
            ("ADC_CLK", cfg.rate),
        ] {
            n[b.net(s)] = v;
        }
        let path = OpticalPath::new(&cfg, &mut n);
        let mut p = Self {
            tx: Bus {
                drive: word("U1", "TX"),
                sense: word("U2", "D"),
            },
            din: Bus {
                drive: word("U2", "Q"),
                sense: array::from_fn(|i| b.part("DA", i).byte("D", 0)),
            },
            dout: Bus {
                drive: array::from_fn(|i| b.part("AD", i).byte("Q", 0)),
                sense: word("U3", "D"),
            },
            rx: Bus {
                drive: word("U3", "Q"),
                sense: word("U1", "RX"),
            },
            input: VecDeque::with_capacity(DEPTH),
            output: VecDeque::with_capacity(DEPTH),
            reserved: 0,
            stats: Stats::default(),
            dac: Delay::new(DAC_LATENCY),
            tags: Delay::new(cfg.flight_slots()),
            adc: Delay::new(ADC_LATENCY),
            path,
            cfg,
            signals: n,
        };
        // Establish quiescent optical and bus values for the paused view.
        p.tick(None, false);
        p.stats = Stats::default();
        p
    }
    pub fn settings(&self) -> &Settings {
        &self.cfg
    }
    pub fn levels(&self) -> (usize, usize, usize) {
        (self.input.len(), self.reserved, self.output.len())
    }
    pub fn probe(&self, name: &str) -> f64 {
        self.signals[BOARD.net(name)]
    }
    pub fn tick(&mut self, offer: Option<u64>, ready: bool) -> Tick {
        let n = &mut self.signals;
        let mut tick = Tick::default();
        let cycle = self.stats.slots;
        self.stats.slots += 1;
        let b = &*BOARD;
        let bit = |v: bool| if v { 1. } else { 0. };
        n[b.net("RX_READY")] = bit(ready);
        n[b.net("RX_VALID")] = bit(!self.output.is_empty());
        let word = self
            .rx
            .transfer(n, self.output.front().map_or(0, Output::word));
        if ready && let Some(mut y) = self.output.pop_front() {
            y.received = cycle;
            y.reading.code = word.to_le_bytes().map(|v| v as i8);
            y.actual = y.reading.calibrated(&self.cfg);
            y.ideal = self.cfg.product(y.input.word.to_le_bytes());
            self.stats.received += 1;
            self.stats.clips += y.reading.clipped.iter().filter(|&&v| v).count() as u64;
            self.stats.squared_error += y
                .ideal
                .iter()
                .zip(y.actual)
                .map(|(a, b)| (a - b).powi(2))
                .sum::<f64>();
            tick.output = Some(y);
        }

        let space = self.output.len() + self.reserved < DEPTH;
        n[b.net("OUT_SPACE")] = bit(space);
        n[b.net("IN_VALID")] = bit(!self.input.is_empty());
        let issue = space && !self.input.is_empty();
        n[b.net("ISSUE")] = bit(issue);
        let word = self
            .din
            .transfer(n, self.input.front().map_or(0, |x| x.word));
        let vector = if issue {
            self.reserved += 1;
            self.stats.issued += 1;
            Some(Input {
                word,
                ..self.input.pop_front().unwrap()
            })
        } else {
            if !self.input.is_empty() {
                self.stats.stalls += 1;
            }
            None
        };
        n[b.net("TX_READY")] = bit(self.input.len() < DEPTH);
        n[b.net("TX_VALID")] = bit(offer.is_some());
        let word = self.tx.transfer(n, offer.unwrap_or_default());
        if offer.is_some() && self.input.len() < DEPTH {
            self.input.push_back(Input {
                sent: cycle,
                index: self.stats.sent,
                word,
            });
            self.stats.sent += 1;
            tick.accepted = true;
        }

        let transmit = self.dac.advance(vector);
        let samples = transmit.map_or([0; LANES], |x| x.word.to_le_bytes());
        let reading = self.path.advance(&self.cfg, n, samples);
        let tag = self.tags.advance(transmit);
        n[b.net("SAMPLE")] = bit(tag.is_some());
        let result = self.adc.advance(tag.map(|x| (x, reading)));
        n[b.net("COMMIT")] = bit(result.is_some());
        let encoded = result.map_or(0, |(_, a)| u64::from_le_bytes(a.code.map(|c| c as u8)));
        let word = self.dout.transfer(n, encoded);
        if let Some((input, mut reading)) = result {
            reading.code = word.to_le_bytes().map(|v| v as i8);
            self.reserved -= 1;
            self.output.push_back(Output {
                input,
                reading,
                ..Output::default()
            });
        }
        debug_assert!(self.output.len() + self.reserved <= DEPTH);
        debug_assert_eq!(
            self.stats.sent - self.stats.received,
            (self.input.len() + self.reserved + self.output.len()) as u64
        );
        tick
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::optics::IDENTITY;
    #[test]
    fn credits_survive_stalled_reader() {
        let mut p = Processor::new(Settings::default());
        for _ in 0..230 {
            p.tick(Some(p.stats.sent), false);
        }
        assert_eq!(p.levels(), (64, 0, 64));
        assert_eq!(p.stats.sent, 128);
        assert!(p.stats.stalls > 0);
        for i in 0..128 {
            let y = p.tick(None, true).output.unwrap();
            assert_eq!(y.input.index, i);
            assert_eq!(y.input.word, i);
        }
        assert_eq!(p.levels(), (0, 0, 0));
    }
    #[test]
    fn every_net_driven_and_laser_constant() {
        let mut p = Processor::new(Settings::default());
        for i in 0..18 {
            p.tick(Some(if i % 2 == 0 { 0 } else { u64::MAX }), true);
            for (j, &v) in p.signals.iter().enumerate() {
                assert!(v.is_finite(), "{}", BOARD.nets[j].name);
            }
            assert_eq!(p.probe("O_CW0"), 0.005);
            let sum: f64 = (0..8)
                .map(|r| p.probe(&format!("O_P{r}0")) + p.probe(&format!("O_N{r}0")))
                .sum();
            assert!((sum - p.probe("O_MOD0")).abs() < 1e-12);
        }
    }
    #[test]
    fn high_bit_and_end_to_end_delay() {
        let mut p = Processor::new(Settings {
            matrix: IDENTITY,
            ..Settings::default()
        });
        p.tick(Some(0xff00_0000_0000_0000), true);
        for _ in 0..8 {
            assert!(p.tick(None, true).output.is_none());
        }
        let y = p.tick(None, true).output.unwrap();
        assert_eq!(y.latency(), 9);
        // A single-slot pulse is still settling at the sampling instant.
        let lsb = 0.5 / 128. / p.settings().scale();
        assert!((y.actual[7] - 1.).abs() < lsb, "{y:?}");
        assert_eq!(y.reading.code[7], 12);
        assert_eq!(&y.reading.code[..7], &[0; 7]);
    }
}
