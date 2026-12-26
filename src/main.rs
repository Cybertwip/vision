#![cfg_attr(all(windows, not(test)), windows_subsystem = "windows")]

#[cfg(feature = "desktop")]
mod ui;

use anyhow::{Context, Result, bail, ensure};
use std::{
    env, fs,
    io::{BufWriter, Write},
};
use vision::{
    optics::{IDENTITY, Settings},
    processor::Processor,
    wiring::BOARD,
    workload::{Host, Pattern, sweep_point, write_header, write_row},
};

const HELP: &str = "Vision 64   /   photonic processor
  vision                          Open the desktop simulator
  vision --run N [options]        Return N 64-bit vectors
  vision --input FILE [options]   Process one hexadecimal u64 per line
  vision --sweep [--rate GHz]     Sweep the small-signal response
  vision --check                  Check the embedded wiring and loopback

Options
  --rate GHz        5 to 100, default 32 Gbaud
  --tx GB/s         Host input service rate, default 256
  --rx GB/s         Host output service rate, default 256
  --word HEX        Repeat a 64-bit word, lane zero in the low byte
  --random          Deterministic pseudo-random stream
  --identity        Use a unit matrix instead of the Hadamard transform
  --matrix FILE     Eight rows of eight weights in [-1,1], CSV
  --power mW        Optical power per carrier, 0.1 to 15
  --gain OHM        TIA transimpedance, 50 to 1500
  --loss dB         Excess loss, 0 to 20
  --noise           Sample shot and receiver noise
  --csv FILE        Save every returned vector and its reference values";

