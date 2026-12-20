//! STM32H573. The thumb program adapts the U5 board test to the H5 RCC.
#![cfg(feature = "machine-stm32h573")]

mod common;

use std::sync::Arc;

use crate::common::catalog;
use rsemu_core::clock::GlobalTime;
use rsemu_core::host::chardev::{CharPort, ports};
use rsemu_core::machine::Machine;
use rsemu_core::space::MemAttrs;
use rsemu_core::value::Width;

/// Where the flash array is, and so where `VTOR` points out of reset.
const FLASH: usize = 0x0800_0000;
/// The initial stack pointer: the top of SRAM1.
const STACK: u32 = 0x2004_0000;
/// The program's entry point, an offset into flash.
const ENTRY: usize = 0x100;

/// The program, from `ENTRY`. `GNU as` output, source alongside:
///
/// ```text
/// 100: 4c0b       ldr   r4, =0x44020c00   @ RCC
/// 102: 2101       movs  r1, #1
/// 104: 0389       lsls  r1, r1, #14       @ APB2ENR.USART1EN
/// 106: f8c4 10a4  str.w r1, [r4, #0xa4]
/// 10a: 4d0a       ldr   r5, =0x40013800   @ USART1
/// 10c: 2109       movs  r1, #9            @ CR1: UE | TE
/// 10e: 6029       str   r1, [r5, #0]
/// 110: a205       adr   r2, msg
/// 112: 7813  next: ldrb r3, [r2]
/// 114: 2b00       cmp   r3, #0
/// 116: d006       beq   done
/// 118: 69ee  wait: ldr  r6, [r5, #0x1c]   @ ISR
/// 11a: 2780       movs  r7, #0x80         @ TXE
/// 11c: 423e       tst   r6, r7
/// 11e: d0fb       beq   wait
/// 120: 62ab       str   r3, [r5, #0x28]   @ TDR
/// 122: 3201       adds  r2, #1
/// 124: e7f5       b     next
/// 126: e7fe  done: b    done
/// 128: "H5!\n\0"  msg, then the literal pool at 0x130
/// ```
const PROGRAM: [u8; 0x38] = [
    0x0b, 0x4c, 0x01, 0x21, 0x89, 0x03, 0xc4, 0xf8, 0xa4, 0x10, 0x0a, 0x4d, 0x09, 0x21, 0x29, 0x60,
    0x05, 0xa2, 0x13, 0x78, 0x00, 0x2b, 0x06, 0xd0, 0xee, 0x69, 0x80, 0x27, 0x3e, 0x42, 0xfb, 0xd0,
    0xab, 0x62, 0x01, 0x32, 0xf5, 0xe7, 0xfe, 0xe7, 0x48, 0x35, 0x21, 0x0a, 0x00, 0x00, 0x00, 0xbf,
    0x00, 0x0c, 0x02, 0x44, 0x00, 0x38, 0x01, 0x40,
];

/// Where `str.w r1, [r4, #0xa4]` — the clock enable — sits in [`PROGRAM`].
const CLOCK_ENABLE: usize = 0x06;

/// The flash image: a two-word vector table and the program.
fn firmware(code: &[u8]) -> Vec<u8> {
    let mut image = vec![0u8; ENTRY + code.len()];
    image[0..4].copy_from_slice(&STACK.to_le_bytes());
    image[4..8].copy_from_slice(&((FLASH + ENTRY) as u32 | 1).to_le_bytes());
    image[ENTRY..].copy_from_slice(code);
    image
}

fn image(enable_clock: bool) -> Vec<u8> {
    let mut image = firmware(&PROGRAM);
    if !enable_clock {
        // Two NOPs where the RCC write was.
        image[ENTRY + CLOCK_ENABLE..ENTRY + CLOCK_ENABLE + 4]
            .copy_from_slice(&[0x00, 0xbf, 0x00, 0xbf]);
    }
    image
}

/// Build `board` out of the catalog with `firmware` in flash.
fn boot(board: &str, firmware: Vec<u8>) -> (Machine, Arc<CharPort>) {
    let entry = catalog::machine(board).expect("this build ships the board");
    let mut options = catalog::build_options().expect("the catalog agrees with itself");
    options.realize.media.insert("firmware", firmware);
    let registry = catalog::registry().expect("a registry");
    let machine = rsemu_core::machine::build(entry.name, entry.source, &registry, &options)
        .unwrap_or_else(|e| panic!("{board} does not realize: {e}"));
    let port = ports::open(&options.realize.hosts, "console").expect("USART1 opened it");
    (machine, port)
}

