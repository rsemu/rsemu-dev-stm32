//! The STM32L4 Firewall on a board, with the three wires that are only a board.
//!
//! `src/dev/stm32/firewall/tests.rs` proves the state machine. This proves the
//! machine layer carries it: that clearing `SYSCFG_CFGR1.FWDIS` reaches the
//! firewall over a wire and switches it on, that `RCC_APB2ENR.FWEN` reaches it
//! over another and is what gives the register block a clock, that an illegal
//! access pulses a reset line the board drew to the core *and* to `rcc.fwrst`,
//! and that `RCC_CSR.FWRSTF` therefore says what rebooted the part.
//!
//! None of those can fail in a unit test and none can fail loudly: a board that
//! forgot `wire syscfg.fwdis -> fw.fwdis` has a firewall that protects nothing,
//! one that forgot `wire rcc.apb2en7 -> fw.clken` has one whose registers
//! answer before its clock exists, and one that forgot
//! `wire fw.reset -> rcc.fwrst` has a firmware that cannot tell a firewall
//! reset from a power-on.
//!
//! The accesses are made over the bus rather than by running a program, which
//! is the same choice `tests/stm32f407_wiring.rs` makes for the peripherals it
//! drives: an instruction fetch is an ordinary read with
//! [`AccessPurpose::FETCH`] on it, and hand-assembling a protected routine
//! would test the assembler.

#![cfg(all(
    feature = "dev-stm32-firewall",
    feature = "dev-stm32-exti",
    feature = "dev-stm32-rcc"
))]

mod common;

use crate::common::catalog;
use rsemu_core::error::BusError;
use rsemu_core::machine::Machine;
use rsemu_core::space::{AccessPurpose, MemAttrs};
use rsemu_core::value::Width;

/// The board, which is not in the catalog and is included by path.
const BOARD: &str = include_str!("../machines/tests/stm32l4-firewall.machine");

/// `SYSCFG`'s base (RM0351 Table 1).
const SYSCFG: u64 = 0x4001_0000;
/// `SYSCFG_CFGR1`, whose bit 0 is `FWDIS`.
const CFGR1: u64 = SYSCFG + 0x04;
/// `FWDIS`.
const FWDIS: u64 = 1 << 0;

/// The firewall's base (RM0351 §4.4).
const FW: u64 = 0x4001_1c00;
/// `FW_CSSA`, which is the block's first register.
const FW_CSSA: u64 = FW;
/// `RCC`'s base.
const RCC: u64 = 0x4002_1000;
/// `RCC_CSR` (RM0351 §6.4.29).
const CSR: u64 = RCC + 0x94;
/// `RCC_CSR.FWRSTF`, the firewall reset flag.
const FWRSTF: u64 = 1 << 24;
/// `RCC_CSR.RMVF`, which clears the reset flags. Bit 23 on an L4.
const RMVF: u64 = 1 << 23;
/// `RCC_APB2ENR` (RM0351 §6.4.16).
const APB2ENR: u64 = RCC + 0x60;
/// `RCC_APB2ENR.FWEN`, the firewall's clock gate.
const FWEN: u64 = 1 << 7;

/// The code segment: 0x08001000, 0x400 bytes.
const CSSA: u64 = 0x0000_1000;
/// Its length.
const CSL: u64 = 0x0000_0400;
/// The non-volatile data segment: 0x08002000, 0x200 bytes.
const NVDSSA: u64 = 0x0000_2000;
/// Its length.
const NVDSL: u64 = 0x0000_0200;

/// The code segment's base: the call gate's dummy first word.
const CODE: u64 = 0x0800_0000 + CSSA;
/// The call gate's entry — the *second* word of the segment (RM0351 §4.3.6).
const GATE: u64 = CODE + 4;
/// Its third word, which has to be the very next fetch.
const GATE_3RD: u64 = CODE + 8;
/// The middle of the protected routine, which is not a legal entry point.
const INSIDE_CODE: u64 = CODE + 0x20;
/// An interrupt handler, in the unprotected flash where §4.3.2 wants it.
const HANDLER: u64 = 0x0800_0000 + 0x200;
/// Unprotected flash, where the caller lives.
const OUTSIDE: u64 = 0x0800_0000 + 0x100;
/// The first word of the protected data.
const NVDS: u64 = 0x0800_0000 + NVDSSA;

