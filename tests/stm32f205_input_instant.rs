//! A PB7 release posted between runs must reach the F205 before the next
//! TIM4 update (rsemu/rsemu#244). GPIO, EXTI and TIM4 use the shipped
//! stm32f205.machine map and RM0033 register layout.

#![cfg(feature = "machine-stm32f205")]

mod common;

use std::sync::Arc;

use crate::common::catalog;
use rsemu_core::clock::GlobalTime;
use rsemu_core::machine::{Machine, build};
use rsemu_core::record::Recorder;
use rsemu_core::space::MemAttrs;
use rsemu_core::value::Width;
use rsemu_dev_periph::keypad::keys;

const BUTTON: &str = r#"
  object button "keypad.matrix" { rows = 1, cols = 1, layout = "key", keys = "button" }
  wire gnd -> button.row0
  wire gpiob.p7 -> button.col0 { pull = "none" }
  wire button.col0 -> gpiob.in7
"#;

const MS: GlobalTime = GlobalTime::from_nanos(1_000_000);
const TICKS: u64 = 0x2000_0000;
const RELEASED_AT: u64 = TICKS + 4;

/// Thumb for a Cortex-M3, assembled with GNU as. TIM4 has higher priority
/// than EXTI9_5, so if both are already pending the tick is counted first.
fn firmware() -> Vec<u8> {
    let mut image = vec![0u8; 0x100];
    let mut vector = |index: usize, value: u32| {
        image[index * 4..index * 4 + 4].copy_from_slice(&value.to_le_bytes());
    };
    vector(0, 0x2002_0000);
    vector(1, 0x0800_0101);
    vector(16 + 30, 0x0800_0113);
    vector(16 + 23, 0x0800_0125);
    for op in [
        // Reset. NVIC_IPR[23] = 0x80, enable IRQs 23 and 30, then WFI.
        0x480cu16, 0x2180, 0x7001, // ldr r0, =IPR23 / movs r1, #128 / strb r1, [r0]
        0x480c, 0xf04f, 0x4181,
        0x6001, // ldr r0, =ISER0 / mov.w r1, #0x40800000 / str r1, [r0]
        0xbf30, 0xe7fd, // idle: wfi / b idle
        // TIM4. Clear UIF, then increment the millisecond count.
        0x480a, 0x2100, 0x6001, // ldr r0, =TIM4_SR / movs r1, #0 / str r1, [r0]
        0xf04f, 0x5000, 0x6801, // mov.w r0, #TICKS / ldr r1, [r0]
        0x3101, 0x6001, 0x4770, // adds r1, #1 / str r1, [r0] / bx lr
        // EXTI9_5. Clear PR7, then copy the count at release.
        0x4806, 0x2180, 0x6001, // ldr r0, =EXTI_PR / movs r1, #128 / str r1, [r0]
        0xf04f, 0x5000, 0x6801, // mov.w r0, #TICKS / ldr r1, [r0]
        0x6041, 0x4770, // str r1, [r0, #4] / bx lr
    ] {
        image.extend_from_slice(&op.to_le_bytes());
    }
    for literal in [0xe000_e417u32, 0xe000_e100, 0x4000_0810, 0x4001_3c14] {
        image.extend_from_slice(&literal.to_le_bytes());
    }
    image
}

fn read(m: &Machine, addr: u64) -> u64 {
    m.space("mem")
        .unwrap()
        .read(addr, Width::U32, MemAttrs::DEBUG)
        .unwrap()
}

fn board(recorder: &Arc<Recorder>) -> Machine {
    let mut source = catalog::machine("stm32f205").unwrap().source.to_owned();
    source.insert_str(source.rfind('}').unwrap(), BUTTON);
    let mut options = catalog::build_options().unwrap();
    options.realize = options.realize.with_quantum(MS);
    options.realize.media.insert("firmware", firmware());
    let button = keys::open(&options.realize.hosts, "button").unwrap();
    recorder
        .register(keys::channel("button"), keys::sink(&button))
        .unwrap();
    let mut m = build(
        "f205-input",
        &source,
        &catalog::registry().unwrap(),
        &options,
    )
    .unwrap();
    m.set_recorder(Arc::clone(recorder)).unwrap();

    let write = |at, value| {
        m.space("mem")
            .unwrap()
            .write(at, Width::U32, value, MemAttrs::DEFAULT)
            .unwrap();
    };
    write(0x4002_3830, 1 << 1); // RCC_AHB1ENR.GPIOBEN
    write(0x4002_3844, 1 << 14); // RCC_APB2ENR.SYSCFGEN
    write(0x4002_3840, 1 << 2); // RCC_APB1ENR.TIM4EN
    write(0x4002_040c, 1 << 14); // GPIOB_PUPDR pull-up on PB7
    write(0x4001_380c, 1 << 12); // SYSCFG_EXTICR2 line 7 selects B
    write(0x4001_3c08, 1 << 7); // EXTI_RTSR rising edge on release
    write(0x4001_3c00, 1 << 7); // EXTI_IMR
    write(0x4000_082c, 15_999); // TIM4_ARR, 1 ms at the reset HSI of 16 MHz
    write(0x4000_080c, 1); // DIER.UIE
    write(0x4000_0800, 1); // CR1.CEN
    m
}

#[test]
fn a_release_between_runs_precedes_the_next_tim4_update() {
    let recorder = Arc::new(Recorder::recording());
    let mut m = board(&recorder);
    let key = keys::channel("button");
    assert!(recorder.post(&key, &[0, 1]).unwrap());
    m.run_for(GlobalTime::from_nanos(1_750_000)).unwrap();
    let frontier = m.scheduler().frontier();
    assert!(frontier < m.now());
    assert_eq!(read(&m, 0x4002_0410) & (1 << 7), 0, "PB7 pressed");
    assert!(recorder.post(&key, &[0, 0]).unwrap());
    m.run_for(GlobalTime::from_nanos(2_250_000)).unwrap();
    assert_eq!(read(&m, RELEASED_AT), 1, "the release preceded tick 2");
    assert!(read(&m, TICKS) >= 3);
    let log = recorder.log();
    assert_eq!(log.events()[1].at, frontier);

    let replay = Arc::new(Recorder::replaying(log));
    let mut other = board(&replay);
    other.run_for(m.now()).unwrap();
    assert_eq!(other.state_hash().unwrap(), m.state_hash().unwrap());
}
