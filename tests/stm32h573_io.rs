//! Synthetic Cortex-M33 guests on the H573 with a panel, camera and a
//! byte-level USART peer. Addresses and request numbers from the H573
//! board generator, register fields from ST RM0481.
#![cfg(feature = "machine-stm32h573")]

use rsemu_bus::uart::{Side, links};
use rsemu_core::clock::GlobalTime;
use rsemu_core::host::chardev::CharDevice;
use rsemu_core::host::display::{Scanout, Surface};
use rsemu_core::machine::{BuildOptions, Catalog, Machine};
use rsemu_core::space::MemAttrs;
use rsemu_core::value::Width;
use rsemu_dev_display::lcd::panel_display::capture;
use rsemu_dev_periph::camera::{Image, scene};

const SHELL: &str = include_str!("../machines/tests/stm32h573-shell-io.machine");

const BOARD: &str = r#"
    include "stm32h573.machine"
    machine "io" extends "stm32h573" {
        replace object usart3 "st.usart" {
            clock = pclk1, variant = "u5", timing = "brr", link = "slot"
        }
        object lcd "sitronix.st77xx" {
            variant = "st7789", interface = "spi4", glass = "normally-black"
            width = 240, height = 240, bus = "spi1", cs = 0
        }
        wire gpioa.p0 -> lcd.dc
        object cam "camera.sensor" { model = "ovm7690", port = "dvp0", scene = "pattern" }
    }
"#;

const RCC: u32 = 0x4402_0c00;
const RAM: u32 = 0x2000_0000;
const WRITE: u32 = 1;
const POLL: u32 = 2;
const COPY: u32 = 3;
const BYTE: u32 = 4;

// llvm-mc -triple=thumbv8m.main-none-eabi -mcpu=cortex-m33.
// The guest reads triples of (operation, address, operand) from flash.
const CODE: [u16; 22] = [
    0xa70a, // adr r7,script
    0xcf07, // next: ldmia r7!,{r0,r1,r2}
    0x2801, 0xd006, // cmp r0,#1 / beq write
    0x2802, 0xd006, // cmp r0,#2 / beq poll
    0x2803, 0xd008, // cmp r0,#3 / beq copy
    0x2804, 0xd009, // cmp r0,#4 / beq byte
    0xe7fe, // stop: b stop
    0x600a, 0xe7f3, // write: str r2,[r1] / b next
    0x680b, 0x4213, 0xd0fc, 0xe7ef, // poll: ldr r3,[r1] / tst r3,r2 / beq poll / b next
    0x680b, 0x6013, 0xe7ec, // copy: ldr r3,[r1] / str r3,[r2] / b next
    0x700a, 0xe7ea, // byte: strb r2,[r1] / b next
];

fn boot(script: &[[u32; 3]]) -> (Machine, BuildOptions) {
    boot_on(BOARD, script)
}

fn boot_on(board: &str, script: &[[u32; 3]]) -> (Machine, BuildOptions) {
    let mut firmware = [0x2004_0000u32, 0x0800_0009].map(u32::to_le_bytes).concat();
    firmware.extend(CODE.into_iter().flat_map(u16::to_le_bytes));
    firmware.extend(script.iter().flatten().flat_map(|v| v.to_le_bytes()));
    firmware.extend([0; 12]);
    let mut catalog = Catalog::new();
    rsemu_dev_stm32::register(&mut catalog).unwrap();
    rsemu_dev_display::register(&mut catalog).unwrap();
    let mut options = catalog.build_options().with_media("firmware", firmware);
    capture::install(&mut options).unwrap();
    let m = rsemu_core::machine::build("io.machine", board, catalog.registry(), &options).unwrap();
    (m, options)
}

fn run(m: &mut Machine, micros: u64) {
    m.step_until(
        m.now()
            .saturating_add(GlobalTime::from_nanos(micros * 1000)),
    )
    .unwrap();
}

fn read(m: &Machine, addr: u32) -> u32 {
    m.space("mem")
        .unwrap()
        .read(addr.into(), Width::U32, MemAttrs::DEBUG)
        .unwrap() as u32
}

