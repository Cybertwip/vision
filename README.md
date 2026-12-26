# Vision 64

A Rust simulator for a buffered photonic matrix processor, with one wired KiCad sheet and a routed 3D demonstration board. Every transfer carries **one 64-bit word**. The optical core operates on **eight parallel 8-bit lanes** and 64 signed weights. This represents vector arithmetic. It does not provide a 64-bit scalar ALU or 64-bit analog precision.

[Simulator preview](docs/Simulator.png) · [Unified schematic](docs/Vision.pdf) · [Board render](docs/Vision-3D.png) · [Grouped BOM](hardware/BOM.csv) · [Pin map](hardware/connections.csv)

## Launch

Extract the archive for your platform. The current builds target x86-64. The executable embeds the pin map and runs independently of KiCad.

| Package in `dist/` | Start |
| --- | --- |
| `Vision64-macOS.zip` | Open `Vision 64.app` on Intel macOS. The bundle has a local ad hoc signature and no notarization. |
| `Vision64-Windows.zip` | Open `Vision 64.exe`. |
| `Vision64-Linux.tar.gz` | Run `./Vision64-Linux/vision` with X11 or XWayland, OpenGL and glibc 2.28 or later. |
| `Vision64-KiCad.zip` | Keep the extracted directories together and open `hardware/Vision.kicad_pro` in KiCad 9. |

The desktop uses the dark instrument panels, rotary controls and color scheme of the Magnos simulator. The Rust engine advances in discrete slots. Playback speed controls how many slots you see per frame, independently of the simulated clock.

1. On **Processor**, select **Identity** and choose **Manual** in **Host DMA**. Enter `FEDCBA9876543210` and press **Apply**. Lane 0 receives `10` hex and lane 7 receives `FE`. The last two hex digits always belong to lane 0.
2. Press **Space** to pause. Use **Step** to advance a slot. At the default settings, a word takes nine slots to return with an empty pipeline. After settling, this identity example gives `0D0B090806040201`. The return word contains signed two’s-complement ADC codes. The plot compares the calibrated values with the mathematical result.
3. Choose **Hadamard**. Click a matrix cell and drag its weight, or double-click to invert it. Click an input at the left to disable its laser, or a result at the right to follow that row. Link and weight changes restart the pipeline.
4. Try **Probe pins** on W12. Click `O_P13` to trace its positive optical output to MX3. In **Wiring**, search by reference or net, or use `=O_P13` for an exact net match. Hover over the net for its terminals.
5. Reduce **RX** to 64 GB/s and watch the return FIFO fill. Set it to zero to stop the reader. The sequencer reserves space for in-flight results before issuing more work. **Copy CSV** copies up to 128 returned vectors.

## Data path

| Stage | KiCad references | Behavior |
| --- | --- | --- |
| Host and buffers | U1, U2, U3, U4 | Ready/valid 64-bit DMA, two 64-word SRAM FIFOs, issue, sample and commit strobes |
| Clock and supply | X1, J1, U5, U6 | Ideal clock and rails, static configuration, eight laser setpoints, eight modulator biases and 64 weight trims |
| Encoder | DA1–8, A1–8, LD1–8, M1–8 | Inverse-transfer LUT, 8-bit DAC, RF driver, continuous-wave carrier and thin-film lithium niobate Mach–Zehnder modulator |
| Optical matrix | S1–8, W1–64, MX1–16 | Eight equal-power splitters, 64 complementary weight cells and two wavelength combiners per output row |
| Decoder | PD1–16, T1–8, AD1–8 | Paired InGaAs PIN photodiodes, differential transimpedance amplifiers and bipolar 8-bit ADCs |

The default optical model uses eight 5 mW carriers from 1548 to 1562 nm in 2 nm steps. An unsigned input byte is normalized to `x / 255`. The LUT approximates the inverse of the modulator’s sine-squared transfer. The RF gain is 3 and the assumed half-wave voltage is 3 V. Excess loss defaults to 3 dB at modulation and 3 dB at recombination, in addition to the eight-way split.

For input column c and output row r, cell `W(8r + c + 1)` divides its incident power P into `P(1+w)/2` and `P(1−w)/2` with w in [−1, 1]. The two detectors subtract the weighted sums through the TIA. The model assumes 0.8 A/W responsivity, 400 Ω transimpedance and a ±0.5 V ADC range. The last substep of each slot is sampled. ADC quantization, settling, clipping and optional seeded receiver and shot noise affect the returned codes. Identity weights therefore preserve the lane assignment while the gain and quantization determine the code.