fn boot() -> Machine {
    let mut options = catalog::build_options().expect("the catalog agrees with itself");
    options.realize.media.insert("firmware", vec![0u8; 0x100]);
    let registry = catalog::registry().expect("a registry");
    match rsemu_core::machine::build("stm32l4-firewall", BOARD, &registry, &options) {
        Ok(m) => m,
        Err(e) => panic!("the board does not realize: {e}"),
    }
}

/// A guest load, through the firewall.
fn load(m: &Machine, addr: u64) -> Result<u64, BusError> {
    m.space("cpubus")
        .expect("the core's space")
        .read(addr, Width::U32, MemAttrs::DEFAULT)
}

/// A guest store, through the firewall.
fn store(m: &Machine, addr: u64, value: u64) -> Result<(), BusError> {
    m.space("cpubus")
        .expect("the core's space")
        .write(addr, Width::U32, value, MemAttrs::DEFAULT)
}

/// An instruction fetch, through the firewall.
fn fetch(m: &Machine, addr: u64) -> Result<u64, BusError> {
    m.space("cpubus").expect("the core's space").read(
        addr,
        Width::U32,
        MemAttrs::DEFAULT.with_purpose(AccessPurpose::FETCH),
    )
}

/// A side-effect-free read, which the firewall lets through unjudged.
fn peek(m: &Machine, addr: u64) -> u64 {
    m.space("mem")
        .expect("the memory space")
        .read(addr, Width::U32, MemAttrs::DEBUG)
        .expect("a mapped word")
}

/// Walk the call gate: `CSSA + 4` then `CSSA + 8`, back to back.
fn enter(m: &Machine) {
    fetch(m, GATE).expect("the gate's second word");
    fetch(m, GATE_3RD).expect("and its third");
}

/// Program the two flash segments and enable the firewall.
///
/// Step 1 of RM0351 §4.3.5's procedure first: without `RCC_APB2ENR.FWEN` the
/// block is unclocked and the segment writes go nowhere.
fn arm(m: &Machine) {
    store(m, APB2ENR, FWEN | 1).expect("FWEN and SYSCFGEN");
    store(m, FW_CSSA, CSSA).expect("CSSA");
    store(m, FW + 0x04, CSL).expect("CSL");
    store(m, FW + 0x08, NVDSSA).expect("NVDSSA");
    store(m, FW + 0x0c, NVDSL).expect("NVDSL");
    store(m, CFGR1, 0).expect("FWDIS");
}

#[test]
fn the_board_realizes_with_the_firewall_in_front_of_the_core() {
    // `cpubus` is the core's space and holds nothing but the filter; `mem` is
    // the real map. A board that gave the core `mem` directly would work for
    // every test that does not involve a fetch, which is most of them.
    let m = boot();
    assert!(m.space("cpubus").is_some());
    assert!(m.space("mem").is_some());
    // The flash alias at zero answers through the filter, which is what the
    // core's first fetch of `SP` and `PC` goes through.
    assert!(fetch(&m, 0).is_ok());
    assert_eq!(load(&m, FW + 0x20).ok(), Some(0), "FW_CR reads back");
}

#[cfg(feature = "machine-stm32l476-firewall")]
fn catalog_l47x(name: &str) -> Machine {
    let entry = catalog::machine(name).unwrap();
    let mut options = catalog::build_options().unwrap();
    let mut image = vec![0; 0x2400];
    image[..4].copy_from_slice(&0x2001_8000u32.to_le_bytes());
    image[4..8].copy_from_slice(&0x0800_0009u32.to_le_bytes());
    image[8..10].copy_from_slice(&0xe7feu16.to_le_bytes()); // b .
    image[0x2000..0x2004].copy_from_slice(&0x1234_abcdu32.to_le_bytes());
    options.realize.media.insert("firmware", image);
    let registry = catalog::registry().unwrap();
    rsemu_core::machine::build(entry.name, entry.source, &registry, &options).unwrap()
}

#[cfg(feature = "machine-stm32l476-firewall")]
#[test]
fn the_catalog_l476_has_an_optional_firewall_on_all_three_bus_masters() {
    check_l47x_firewall(catalog_l47x("stm32l476-firewall"));
}