/// Run for `ms` emulated milliseconds and return what reached the console.
fn run(m: &mut Machine, port: &CharPort, ms: u64) -> String {
    m.run_for(GlobalTime::from_nanos(ms * 1_000_000))
        .expect("it runs");
    String::from_utf8_lossy(&port.drain()).into_owned()
}

/// One word of the core's address space, without side effects; `None` where
/// nothing answers.
fn peek(m: &Machine, addr: u64, width: Width) -> Option<u64> {
    m.space("mem")
        .expect("the memory space")
        .read(addr, width, MemAttrs::DEBUG)
        .ok()
}

#[test]
fn boots_from_user_flash_and_waits_for_usart1_clock() {
    for enable in [false, true] {
        let (mut m, port) = boot("stm32h573", image(enable));
        assert_eq!(peek(&m, FLASH as u64, Width::U32), Some(STACK.into()));
        assert_eq!(peek(&m, 0x08ff_f80c, Width::U16), Some(2048));
        assert_eq!(run(&mut m, &port, 10), if enable { "H5!\n" } else { "" });
    }
}

fn wr(m: &Machine, addr: u64, value: u64) {
    m.space("mem")
        .unwrap()
        .write(addr, Width::U32, value, MemAttrs::DEFAULT)
        .unwrap();
}

fn rd(m: &Machine, addr: u64) -> u64 {
    m.space("mem")
        .unwrap()
        .read(addr, Width::U32, MemAttrs::DEFAULT)
        .unwrap()
}

const RCC: u64 = 0x4402_0c00;

#[test]
fn every_sram_bank_is_distinct_and_the_unpopulated_regions_fault() {
    let (m, _) = boot("stm32h573", image(false));
    let edges = [
        0x2000_0000,
        0x2003_fffc,
        0x2004_0000,
        0x2004_fffc,
        0x2005_0000,
        0x2009_fffc,
        0x4003_6400,
        0x4003_73fc,
    ];
    for addr in edges {
        wr(&m, addr, addr);
    }
    for addr in edges {
        assert_eq!(rd(&m, addr), addr);
    }
    assert_eq!(rd(&m, 0x081f_fffc), 0xffff_ffff);
    for addr in [
        0x0820_0000,
        0x200a_0000,
        0x3000_0000,
        0x0c00_0000,
        0x5402_0c00,
    ] {
        assert_eq!(peek(&m, addr, Width::U32), None, "{addr:#010x}");
    }
}

#[test]
fn two_gpdma_controllers_move_words_between_the_ram_banks() {
    let (mut m, _) = boot("stm32h573", image(false));
    m.reset(rsemu_core::device::ResetKind::Cold);
    wr(&m, RCC + 0x88, rd(&m, RCC + 0x88) | 3);
    for (base, dst) in [(0x4002_0000, 0x2004_0000), (0x4002_1000, 0x2005_0000)] {
        wr(&m, 0x2000_0100, base);
        wr(&m, base + 0x90, 0x0002_0002); // word to word
        wr(&m, base + 0x94, 1 << 9); // software request
        wr(&m, base + 0x98, 4);
        wr(&m, base + 0x9c, 0x2000_0100);
        wr(&m, base + 0xa0, dst);
        wr(&m, base + 0x64, 1);
        assert_eq!(rd(&m, base + 0x64), 1);
        m.run_for(GlobalTime::from_nanos(3_000_000)).unwrap();
        assert_eq!(
            rd(&m, dst),
            base,
            "sr={:x} cr={:x} enr={:x}",
            rd(&m, base + 0x60),
            rd(&m, base + 0x64),
            rd(&m, RCC + 0x88)
        );
        assert_ne!(rd(&m, base + 0x60) & (1 << 8), 0);
    }
}

