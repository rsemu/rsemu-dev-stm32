//! A 254-byte full-duplex SPI1 slave exchange on the U5G9 (rsemu/rsemu#251).
//! The external master clocks one byte per microsecond, giving GPDMA1 time
//! to serve requests 6 and 7 between bytes. No CPU access to either FIFO.
//! RM0456 §68.4.7, §68.4.10–14 and §68.8.

#![cfg(feature = "machine-stm32u5g9-tz")]

mod common;

use std::sync::Arc;

use crate::common::catalog;
use rsemu_bus::spi::{ChipSelect, SpiBus, buses};
use rsemu_core::clock::GlobalTime;
use rsemu_core::machine::Machine;
use rsemu_core::space::MemAttrs;
use rsemu_core::value::Width;

const BOARD: &str = r#"
include "stm32u5g9-tz.machine"
machine "u5g9-spi-slave" extends "stm32u5g9-tz" {
  replace object spi1 "stm32.spi-h7" {
    clock = pclk2, variant = "u5", fifo = 16, link = "transactional",
    bus = "spi1", slave = true
  }
}
"#;

const SPI: u64 = 0x4001_3000;
const SR: u64 = SPI + 0x14;
const DMA: u64 = 0x4002_0000;
const TX: u64 = 0x3000_1000;
const RX: u64 = 0x3000_1100;
const SECURE: MemAttrs = MemAttrs::DEFAULT.with_secure(true).with_privileged(true);
const LEN: u8 = 254;
const ERRORS: u64 = 0x360;

fn board() -> (Machine, Arc<SpiBus>) {
    // Secure reset vector and a Thumb branch to itself.
    let mut image = vec![0; 0x102];
    image[..4].copy_from_slice(&0x3003_0000u32.to_le_bytes());
    image[4..8].copy_from_slice(&0x0c00_0101u32.to_le_bytes());
    image[0x100..].copy_from_slice(&0xe7feu16.to_le_bytes());
    let mut options = catalog::build_options().expect("build options");
    // The host supplies the clock. Place each byte on a scheduling boundary.
    options.realize = options.realize.with_quantum(GlobalTime::from_nanos(1_000));
    options.realize.media.insert("firmware", image);
    let bus = buses::open(&options.realize.hosts, "spi1").expect("SPI1 bus");
    let registry = catalog::registry().expect("registry");
    let machine = rsemu_core::machine::build("spi-slave.machine", BOARD, &registry, &options)
        .expect("SPI slave board");
    (machine, bus)
}

fn read(m: &Machine, addr: u64) -> u64 {
    m.space("mem")
        .unwrap()
        .read(addr, Width::U32, SECURE)
        .unwrap()
}

fn configure(m: &Machine) {
    let mem = m.space("mem").unwrap();
    let write = |addr, value| mem.write(addr, Width::U32, value, SECURE).unwrap();
    for i in 0..LEN {
        mem.write(TX + u64::from(i), Width::U8, u64::from(!i), SECURE)
            .unwrap();
    }
    write(0x4602_0c88, 1); // AHB1ENR.GPDMA1EN
    write(0x4602_0ca4, 1 << 12); // APB2ENR.SPI1EN
    write(DMA, 3); // SECCFGR: Secure channels 0, 1 for Secure SRAM1
    write(DMA + 4, 3); // PRIVCFGR
    let channel = |base, increment: u64, request, src, dst| {
        write(base + 0x40, 0x8000_8000 | increment); // TR1: SSEC, DSEC, byte beats
        write(base + 0x44, request); // TR2
        write(base + 0x48, u64::from(LEN)); // BR1.BNDT
        write(base + 0x4c, src);
        write(base + 0x50, dst);
        write(base + 0x14, 1); // CR.EN
    };
    channel(DMA + 0x50, 1 << 19, 6, SPI + 0x30, RX); // RXDR -> SRAM
    channel(DMA + 0xd0, 1 << 3, (1 << 10) | 7, TX, SPI + 0x20); // SRAM -> TXDR
    write(SPI + 4, u64::from(LEN));
    write(SPI + 8, (3 << 14) | 7); // RXDMAEN, TXDMAEN, DSIZE = 8 bits
    write(SPI + 12, 0); // slave, full duplex, hardware NSS
    write(SPI + 16, ERRORS);
    write(SPI, 1); // SPE
}

#[test]
fn gpdma_refills_and_drains_spi1_for_a_full_slave_transfer() {
    let (mut machine, bus) = board();
    configure(&machine);
    machine.run_for(GlobalTime::from_nanos(10_000)).unwrap();
    assert_eq!(read(&machine, SR) >> 16, u64::from(LEN));
    assert_eq!(
        read(&machine, DMA + 0x118),
        u64::from(LEN) - 16,
        "only the FIFO prefills"
    );
    assert_eq!(bus.transfer(0x55), u32::MAX, "no NSS");
    bus.select(Some(ChipSelect(0)));
    for i in 0..LEN {
        assert_eq!(bus.transfer(u32::from(i)), u32::from(!i), "MISO byte {i}");
        machine.run_for(GlobalTime::from_nanos(1_000)).unwrap();
        let sr = read(&machine, SR);
        assert_eq!(sr & ERRORS, 0, "SPI error at byte {i}");
        assert_eq!(sr >> 16, u64::from(LEN - i - 1));
        if i == LEN - 17 {
            assert_eq!(sr & 0x1018, 0x10, "TXTF before EOT and TXC");
        }
    }
    bus.select(None);
    assert_eq!(
        read(&machine, SR) & 0x1019,
        0x1018,
        "EOT, TXTF, TXC, no RXP"
    );
    for channel in [DMA + 0x50, DMA + 0xd0] {
        assert_eq!(read(&machine, channel + 0x10), 0x301, "idle, TCF and HTF");
        assert_eq!(read(&machine, channel + 0x48), 0, "no bytes left");
    }
    for i in 0..LEN {
        let byte = machine
            .space("mem")
            .unwrap()
            .read(RX + u64::from(i), Width::U8, SECURE)
            .unwrap();
        assert_eq!(byte, u64::from(i), "MOSI byte {i}");
    }
}
