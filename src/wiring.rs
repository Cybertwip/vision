//! Shared pin map. Each KiCad net owns one signal. Component models resolve
//! pin names once, so the hot loop only needs array indices.
use std::{array, collections::BTreeMap, sync::LazyLock};

pub type Net = usize;
pub static BOARD: LazyLock<Board> =
    LazyLock::new(|| Board::parse(include_str!("../hardware/connections.csv")));

#[derive(Debug)]
pub struct Pin {
    pub num: u16,
    pub name: &'static str,
    pub kind: &'static str,
    pub net: Net,
}

#[derive(Debug)]
pub struct Part {
    pub reference: &'static str,
    pub model: &'static str,
    pub value: &'static str,
    pub pins: Vec<Pin>,
}

impl Part {
    pub fn pin(&self, name: &str) -> Net {
        self.pins
            .iter()
            .find(|p| p.name == name)
            .unwrap_or_else(|| panic!("Missing {}.{name}", self.reference))
            .net
    }

    pub fn byte(&self, prefix: &str, lane: usize) -> Byte {
        Byte(array::from_fn(|i| {
            self.pin(&format!("{prefix}{}", lane * 8 + i))
        }))
    }
}

pub struct Wire {
    pub name: &'static str,
    pub terminals: Vec<String>,
    pub source: String,
}

pub struct Board {
    pub parts: BTreeMap<&'static str, Part>,
    pub nets: Vec<Wire>,
    ids: BTreeMap<&'static str, Net>,
}

impl Board {
    fn parse(text: &'static str) -> Self {
        let mut board = Self {
            parts: BTreeMap::new(),
            nets: Vec::new(),
            ids: BTreeMap::new(),
        };
        // Our generated CSV uses comma-free tokens, including the value column.
        for line in text.lines().skip(1) {
            let [reference, model, value, num, name, kind, wire]: [&str; 7] = line
                .split(',')
                .collect::<Vec<_>>()
                .try_into()
                .expect("invalid pin row");
            let net = *board.ids.entry(wire).or_insert_with(|| {
                board.nets.push(Wire {
                    name: wire,
                    terminals: Vec::new(),
                    source: String::new(),
                });
                board.nets.len() - 1
            });
            let part = board.parts.entry(reference).or_insert_with(|| Part {
                reference,
                model,
                value,
                pins: Vec::new(),
            });
            let num = num.parse().unwrap();
            assert_eq!((part.model, part.value), (model, value));
            assert!(!part.pins.iter().any(|p| p.name == name || p.num == num));
            part.pins.push(Pin {
                num,
                name,
                kind,
                net,
            });
            let w = &mut board.nets[net];
            let endpoint = format!("{reference}.{num} {name}");
            if matches!(kind, "output" | "power_out") {
                assert!(w.source.is_empty(), "two drivers on {wire}");
                w.source.clone_from(&endpoint);
            }
            w.terminals.push(endpoint);
        }
        for w in &board.nets {
            assert!(
                w.terminals.len() >= 2 && !w.source.is_empty(),
                "incomplete net {}",
                w.name
            );
        }
        board
    }

    pub fn net(&self, name: &str) -> Net {
        self.ids[name]
    }
    pub fn part(&self, prefix: &str, index: usize) -> &Part {
        &self.parts[format!("{prefix}{}", index + 1).as_str()]
    }
    pub fn pin_count(&self) -> usize {
        self.parts.values().map(|p| p.pins.len()).sum()
    }

    pub fn display(&self, id: Net, v: f64) -> String {
        let n = self.nets[id].name;
        if n.starts_with("O_") || n.starts_with("ILD") {
            format!("{:.3} mW", v * 1e3)
        } else if (n.starts_with("IP") || n.starts_with("IN")) && n.len() == 3 {
            format!("{:.2} µA", v * 1e6)
        } else if n.ends_with("_CLK") {
            format!("{v:.1} GHz")
        } else if n.starts_with('W') {
            format!("{v:+.3}")
        } else if n.starts_with("DAC")
            || n.starts_with("RF")
            || n.starts_with("TIA")
            || n.starts_with("BIAS")
            || n.starts_with('V')
            || n == "GND"
        {
            format!("{v:.4} V")
        } else if v > 0.5 {
            "HIGH".into()
        } else {
            "LOW".into()
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Byte(pub [Net; 8]);
impl Byte {
    pub fn drive(self, nets: &mut [f64], byte: u8) {
        for (i, n) in self.0.into_iter().enumerate() {
            nets[n] = ((byte >> i) & 1) as f64;
        }
    }
    pub fn read(self, nets: &[f64]) -> u8 {
        self.0
            .into_iter()
            .enumerate()
            .fold(0, |acc, (i, n)| acc | (((nets[n] > 0.5) as u8) << i))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bit_order_and_optical_fanout() {
        let b = &*BOARD;
        assert_eq!(
            (b.parts.len(), b.nets.len(), b.pin_count()),
            (160, 622, 1499)
        );
        for i in 0..8 {
            assert_eq!(b.parts["U1"].byte("TX", i), b.parts["U2"].byte("D", i));
            assert_eq!(b.parts["U2"].byte("Q", i), b.part("DA", i).byte("D", 0));
            assert_eq!(b.part("AD", i).byte("Q", 0), b.parts["U3"].byte("D", i));
            assert_eq!(b.parts["U3"].byte("Q", i), b.parts["U1"].byte("RX", i));
            for r in 0..8 {
                let cell = b.part("W", 8 * r + i);
                assert_eq!(cell.pin("IN"), b.part("S", i).pin(&format!("OUT{r}")));
                assert_eq!(cell.pin("TRIM"), b.parts["U6"].pin(&format!("W{r}{i}")));
                for (k, s) in ["PLUS", "MINUS"].iter().enumerate() {
                    assert_eq!(cell.pin(s), b.part("MX", 2 * r + k).pin(&format!("L{i}")));
                    assert_eq!(
                        b.part("MX", 2 * r + k).pin("SUM"),
                        b.part("PD", 2 * r + k).pin("LIGHT")
                    );
                }
            }
        }
    }
}