#[test]
fn the_chip_template_clocks_its_own_console_and_camera() {
    let board = r#"
        include "stm32h573-chip.machine"
        machine "example" {
            instance main = stm32h573(firmware = "app", console = "debug", sensor = "camera0")
            object sensor "camera.sensor" { model = "ovm7690", port = "camera0" }
        }
    "#;
    let mut options = catalog::build_options().unwrap();
    options.realize.media.insert("app", image(true));
    let registry = catalog::registry().unwrap();
    let mut m = rsemu_core::machine::build("example.machine", board, &registry, &options).unwrap();
    let port = ports::open(&options.realize.hosts, "debug").unwrap();
    let mem = m.space("main.mem").unwrap();
    let dcmi = 0x4202_c000;
    let read = |addr| mem.read(addr, Width::U32, MemAttrs::DEFAULT).unwrap();
    let write = |addr, value| {
        mem.write(addr, Width::U32, value, MemAttrs::DEFAULT)
            .unwrap()
    };
    write(dcmi, 1 << 14);
    assert_eq!(read(dcmi), 0);
    write(RCC + 0x8c, read(RCC + 0x8c) | (1 << 12));
    write(dcmi, (1 << 14) | (1 << 7));
    assert_eq!(read(dcmi), (1 << 14) | (1 << 7));
    assert_eq!(run(&mut m, &port, 60), "H5!\n");
    let mem = m.space("main.mem").unwrap();
    assert_eq!(
        mem.read(dcmi + 8, Width::U32, MemAttrs::DEFAULT).unwrap() & 0x18,
        0x18
    );
}

#[test]
fn h5_gates_reset_the_panel_bus_gpio_and_smartcard_uart() {
    let (mut m, _) = boot("stm32h573", image(false));
    m.reset(rsemu_core::device::ResetKind::Cold);
    const SPI1_CFG1: u64 = 0x4001_3008;
    const GPIOI_ODR: u64 = 0x4202_2014;
    const USART3_CR3: u64 = 0x4000_4808;
    for (reg, enr, rstr, bit, value) in [
        (SPI1_CFG1, 0xa4, 0x7c, 12, (1 << 31) | 15),
        (GPIOI_ODR, 0x8c, 0x64, 8, 1 << 3),
        (USART3_CR3, 0x9c, 0x74, 18, 1 << 5), // SCEN
    ] {
        wr(&m, reg, value);
        assert_eq!(rd(&m, reg), 0);
        wr(&m, RCC + enr, rd(&m, RCC + enr) | (1 << bit));
        let reset = rd(&m, reg);
        wr(&m, reg, value);
        assert_eq!(rd(&m, reg), value);
        wr(&m, RCC + rstr, 1 << bit);
        wr(&m, RCC + rstr, 0);
        assert_eq!(rd(&m, reg), reset);
    }
}

#[test]
fn startup_can_select_flash_latency_and_enable_rng() {
    let (mut m, _) = boot("stm32h573", image(false));
    m.reset(rsemu_core::device::ResetKind::Cold);
    const FLASH_REGS: u64 = 0x4002_2000;
    const RNG: u64 = 0x420c_0800;
    wr(&m, FLASH_REGS, 0x135);
    assert_eq!(rd(&m, FLASH_REGS), 0x135);
    assert_eq!(rd(&m, FLASH_REGS + 0x28), 1, "programming locked");
    assert_eq!(rd(&m, FLASH_REGS + 0x80) & !0xff, FLASH as u64);
    wr(&m, RNG, 4);
    assert_eq!(rd(&m, RNG), 0, "RCC gate is closed");
    wr(&m, RCC + 0x8c, rd(&m, RCC + 0x8c) | (1 << 18));
    wr(&m, RNG, 4);
    m.run_for(GlobalTime::from_nanos(2_000_000)).unwrap();
    assert_ne!(rd(&m, RNG + 4) & 1, 0, "DRDY");
    let _ = rd(&m, RNG + 8);
    assert_eq!(rd(&m, RNG + 4) & 1, 0, "reading DR consumes one word");
}