#[test]
fn spi1_and_spi6_drive_the_panel_with_data_command_on_gpioa() {
    draw_pixel(BOARD, 0x4001_3000, 12);
    draw_pixel(SHELL, 0x4001_5000, 20);
}

fn draw_pixel(board: &str, spi: u32, enable: u32) {
    const GPIO: u32 = 0x4202_0000;
    let mut script = vec![
        [WRITE, RCC + 0x8c, 1],                                 // GPIOA
        [WRITE, RCC + 0xa4, 1 << enable],                       // SPI1 or SPI6
        [WRITE, GPIO, 0xabff_fffd],                             // PA0 output
        [WRITE, spi + 0x0c, (1 << 29) | (1 << 22) | (1 << 17)], // SSOE, MASTER, transmit only
        [WRITE, spi + 4, 1],                                    // TSIZE=1
    ];
    // ST7789VW §9. Set one pixel at x=10, y=20 to RGB565 red.
    for (cmd, params) in [
        (0x11, &[][..]),             // SLPOUT
        (0x3a, &[0x55][..]),         // COLMOD
        (0x21, &[][..]),             // INVON
        (0x2a, &[0, 10, 0, 10][..]), // CASET
        (0x2b, &[0, 20, 0, 20][..]), // RASET
        (0x2c, &[0xf8, 0][..]),      // RAMWR
        (0x29, &[][..]),             // DISPON
    ] {
        for (i, byte) in core::iter::once(cmd)
            .chain(params.iter().copied())
            .enumerate()
        {
            script.extend([
                [WRITE, GPIO + 0x18, if i == 0 { 1 << 16 } else { 1 }], // BSRR
                [WRITE, spi, 1],                                        // SPE
                [BYTE, spi + 0x20, byte],
                [WRITE, spi, 0x201],       // CSTART
                [POLL, spi + 0x14, 8],     // EOT
                [WRITE, spi + 0x18, 0x18], // EOTC, TXTFC
                [WRITE, spi, 0],
            ]);
        }
    }
    script.push([WRITE, RAM, 1]);
    let (mut m, options) = boot_on(board, &script);
    let screen = capture::take(&options.realize.hosts).unwrap();
    run(&mut m, 1000);
    assert_eq!(read(&m, RAM), 1);
    let mut surface = Surface::for_scanout(&screen);
    screen.capture(&mut surface);
    assert!(
        matches!(surface.get(10, 20), Some([red, 0, 0]) if red >= 248),
        "{:?}",
        surface.get(10, 20)
    );
    assert_eq!(surface.get(11, 20), Some([0, 0, 0]));
}

#[test]
fn dcmi_snapshot_drains_more_than_a_fifo_via_gpdma1_request_108() {
    const DMA: u32 = 0x4002_0000;
    const DCMI: u32 = 0x4202_c000;
    let (mut m, options) = boot(&[
        [WRITE, RCC + 0x88, 1],           // GPDMA1
        [WRITE, RCC + 0x8c, 1 << 12],     // DCMI
        [WRITE, DMA + 0x90, 0x000a_0002], // word transfers, increment destination
        [WRITE, DMA + 0x94, 108],
        [WRITE, DMA + 0x98, 128],
        [WRITE, DMA + 0x9c, DCMI + 0x28],
        [WRITE, DMA + 0xa0, RAM],
        [WRITE, DMA + 0x64, 1],            // CH0 enable
        [WRITE, DCMI + 0x24, 0x0001_003f], // 2 lines of 64 bytes
        [WRITE, DCMI, 0x4087],             // ENABLE, VSPOL, CROP, CM, CAPTURE
        [POLL, DMA + 0x60, 1 << 8],        // TCF
        [COPY, DCMI + 8, RAM + 0x100],
    ]);
    let scene = scene::open(&options.realize.hosts, "pattern").unwrap();
    // A scene pixel spans 16 sensor pixels at VGA. The crop contains
    // the red and blue stripes in that order twice, eight words each.
    let mut stripes = vec![0; 40 * 3];
    stripes[0] = 255;
    stripes[5] = 255;
    scene.show(Some(Image::rgb888(40, 1, stripes).unwrap()));
    run(&mut m, 4000);
    assert_eq!(
        read(&m, RAM + 0x100) & 7,
        1,
        "frame complete without overrun, DMA SR {:x}, DCMI {:x}",
        read(&m, DMA + 0x60),
        read(&m, DCMI + 8)
    );
    for i in 0..32 {
        let yuyv = if i % 16 < 8 { 0xf052_5a52 } else { 0x6e29_f029 };
        assert_eq!(read(&m, RAM + 4 * i), yuyv, "BT.601 word {i}");
    }
    assert_eq!(read(&m, RAM + 128), 0);
}