fn hex(s: &str) -> Result<u64> {
    let s = s.trim().trim_start_matches("0x").replace('_', "");
    Ok(u64::from_str_radix(&s, 16).context("Expected a hexadecimal 64-bit word")?)
}
fn cli(args: Vec<String>) -> Result<()> {
    let mut cfg = Settings::default();
    let (mut rx, mut tx) = (256., 256.);
    let mut count = None;
    let mut input = Vec::new();
    let mut csv = None;
    let mut pattern = Pattern::Wave;
    let mut word = 0;
    let mut sweep = false;
    let mut check = false;
    let mut iter = args.into_iter();
    while let Some(key) = iter.next() {
        let mut value = || {
            iter.next()
                .with_context(|| format!("Missing argument to {key}"))
        };
        match key.as_str() {
            "--help" | "-h" => {
                println!("{HELP}");
                return Ok(());
            }
            "--run" => count = Some(value()?.parse::<u64>()?),
            "--rate" => cfg.rate = value()?.parse()?,
            "--rx" => rx = value()?.parse()?,
            "--tx" => tx = value()?.parse()?,
            "--word" => {
                word = hex(&value()?)?;
                pattern = Pattern::Hold;
            }
            "--input" => {
                let file = fs::read_to_string(value()?)?;
                input = file
                    .lines()
                    .filter(|s| !s.trim().is_empty())
                    .map(hex)
                    .collect::<Result<_>>()?;
                ensure!(!input.is_empty(), "Input contains no words");
            }
            "--matrix" => {
                let file = fs::read_to_string(value()?)?;
                let rows = file.lines().collect::<Vec<_>>();
                ensure!(rows.len() == 8, "Expected eight matrix rows");
                for (row, line) in cfg.matrix.iter_mut().zip(rows) {
                    let v = line
                        .split(',')
                        .map(|s| s.trim().parse::<f64>())
                        .collect::<std::result::Result<Vec<_>, _>>()?;
                    *row = v
                        .try_into()
                        .map_err(|_| anyhow::anyhow!("Expected eight columns"))?;
                }
            }
            "--identity" => cfg.matrix = IDENTITY,
            "--random" => pattern = Pattern::Random,
            "--power" => cfg.power_mw = value()?.parse()?,
            "--gain" => cfg.gain = value()?.parse()?,
            "--loss" => cfg.loss_db = value()?.parse()?,
            "--noise" => cfg.noise = true,
            "--csv" => csv = Some(value()?),
            "--sweep" => sweep = true,
            "--check" => check = true,
            _ => bail!("Unknown argument {key}\n{HELP}"),
        }
    }
    ensure!(
        cfg.valid() && (0.1..=1000.).contains(&rx) && (0.1..=1000.).contains(&tx),
        "Invalid configuration or host bandwidth (0.1 to 1000 GB/s).\n{HELP}"
    );
    if sweep {
        println!("frequency_GHz,linear_model_dB,simulated_dB");
        for bin in 1..64 {
            let f = cfg.rate * bin as f64 / 128.;
            println!(
                "{f:.5},{:.4},{:.4}",
                20. * cfg.magnitude(f).log10(),
                20. * sweep_point(&cfg, bin, 128).log10()
            );
        }
        return Ok(());
    }
    if check {
        let mut p = Processor::new(Settings {
            matrix: IDENTITY,
            ..Default::default()
        });
        for i in 0..128 {
            let y = p.tick(Some(1u64 << (i % 64)), true).output;
            if let Some(y) = y {
                ensure!(
                    y.input.word == 1u64 << (y.input.index % 64) && y.latency() == 9,
                    "Word or latency mismatch"
                );
                if y.input.index % 8 == 7 {
                    ensure!(
                        y.reading.code[(y.input.index / 8 % 8) as usize] > 0,
                        "Inactive optical lane"
                    );
                }
            }
        }
        ensure!(
            p.signals.iter().all(|v| v.is_finite()) && p.stats.received == 119,
            "Missing data"
        );
        println!(
            "PASS   64-bit loopback, 8 optical lanes, {} parts, {} nets, {} pins",
            BOARD.parts.len(),
            BOARD.nets.len(),
            BOARD.pin_count()
        );
        return Ok(());
    }
    ensure!(
        input.is_empty() || count.is_none(),
        "Choose --input or --run"
    );
    let count = count.unwrap_or(input.len() as u64);
    ensure!(count > 0, "{HELP}");
    let mut log = csv.map(fs::File::create).transpose()?.map(BufWriter::new);
    if let Some(f) = &mut log {
        write_header(f)?;
    }
    let mut p = Processor::new(cfg.clone());
    let mut host = Host::default();
    let mut last = None;
    while p.stats.received < count {
        let i = p.stats.sent;
        let x = (i < count).then(|| {
            if input.is_empty() {
                pattern.generate(i, word)
            } else {
                input[i as usize]
            }
        });
        if let Some(y) = host.step(&mut p, x, tx, rx) {
            if let Some(f) = &mut log {
                write_row(f, &cfg, &y)?;
            }
            last = Some(y);
        }
    }
    if let Some(f) = &mut log {
        f.flush()?;
    }
    let y = last.unwrap();
    println!(
        "Vision 64   8 x 8   {:.2} Gbaud   {:.3} ps/slot   {:.3} GHz modeled bandwidth",
        cfg.rate,
        cfg.period_ps(),
        cfg.bandwidth()
    );
    println!(
        "{} vectors in {} slots   {:.3} Gvectors/s   {} stalls   {} clipped lanes   RMSE {:.5}",
        count,
        p.stats.slots,
        p.stats.throughput(cfg.rate),
        p.stats.stalls,
        p.stats.clips,
        p.stats.rmse()
    );
    println!(
        "TX {:016X}    RX {:016X}    {:.2} ps latency",
        y.input.word,
        y.word(),
        y.latency() as f64 * cfg.period_ps()
    );
    println!("Ideal  {:.3?}\nActual {:.3?}", y.ideal, y.actual);
    Ok(())
}

fn main() -> Result<()> {
    let args: Vec<_> = env::args()
        .skip(1)
        .filter(|a| !a.starts_with("-psn_"))
        .collect();
    #[cfg(feature = "desktop")]
    if args.is_empty() {
        return ui::open();
    }
    #[cfg(windows)]
    {
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn AttachConsole(process: u32) -> i32;
        }
        // A GUI-subsystem executable can reuse the parent's terminal in CLI mode.
        unsafe {
            AttachConsole(u32::MAX);
        }
    }
    cli(args)
}