/// A synthetic Thumb program for this host sequence. It polls USB flags,
/// takes the address and length from RXBD's buffer and arms the two INs.
/// Assemble with `arm-none-eabi-as -mthumb` and extract the binary with
/// `arm-none-eabi-objcopy -O binary`.
///
/// ```text
/// .syntax unified
/// .thumb
/// .cpu cortex-m33
///     ldr r4, =0x44020ca4     @ RCC.APB2ENR
///     movs r0, #1
///     lsls r0, r0, #24        @ USBEN
///     str r0, [r4]
///     ldr r4, =0x40016000     @ USB DRD FS
///     ldr r5, =0x40016400     @ PMA
///     ldr r6, =0x40016bc0     @ RX buffer at +0x7c0
///     ldr r0, =0x8400         @ CTRM, RESETM
///     str r0, [r4, #0x40]
///     movs r0, #1
///     lsls r0, r0, #15
///     str r0, [r4, #0x58]     @ DPPU
/// reset:
///     ldr r0, [r4, #0x44]
///     lsls r0, r0, #21        @ ISTR.RESET
///     bpl reset
///     ldr r1, =0xe000e208     @ NVIC.ISPR2
///     ldr r0, [r1]
///     lsls r0, r0, #21        @ IRQ74 pending
///     bpl reset
///     movs r0, #0
///     str r0, [r4, #0x44]
///     ldr r0, =0x840007c0     @ RXBD, 64 bytes
///     str r0, [r5, #4]
///     ldr r0, =0x3220         @ control, RX VALID, TX NAK
///     str r0, [r4]
///     movs r0, #128
///     str r0, [r4, #0x4c]     @ DADDR.EF
/// address:
///     ldr r0, [r4]
///     lsls r0, r0, #16        @ CHEP0R.VTRX
///     bpl address
///     ldr r7, [r6]
///     lsrs r7, r7, #16        @ SET_ADDRESS wValue
///     ldr r0, =0x780          @ TXBD, status IN
///     str r0, [r5]
///     ldr r1, =0x210          @ clear VTRX, TX NAK -> VALID
///     str r1, [r4]
/// status_in:
///     ldr r0, [r4]
///     lsls r0, r0, #24        @ CHEP0R.VTTX
///     bpl status_in
///     adds r7, #128
///     str r7, [r4, #0x4c]     @ now apply the address
///     ldr r2, =0x1200         @ clear VTTX, RX NAK -> VALID
///     str r2, [r4]
/// descriptor:
///     ldr r0, [r4]
///     lsls r0, r0, #16
///     bpl descriptor
///     ldr r0, [r6, #4]        @ GET_DESCRIPTOR wLength
///     lsrs r0, r0, #16
///     cmp r0, #18
///     bhi done
///     lsls r0, r0, #16
///     ldr r3, =0x780
///     adds r0, r0, r3
///     str r0, [r5]            @ TXBD
///     ldr r7, =0x40016b80
///     adr r3, device
///     movs r6, #5
/// copy:
///     ldmia r3!, {r0}
///     stmia r7!, {r0}
///     subs r6, #1
///     bne copy
///     str r1, [r4]            @ TX VALID
/// data_in:
///     ldr r0, [r4]
///     lsls r0, r0, #24
///     bpl data_in
///     str r2, [r4]            @ RX VALID for status OUT
/// done:
///     b done
/// .align 2
/// device:
///     .byte 18,1,0,2,0,0,0,64,0x34,0x12,0x78,0x56,0,1,0,0,0,1,0,0
/// ```
const USB_PROGRAM: &[u8] = &[
    0x29, 0x4c, 0x01, 0x20, 0x00, 0x06, 0x20, 0x60, 0x28, 0x4c, 0x29, 0x4d, 0x29, 0x4e, 0x4f, 0xf4,
    0x04, 0x40, 0x20, 0x64, 0x01, 0x20, 0xc0, 0x03, 0xa0, 0x65, 0x60, 0x6c, 0x40, 0x05, 0xfc, 0xd5,
    0x25, 0x49, 0x08, 0x68, 0x40, 0x05, 0xf8, 0xd5, 0x00, 0x20, 0x60, 0x64, 0x23, 0x48, 0x68, 0x60,
    0x43, 0xf2, 0x20, 0x20, 0x20, 0x60, 0x80, 0x20, 0xe0, 0x64, 0x20, 0x68, 0x00, 0x04, 0xfc, 0xd5,
    0x37, 0x68, 0x3f, 0x0c, 0x4f, 0xf4, 0xf0, 0x60, 0x28, 0x60, 0x4f, 0xf4, 0x04, 0x71, 0x21, 0x60,
    0x20, 0x68, 0x00, 0x06, 0xfc, 0xd5, 0x80, 0x37, 0xe7, 0x64, 0x4f, 0xf4, 0x90, 0x52, 0x22, 0x60,
    0x20, 0x68, 0x00, 0x04, 0xfc, 0xd5, 0x70, 0x68, 0x00, 0x0c, 0x12, 0x28, 0x10, 0xd8, 0x00, 0x04,
    0x4f, 0xf4, 0xf0, 0x63, 0xc0, 0x18, 0x28, 0x60, 0x11, 0x4f, 0x06, 0xa3, 0x05, 0x26, 0x01, 0xcb,
    0x01, 0xc7, 0x01, 0x3e, 0xfb, 0xd1, 0x21, 0x60, 0x20, 0x68, 0x00, 0x06, 0xfc, 0xd5, 0x22, 0x60,
    0xfe, 0xe7, 0x00, 0xbf, 0x12, 0x01, 0x00, 0x02, 0x00, 0x00, 0x00, 0x40, 0x34, 0x12, 0x78, 0x56,
    0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0xa4, 0x0c, 0x02, 0x44, 0x00, 0x60, 0x01, 0x40,
    0x00, 0x64, 0x01, 0x40, 0xc0, 0x6b, 0x01, 0x40, 0x08, 0xe2, 0x00, 0xe0, 0xc0, 0x07, 0x00, 0x84,
    0x80, 0x6b, 0x01, 0x40,
];