#[test]
fn usart3_and_usart6_smartcard_guard_time_and_byte_exchange_on_a_uart_link() {
    card_exchange(BOARD, 0x4000_4800, 18);
    card_exchange(SHELL, 0x4000_6400, 25);
}

fn card_exchange(board: &str, usart: u32, enable: u32) {
    let (mut m, options) = boot_on(
        board,
        &[
            [WRITE, RCC + 0x9c, 1 << enable], // USART3 or USART6
            [WRITE, usart + 0x0c, 6400],      // 64 MHz / 6400 = 10 kbaud
            [WRITE, usart + 0x10, 0x0408],    // 4 guard bits
            [WRITE, usart + 4, 0x3800],       // 1.5 stop bits, CLKEN
            [WRITE, usart + 8, 1 << 5],       // SCEN
            [WRITE, usart, 0x140d],           // M0, PCE, TE, RE, UE
            [WRITE, usart + 0x28, 0xa6],
            [POLL, usart + 0x1c, 1 << 6], // TC
            [WRITE, RAM, 1],
            [POLL, usart + 0x1c, 1 << 5], // RXNE
            [COPY, usart + 0x24, RAM + 4],
        ],
    );
    let peer = links::open(&options.realize.hosts, "slot")
        .unwrap()
        .end(Side::B);
    run(&mut m, 1300);
    assert_eq!(read(&m, RAM), 0); // past the frame, still within the four guard bits
    run(&mut m, 400);
    assert_eq!(read(&m, RAM), 1);
    assert_eq!(peer.read_byte(), Some(0xa6));
    assert_eq!(peer.write(&[0x59]), 1);
    run(&mut m, 1300);
    assert_eq!(read(&m, RAM + 4), 0x59);
}