#[cfg(feature = "machine-stm32l475")]
#[test]
fn the_l475rg_has_the_l47x_firewall_and_no_lcd() {
    let m = catalog_l47x("stm32l475");
    assert_eq!(m.name(), "stm32l475");
    assert_eq!(load(&m, 0xe004_2000).unwrap() & 0xfff, 0x415);
    assert_eq!(load(&m, 0x1fff_7500).unwrap() & 0x1f, 0, "LQFP64");
    // DS10969 Rev 5 §3.5, 1 MiB flash, 96 KiB SRAM1 and 32 KiB SRAM2.
    for end in [0x0810_0000, 0x2001_8000, 0x1000_8000] {
        assert!(load(&m, end - 4).is_ok());
        assert_eq!(load(&m, end), Err(BusError::Unassigned));
    }
    assert_eq!(load(&m, 0x4000_2400), Err(BusError::Unassigned), "LCD");
    check_l47x_firewall(m);
}

#[cfg(feature = "machine-stm32l476-firewall")]
fn check_l47x_firewall(m: Machine) {
    for (master, bus) in [("cpu", "cpubus"), ("dma1", "dmabus"), ("dma2", "dmabus")] {
        let index = m.device(master).unwrap().space_index().unwrap();
        assert_eq!(m.spaces()[index].name(), bus, "{master}");
    }
    // FW_CR is the last mapped word. The clock gates writes to the block.
    store(&m, FW + 0x20, 0).unwrap();
    store(&m, FW_CSSA, CSSA).unwrap();
    store(&m, APB2ENR, FWEN | 1).unwrap(); // FWEN, SYSCFGEN
    assert_eq!(load(&m, FW_CSSA), Ok(0));
    for offset in [0x10, 0x14] {
        store(&m, FW + offset, u32::MAX.into()).unwrap();
        assert_eq!(load(&m, FW + offset), Ok(0x1_ffc0)); // ADD[16:6]
        store(&m, FW + offset, 0).unwrap();
    }
    arm(&m);
    enter(&m);
    assert_eq!(load(&m, NVDS), Ok(0x1234_abcd));
    // Even with the CPU's call gate open, DMA access causes a reset.
    assert_eq!(
        m.space("dmabus")
            .unwrap()
            .read(NVDS, Width::U32, MemAttrs::DEFAULT),
        Err(BusError::Protected)
    );
    assert_ne!(peek(&m, CSR) & FWRSTF, 0);
}

#[test]
fn clearing_fwdis_over_the_wire_is_what_switches_the_firewall_on() {
    // The seam: `SYSCFG_CFGR1.FWDIS` had no reader at all before this board.
    let m = boot();
    assert_eq!(load(&m, CFGR1).ok(), Some(FWDIS), "FWDIS resets high");

    store(&m, APB2ENR, FWEN).expect("FWEN");
    store(&m, FW_CSSA, CSSA).expect("CSSA");
    store(&m, FW + 0x04, CSL).expect("CSL");
    assert!(
        fetch(&m, INSIDE_CODE).is_ok(),
        "the segments are programmed but the firewall is still idle"
    );

    store(&m, CFGR1, 0).expect("the one write a trusted bootloader makes");
    assert_eq!(load(&m, CFGR1).ok(), Some(0));
    assert_eq!(
        fetch(&m, INSIDE_CODE),
        Err(BusError::Protected),
        "FWDIS was cleared and the fence did not come up — check `wire \
         syscfg.fwdis -> fw.fwdis`"
    );
}

#[test]
fn an_illegal_entry_resets_the_machine_and_rcc_says_it_was_the_firewall() {
    // The other wire, and the reason it is two wires and not one: the core is
    // reset, and `RCC_CSR` remembers why, because the flag is RCC's state.
    let m = boot();
    // Clear whatever the power-on left in `CSR`, so `FWRSTF` is unambiguous.
    store(&m, CSR, RMVF).expect("RMVF");
    assert_eq!(peek(&m, CSR) & FWRSTF, 0, "no firewall reset yet");

    arm(&m);
    assert_eq!(fetch(&m, INSIDE_CODE), Err(BusError::Protected));
    assert_ne!(
        peek(&m, CSR) & FWRSTF,
        0,
        "the firewall reset the machine and `RCC_CSR.FWRSTF` did not latch — \
         check `wire fw.reset -> rcc.fwrst`"
    );

    // A second illegal access latches it again, which is what a firmware that
    // cleared the flag and then tripped the fence twice would see.
    store(&m, CSR, RMVF).expect("RMVF");
    assert_eq!(peek(&m, CSR) & FWRSTF, 0);
    assert_eq!(load(&m, NVDS), Err(BusError::Protected));
    assert_ne!(peek(&m, CSR) & FWRSTF, 0);
}