#[test]
fn h573_firmware_answers_set_address_and_get_descriptor_in_the_upper_pma() {
    use rsemu_bus::usb::{ControlTransfer, DeviceAddress, buses, host};

    const USB: u64 = 0x4001_6000;
    const PMA: u64 = 0x4001_6400;
    let entry = catalog::machine("stm32h573").unwrap();
    let mut options = catalog::build_options().unwrap();
    options
        .realize
        .media
        .insert("firmware", firmware(USB_PROGRAM));
    let bus = buses::open(&options.realize.hosts, "usb", 1).unwrap();
    let mut m = rsemu_core::machine::build(
        entry.name,
        entry.source,
        &catalog::registry().unwrap(),
        &options,
    )
    .unwrap();
    let poll = |m: &mut Machine| m.run_for(GlobalTime::from_nanos(2_000_000)).unwrap();
    assert!(!bus.connected(0));
    poll(&mut m);
    assert!(bus.connected(0));
    assert_eq!(peek(&m, PMA, Width::U16), None);
    assert_eq!(peek(&m, PMA + 0x7fc, Width::U32), Some(0));
    assert_eq!(peek(&m, PMA + 0x800, Width::U32), None);
    bus.reset_port(0);
    bus.set_enabled(0, true);
    assert_ne!(rd(&m, USB + 0x44) & (1 << 10), 0, "RESET pending");
    poll(&mut m);
    assert_eq!(rd(&m, USB + 0x4c), 0x80);
    assert_eq!(rd(&m, PMA + 4), 0x8400_07c0);

    let addr = DeviceAddress(5);
    let mut set = ControlTransfer::host_to_device(host::set_address(addr), &[]);
    assert!(!set.step(&bus, DeviceAddress::DEFAULT, 64).is_finished());
    assert_eq!(rd(&m, PMA + 4), 0x8408_07c0, "SETUP count");
    assert_eq!(rd(&m, PMA + 0x7c0), 0x0005_0500);
    poll(&mut m);
    assert!(bus.find(DeviceAddress::DEFAULT).is_some());
    assert!(set.step(&bus, DeviceAddress::DEFAULT, 64).is_finished());
    assert_eq!(set.failure(), None);
    poll(&mut m);
    assert!(bus.find(DeviceAddress::DEFAULT).is_none());
    assert!(bus.find(addr).is_some());

    let mut get = ControlTransfer::device_to_host(host::get_descriptor(1, 0, 18));
    assert!(!get.step(&bus, addr, 64).is_finished());
    poll(&mut m);
    assert_eq!(rd(&m, PMA), 0x0012_0780);
    assert!(!get.step(&bus, addr, 64).is_finished());
    poll(&mut m);
    assert!(get.step(&bus, addr, 64).is_finished());
    assert_eq!(get.failure(), None);
    assert_eq!(
        get.data(),
        &[
            18, 1, 0, 2, 0, 0, 0, 64, 0x34, 0x12, 0x78, 0x56, 0, 1, 0, 0, 0, 1
        ]
    );
    assert_eq!(rd(&m, PMA + 4), 0x8400_07c0, "status OUT count");
    assert_eq!(rd(&m, USB + 0x44) & 0x801f, 0x8010, "VTRX pending for EP0");

    wr(&m, RCC + 0x7c, 1 << 24);
    wr(&m, RCC + 0x7c, 0);
    assert!(!bus.connected(0), "APB2 reset removes the pull-up");
    assert_eq!(rd(&m, USB + 0x40), 3);
}