#[test]
fn i2c2_identifies_and_starts_the_sc031gs_before_monochrome_dma() {
    const BUS: u32 = 0x4000_5800;
    const DMA: u32 = 0x4002_0000;
    const DCMI: u32 = 0x4202_c000;
    const ISR: u32 = BUS + 0x18;
    const START: u32 = (1 << 13) | (0x30 << 1);
    const END: u32 = 1 << 25;
    let mut script = vec![
        [WRITE, RCC + 0x9c, 1 << 22],
        [WRITE, BUS, 1],
        // Set the 16-bit register pointer and switch to read with a repeated START.
        [WRITE, BUS + 4, START | (2 << 16)],
        [POLL, ISR, 2],
        [WRITE, BUS + 0x28, 0x31],
        [POLL, ISR, 2],
        [WRITE, BUS + 0x28, 0x07],
        [POLL, ISR, 1 << 6],
        [WRITE, BUS + 4, START | END | (2 << 16) | (1 << 10)],
        [POLL, ISR, 4],
        [COPY, BUS + 0x24, RAM + 0x104],
        [POLL, ISR, 4],
        [COPY, BUS + 0x24, RAM + 0x108],
        [POLL, ISR, 1 << 5],
        [WRITE, BUS + 0x1c, 1 << 5],
    ];
    // Program a 64 × 2 output window at the first active pixel, then stream.
    for bytes in [&[0x32, 0x08, 0, 64, 0, 2][..], &[1, 0, 1]] {
        script.push([WRITE, BUS + 4, START | END | ((bytes.len() as u32) << 16)]);
        for &v in bytes {
            script.push([POLL, ISR, 2]);
            script.push([WRITE, BUS + 0x28, v]);
        }
        script.push([POLL, ISR, 1 << 5]);
        script.push([WRITE, BUS + 0x1c, 1 << 5]);
    }
    script.extend([
        [WRITE, RCC + 0x88, 1],
        [WRITE, RCC + 0x8c, 1 << 12],
        [WRITE, DMA + 0x90, 0x000a_0002],
        [WRITE, DMA + 0x94, 108],
        [WRITE, DMA + 0x98, 128],
        [WRITE, DMA + 0x9c, DCMI + 0x28],
        [WRITE, DMA + 0xa0, RAM],
        [WRITE, DMA + 0x64, 1],
        [WRITE, DCMI, 0x4083],
        [POLL, DMA + 0x60, 1 << 8],
        [COPY, DCMI + 8, RAM + 0x100],
    ]);
    let (mut m, options) = boot_on(SHELL, &script);
    let scene = scene::open(&options.realize.hosts, "pattern").unwrap();
    let mut stripes = vec![0; 40 * 3];
    stripes[0..3].fill(255);
    stripes[6..9].fill(128);
    scene.show(Some(Image::rgb888(40, 1, stripes).unwrap()));
    // The sensor starts once the 0x0100 write reaches it. Snapshot after
    // configuration, before the frame boundary at 12 MHz PIXCLK.
    run(&mut m, 1000);
    assert_eq!(read(&m, RAM + 0x100), 0);
    assert_eq!(read(&m, RAM + 0x104), 0);
    assert_eq!(
        read(&m, RAM + 0x108),
        0x31,
        "I2C status {:x}",
        read(&m, ISR)
    );
    let saved = m.save().unwrap();
    run(&mut m, 1000);
    m.load(&saved).unwrap();
    run(&mut m, 94_000);
    assert_eq!(
        read(&m, RAM + 0x100) & 7,
        1,
        "DMA {:x}, DCMI {:x}, I2C {:x}",
        read(&m, DMA + 0x60),
        read(&m, DCMI + 8),
        read(&m, ISR)
    );
    for i in 0..32 {
        let expected = [u32::MAX, 0, 0x8080_8080, 0][(i / 4 % 4) as usize];
        assert_eq!(read(&m, RAM + i * 4), expected, "word {i}");
    }
}

#[test]
fn open_drain_rows_select_only_the_pressed_column() {
    use rsemu_dev_periph::keypad::{DEFAULT_KEYPAD_PORT, keys};
    const B: u32 = 0x4202_0400;
    const C: u32 = 0x4202_0800;
    let mut script = vec![
        [WRITE, RCC + 0x8c, 6],
        [WRITE, B + 0x18, 7],
        [WRITE, C + 0x18, 1 << 5],
        [WRITE, B + 4, 7],
        [WRITE, C + 4, 1 << 5],
        [WRITE, C + 0x0c, 0x15],
        [WRITE, B, 0xffff_fe95],
        [WRITE, C, 0xffff_f7c0],
    ];
    for (row, (port, bit)) in [(C, 5), (B, 0), (B, 1), (B, 2)].into_iter().enumerate() {
        script.extend([
            [WRITE, port + 0x18, 1 << (16 + bit)],
            [COPY, C + 0x10, RAM + 4 * row as u32],
            [WRITE, port + 0x18, 1 << bit],
        ]);
    }
    let (mut m, options) = boot_on(SHELL, &script);
    let pad = keys::open(&options.realize.hosts, DEFAULT_KEYPAD_PORT).unwrap();
    let start = m.save().unwrap();
    for key in 0..=12 {
        m.load(&start).unwrap();
        if key < 12 {
            pad.set(key, true);
        }
        run(&mut m, 100);
        for row in 0..4 {
            let expected = if key / 3 == row {
                7 ^ (4 >> (key % 3))
            } else {
                7
            };
            assert_eq!(
                read(&m, RAM + 4 * row as u32) & 7,
                expected,
                "key {key} row {row}"
            );
        }
    }
}