The device concepts draw on [thin-film lithium niobate modulators](https://opg.optica.org/aop/abstract.cfm?uri=aop-13-2-242), [wavelength weighting and balanced detection](https://www.nature.com/articles/s44172-025-00395-5) and [InGaAs photodiodes](https://www.hamamatsu.com/eu/en/news/featured-products_and_technologies/2024/meeting-optical-communication-demands.html). The numerical parameters above are simulation choices.

## The 10 GHz target

At **32 Gbaud** each input vector occupies 31.25 ps. Sustained operation at one vector per slot needs **256 GB/s in each direction**. That corresponds to an ideal 2.048 trillion multiply-accumulates per simulated second. The unloaded latency is 281.25 ps, comprising one ingress slot, two DAC slots, two optical flight slots, three ADC slots and one return slot. The model rounds the assumed 62.5 ps optical flight up to whole slots at other rates.

**Link model** plots the linearized baseband response including the DAC hold and first-order poles at 45, 55, 70, 50, 40 and 45 GHz for the DAC, RF, modulator, detector, TIA and ADC. The predicted half-power bandwidth is **10.909 GHz**. The [tone sweep](docs/response.csv) independently drives the time-domain identity path at 64 substeps per symbol and measures its fundamental before ADC quantization.

| Tone | Linear model | Simulated response |
| --- | ---: | ---: |
| 10.00 GHz | −2.5244 dB | −2.5316 dB |
| 10.75 GHz | −2.9221 dB | −2.9730 dB |
| 11.00 GHz | −3.0615 dB | −3.1129 dB |

These numbers describe the simulated optical link. They do not establish hardware bandwidth, a real host transfer rate or the speed of the desktop computer.

## KiCad and physical scope

Open the board in PCB Editor and choose **View → 3D Viewer** (Alt+3). Keep `Vision.pretty`, `Vision.3dshapes`, the symbol library and both library tables next to the project. The display includes 160 module bodies and one optical overlay anchored at J1. The guide colors show CW light in gold, modulated inputs in blue and complementary outputs in teal and orange.

The schematic uses uninterrupted wires and junctions for all 622 nets and 1,499 pins. A single label names each connected tree. On the 515.2 × 690.4 mm two-layer carrier, all 224 `O_` paths appear on **User.1** and in the 3D overlay. Each has a separate isolated copper continuity trace between alignment pads so KiCad can check the same endpoints. Copper does not carry the optical signal. KiCad displays geometry and checks connectivity. Rust simulates the signal path.

**This is a functional demonstrator.** The [25-line BOM](hardware/BOM.csv) and [160-placement list](hardware/parts.csv) describe custom modules and package envelopes. No vendor part numbers or qualified land patterns are assigned. The board requires actual component selection, power and thermal design, controlled impedance, clock distribution, matched paths, optical packaging and signal-integrity validation before fabrication. The simulation assumes ideal supplies and clocks, preloaded trim registers and lumped optical delays independent of board geometry. It omits layout parasitics, jitter, crosstalk and thermal drift.

## Build, test and reproduce

From the source checkout with a current stable Rust toolchain and the platform’s native build tools, run the following commands. For command-line use without the desktop dependencies, add `--no-default-features` to the Cargo build command.

```sh
cargo build --release --locked
cargo test --release --locked
cargo clippy --release --locked --all-targets -- -D warnings
target/release/vision --check
target/release/vision --run 24 --identity --word FEDCBA9876543210
target/release/vision --run 4096 --random --rx 64 --csv results.csv
target/release/vision --sweep > response.csv
```

For batch input, use `--input words.hex` in place of `--run N`. Each nonempty line contains a hexadecimal u64. An optional `--matrix weights.csv` supplies eight rows of eight comma-separated signed weights without headers. Output CSV includes the input word, returned word, send and receive slots, latency, ideal products, ADC codes, calibrated values and clipping flags. Run `--help` for all options. The macOS executable inside the bundle is `Vision 64.app/Contents/MacOS/vision`.

With Python 3.10+ and KiCad 9, run `python3 tools/check.py`. Set `KICAD_CLI` to the executable path if needed. The check compares KiCad’s exported pins against the Rust manifest, repeats the connectivity check after removing all labels in a scratch copy, runs ERC and DRC with schematic parity, checks 3D assignments and traces each guide. It refreshes the PDF, BOM and placement list. Reports go under `build/`.

To modify the generated layout, edit `tools/schematic.py`, `tools/routing.py`, `tools/board.py` or `tools/models.py`. Running `python3 tools/board.py` **overwrites** the generated sheet, libraries, board, pin map and models. Preserve hand edits first. Recheck the result and rebuild the simulator after wiring changes. Run `tools/render.sh` to regenerate the 3D preview.

To reproduce all packages on Intel macOS, install the GNU Linux and MinGW cross-linkers and MinGW windres. Use the following commands from the project root.

```sh
rustup target add x86_64-unknown-linux-gnu x86_64-pc-windows-gnu
mkdir -p build
VISION_PREVIEWS=build cargo test --release --locked
cp build/Simulator.png docs/Simulator.png
tools/build.sh
python3 tools/package.py
(cd dist && shasum -a 256 -c SHA256SUMS)
```