/// Secure reset code assembled from tests/fixtures/stm32h573/partition.S.
const PARTITION: &[u8] = &[
    0x19, 0x48, 0xd0, 0xf8, 0x88, 0x10, 0x4f, 0xf0, 0x40, 0x52, 0x11, 0x60, 0xd0, 0xf8, 0xe0, 0x10,
    0x51, 0x60, 0x16, 0x48, 0x4f, 0xf4, 0x80, 0x41, 0xc0, 0xf8, 0xa4, 0x10, 0x14, 0x48, 0x00, 0x21,
    0xc0, 0xf8, 0x00, 0x12, 0xc0, 0xf8, 0x00, 0x11, 0x12, 0x48, 0x81, 0x60, 0x4f, 0xf0, 0x01, 0x62,
    0xc2, 0x60, 0x11, 0x4b, 0x03, 0x61, 0x01, 0x21, 0x81, 0x60, 0x10, 0x4b, 0xc3, 0x60, 0x10, 0x4b,
    0x03, 0x61, 0x02, 0x21, 0x81, 0x60, 0x0f, 0x4b, 0xc3, 0x60, 0x0f, 0x4b, 0x03, 0x61, 0x01, 0x21,
    0x01, 0x60, 0xbf, 0xf3, 0x4f, 0x8f, 0xbf, 0xf3, 0x6f, 0x8f, 0x11, 0x68, 0x81, 0xf3, 0x88, 0x88,
    0x51, 0x68, 0x21, 0xf0, 0x01, 0x01, 0x0c, 0x47, 0x00, 0x20, 0x02, 0x50, 0x00, 0x0c, 0x02, 0x54,
    0x00, 0x30, 0x03, 0x50, 0xd0, 0xed, 0x00, 0xe0, 0xe1, 0xff, 0x1f, 0x08, 0x00, 0x00, 0x04, 0x20,
    0xe1, 0x3f, 0x04, 0x20, 0x00, 0x38, 0x01, 0x40, 0xe1, 0x3b, 0x01, 0x40,
];

fn split_image() -> Vec<u8> {
    let mut image = firmware(PARTITION);
    image[..4].copy_from_slice(&0x3004_0000u32.to_le_bytes());
    image[4..8].copy_from_slice(&0x0c00_0101u32.to_le_bytes());
    image.resize(1 << 20, 0xff);
    // The application inherits its USART1 clock from the secure half.
    let mut app = self::image(false);
    app[..4].copy_from_slice(&0x2004_4000u32.to_le_bytes());
    app[4..8].copy_from_slice(&0x0810_0101u32.to_le_bytes());
    image.extend(app);
    image
}

#[test]
fn secure_reset_assigns_sram2_and_hands_usart1_to_the_second_flash_bank() {
    let (mut m, port) = boot("stm32h573-tz", split_image());
    let expected = Some(0x0c00_00c3);
    assert_eq!(peek(&m, 0x5002_2088, Width::U32), expected);
    let saved = m.save().unwrap();
    for _ in 0..2 {
        let output = run(&mut m, &port, 10);
        assert_eq!(peek(&m, 0x3000_0000, Width::U32), expected);
        assert_eq!(peek(&m, 0x3000_0004, Width::U32), Some(0x007f_0000));
        assert_eq!(peek(&m, 0x5003_3100, Width::U32), Some(0));
        assert_eq!(output, "H5!\n");
        m.load(&saved).unwrap();
    }
}

#[test]
fn secure_chip_template_provides_the_same_partition_and_console() {
    let board = r#"
        include "stm32h573-tz-chip.machine"
        machine "example" {
            instance main = stm32h573-tz(firmware = "app", console = "debug")
        }
    "#;
    let mut options = catalog::build_options().unwrap();
    options.realize.media.insert("app", split_image());
    let registry = catalog::registry().unwrap();
    let mut m = rsemu_core::machine::build("example.machine", board, &registry, &options).unwrap();
    let port = ports::open(&options.realize.hosts, "debug").unwrap();
    assert_eq!(run(&mut m, &port, 10), "H5!\n");
}
