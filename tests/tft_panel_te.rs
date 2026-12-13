//! The `tft-spi` board's tearing-effect pin, read by an STM32 GPIO port.
//!
//! This test came from rsemu's `tests/tft_panel.rs`, whose other tests are in
//! `rsemu-dev-display`'s `tests/tft_panel.rs`. It is here because the input it
//! wires `TE` to is an `st.gpio`, this crate's, and this crate already depends
//! on the display family; the helpers below are that file's.
//!
//! `tft-spi` has no processor, so the register writes are made straight
//! through the address space.

#![cfg(feature = "dev-stm32")]

mod common;

use crate::common::catalog;
use rsemu_core::clock::GlobalTime;
use rsemu_core::machine::Machine;
use rsemu_core::space::MemAttrs;
use rsemu_core::value::Width;

/// The SPI controller's register block, as the board file maps it.
const SPI: u64 = 0x4000_0000;
const CTRL: u64 = SPI;
const CLKDIV: u64 = SPI + 0x04;
const CS: u64 = SPI + 0x08;
const STATUS: u64 = SPI + 0x0c;
const DATA: u64 = SPI + 0x10;

/// `CTRL`: enable, mode 0, MSB first, **nine-bit words** — the 3-line framing
/// of §9.1, whose first bit is `D/CX`.
const CTRL_9BIT: u64 = (8 << 8) | 1;
/// `STATUS` bit 0.
const BUSY: u64 = 1 << 0;

fn poke(m: &Machine, at: u64, value: u64) {
    m.space("mem")
        .expect("the board has one space")
        .write(at, Width::U32, value, MemAttrs::DEFAULT)
        .expect("inside the map");
}

fn peek(m: &Machine, at: u64) -> u64 {
    m.space("mem")
        .expect("the board has one space")
        .read(at, Width::U32, MemAttrs::DEBUG)
        .expect("inside the map")
}

/// Clock one nine-bit word out and hand back what came in on `MISO`.
fn word(m: &mut Machine, out: u32) -> u8 {
    poke(m, DATA, u64::from(out));
    let mut spins = 0;
    while peek(m, STATUS) & BUSY != 0 {
        m.run_for(GlobalTime::from_nanos(1_000)).expect("it runs");
        spins += 1;
        assert!(spins < 1_000, "a nine-bit transfer never completed");
    }
    (peek(m, DATA) & 0xff) as u8
}

/// One command byte: `D/CX` clear, in the ninth bit.
fn command(m: &mut Machine, byte: u8) {
    word(m, u32::from(byte));
}

/// One parameter byte: `D/CX` set.
fn param(m: &mut Machine, byte: u8) {
    word(m, 0x100 | u32::from(byte));
}

/// A command and its parameters.
fn send(m: &mut Machine, byte: u8, args: &[u8]) {
    command(m, byte);
    for a in args {
        param(m, *a);
    }
}

/// Bring the link up and assert the chip select.
fn open(m: &mut Machine) {
    poke(m, CTRL, CTRL_9BIT);
    poke(m, CLKDIV, 0);
    poke(m, CS, 1);
}
/// `te = true` on a real board: the scheduler, not the test, walks the panel's
/// scan, and a GPIO input wired to `TE` sees the pulse at the rate
/// `FRCTRL2`/`PORCTRL` give (ST7789VW §9.2.18 note 1).
#[test]
fn the_tearing_effect_pin_pulses_at_the_datasheet_frame_rate() {
    const GPIO: u64 = 0x4800_0000;
    let entry = catalog::machine("tft-spi").expect("this build ships tft-spi");
    // The catalog's board, given the panel's 10 MHz oscillator, `te = true`,
    // and a GPIO port whose `IDR` bit 0 is the `TE` pin.
    let mut source = entry.source.replace(
        "object tft \"sitronix.st77xx\" {",
        "osc lcdosc = 10000000 Hz\n  object tft \"sitronix.st77xx\" {\n    clock = lcdosc\n    te = true",
    );
    let end = source.rfind('}').expect("the machine block closes");
    source.insert_str(
        end,
        "  object gpio \"st.gpio\" { variant = \"l4\" }\n  map mem 0x48000000 size 0x30 = gpio\n  wire tft.te -> gpio.in0\n",
    );
    let options = catalog::build_options().expect("the catalog agrees with itself");
    let registry = catalog::registry().expect("a registry");
    let mut m =
        rsemu_core::machine::build(entry.name, &source, &registry, &options).expect("it realizes");

    open(&mut m);
    command(&mut m, 0x11); // SLPOUT
    send(&mut m, 0x35, &[0x00]); // TEON, V-blanking only
    poke(&m, CS, 0);

    // Sample IDR every 20 µs for four frames and note each edge.
    let step_ns = 20_000u64;
    let mut now = 0u64;
    let mut level = false;
    let mut rises = Vec::new();
    let mut highs = Vec::new();
    let mut rose_at = 0u64;
    while now < 70_000_000 {
        m.run_for(GlobalTime::from_nanos(step_ns)).expect("it runs");
        now += step_ns;
        let high = peek(&m, GPIO + 0x10) & 1 != 0;
        if high && !level {
            rises.push(now);
            rose_at = now;
        } else if !high && level {
            highs.push(now - rose_at);
        }
        level = high;
    }
    // 344 lines of 490 clocks at 10 MHz: 16.856 ms, and 24 of them high.
    assert!(rises.len() >= 3, "TE pulsed {} times", rises.len());
    for pair in rises.windows(2) {
        let period = pair[1] - pair[0];
        assert!(
            period.abs_diff(16_856_000) <= step_ns,
            "a frame took {period} ns"
        );
    }
    for width in highs {
        assert!(
            width.abs_diff(1_176_000) <= step_ns,
            "a pulse lasted {width} ns"
        );
    }
}