#[test]
fn the_protected_data_is_reachable_only_through_the_call_gate() {
    let m = boot();
    store(&m, NVDS, 0xc0ff_ee00).expect("seed the protected data");
    arm(&m);

    assert_eq!(
        load(&m, NVDS),
        Err(BusError::Protected),
        "untrusted code read the protected data"
    );
    enter(&m);
    assert_eq!(load(&m, NVDS).ok(), Some(0xc0ff_ee00));

    // `FW_CR.FPA` is the exit protocol: set it, then leave. Without it the
    // fetch outside the code segment is a reset.
    store(&m, FW + 0x20, 1).expect("FPA");
    assert!(fetch(&m, OUTSIDE).is_ok());
    assert_eq!(
        load(&m, FW + 0x20).ok(),
        Some(0),
        "the hardware cleared FPA"
    );
    assert_eq!(load(&m, NVDS), Err(BusError::Protected), "closed again");
}

#[test]
fn the_board_snapshots_and_restores_with_the_firewall_open() {
    // The open/closed bit has no register, so a snapshot that dropped it would
    // restore a machine whose protected code is suddenly unreachable — or,
    // worse, reachable.
    let m = boot();
    arm(&m);
    enter(&m);

    let bytes = m.save().expect("the machine snapshots");
    let before = m.state_hash().expect("a hash");

    let mut other = boot();
    other.load(&bytes).expect("the snapshot loads");
    assert_eq!(
        other.state_hash().expect("a hash"),
        before,
        "a save/load round trip changed the machine's state hash"
    );
    assert!(load(&other, NVDS).is_ok(), "still open after the restore");
}

#[test]
fn an_interrupt_taken_while_open_reaches_rcc_through_the_same_two_wires() {
    // The interrupt case, end to end on a board, because it is the one place
    // where a firmware sees the whole story: the handler runs (the firewall
    // having closed behind it), the return into the protected routine trips the
    // fence, and `RCC_CSR.FWRSTF` is what says so afterwards.
    //
    // RM0351 §4.3.2 and AN4730 §2.2. Nothing here tells the firewall an
    // exception was taken — there is no such seam and the silicon has no such
    // rule; the handler's fetch is judged as the ordinary exit it looks like.
    let m = boot();
    store(&m, CSR, RMVF).expect("RMVF");
    arm(&m);
    enter(&m);
    assert!(load(&m, NVDS).is_ok(), "open");

    // A call gate that leaves `FPA` set is AN4730's "does not manage the bit
    // FPA" shape, and it is the one where the interrupt is survivable.
    store(&m, FW + 0x20, 1).expect("FPA");
    assert!(fetch(&m, HANDLER).is_ok(), "the handler runs unprotected");
    assert_eq!(peek(&m, CSR) & FWRSTF, 0, "and nothing reset yet");
    assert_eq!(
        load(&m, NVDS),
        Err(BusError::Protected),
        "the firewall closed as the handler was entered"
    );

    // Everything after that is a reset, including the perfectly ordinary
    // `BX LR` back into the middle of the interrupted routine.
    store(&m, CSR, RMVF).expect("RMVF");
    assert_eq!(fetch(&m, INSIDE_CODE), Err(BusError::Protected));
    assert_ne!(
        peek(&m, CSR) & FWRSTF,
        0,
        "returning into the protected code did not reach `rcc.fwrst`"
    );
}

#[test]
fn the_firewall_hears_nothing_until_rcc_gives_it_a_clock() {
    // The third wire, and the third thing only a board can test:
    // `RCC_APB2ENR.FWEN` is step 1 of §4.3.5's procedure, so until it is set
    // the segment registers swallow every write. A board that forgot
    // `wire rcc.apb2en7 -> fw.clken` would let a firmware skip the step.
    let m = boot();
    assert_eq!(load(&m, APB2ENR).ok(), Some(0), "FWEN resets low");

    store(&m, FW_CSSA, CSSA).expect("CSSA");
    assert_eq!(
        load(&m, FW_CSSA).ok(),
        Some(0),
        "the block is unclocked and took the write anyway"
    );

    store(&m, APB2ENR, FWEN).expect("FWEN");
    store(&m, FW_CSSA, CSSA).expect("CSSA");
    assert_eq!(load(&m, FW_CSSA).ok(), Some(CSSA), "and now it lands");
}
