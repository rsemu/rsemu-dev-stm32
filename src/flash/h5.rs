//! STM32H573 flash registers in non-secure user-flash boot mode.
//!
//! Sources: ST RM0481, FLASH interface, and ST CMSIS stm32h573xx.h
//! (Apache-2.0, 884b8dc7), FLASH_TypeDef and FLASH_CR/SR/CCR bit positions.
//! ST stm32h5xx_hal_flash_ex.h (BSD-3-Clause, d38485c5) supplies the
//! encodings of the fixed product state, TZEN and boot-lock options.

use super::*;

const NSKEYR: u64 = 0x04;
const OPTKEYR: u64 = 0x0c;
const OPTCR: u64 = 0x1c;
const NSCCR: u64 = 0x30;
const LOCK: u32 = 1;
const PG: u32 = 1 << 1;
const SER: u32 = 1 << 2;
const BER: u32 = 1 << 3;
const START: u32 = 1 << 5;
const SNB: u32 = 0x7f << 6;
const MER: u32 = 1 << 15;
const BKSEL: u32 = 1 << 31;
const EOP: u32 = 1 << 16;
const START_OPT: u32 = 1 << 1;
const OPTCHANGEERR: u32 = 1 << 23;
const ERROR_MASK: u32 = 0x001e_0000 | OPTCHANGEERR;

// The H5 and U5 share an engine and a snapshot layout. Map the H5's
// adjacent CUR/PRG pairs to slots in that layout, never to U5 bus addresses.
// Slot 0 is private to the engine (geometry and access mode).
const OPTSR: usize = 1;
const OPTSR2: usize = 2;
const NSBOOTR: usize = 3;
const WRP1R: usize = 6;
const WRP2R: usize = 10;
const USER: u32 = 0x0033_00df; // watchdogs, reset, HSLV, brownout
const USER2: u32 = 0x17c; // SRAM reset, ECC and USBPD_DIS

fn slot(offset: u64) -> Option<usize> {
    match offset & !4 {
        0x50 => Some(OPTSR),
        0x70 => Some(OPTSR2),
        0x80 => Some(NSBOOTR),
        0xe8 => Some(WRP1R),
        0x1e8 => Some(WRP2R),
        _ => None,
    }
}

fn shadow(slot: usize) -> u64 {
    Variant::H5.option_words()[slot]
}

/// Initial user configuration (RM0481 Rev 6, Table 55). Open device,
/// user-flash boot, TrustZone disabled and no protected groups.
pub(super) fn defaults(stored: &mut [u32; OPT_WORDS]) {
    stored[OPTSR] = (0xb4 << 22) | (0xed << 8) | 0x0030_00df;
    stored[OPTSR2] = (0xc3 << 24) | USER2;
    stored[NSBOOTR] = 0x0800_00c3;
    stored[WRP1R] = u32::MAX;
    stored[WRP2R] = u32::MAX;
}

pub(super) fn load_legacy(state: &mut State) {
    // Before option programming, the unused slots held the U5 boot
    // defaults. This value cannot be an H5 OPTSR (PRODUCT_STATE = 0).
    if state.stored[OPTSR] == 0x0800_007f {
        defaults(&mut state.stored);
        state.load_option_bytes(Variant::H5);
    }
}

/// Each zero bit protects four consecutive 8 KiB sectors (RM0481 §7.6.8).
/// Programming a shadow leaves protection unchanged until OPTSTRT completes.
pub(super) fn protected(state: &State, offset: u64, len: u64) -> bool {
    const GROUP: u64 = 4 * U5_PAGE;
    let end = offset.saturating_add(len).min(2 * BANK);
    (offset / GROUP..end.div_ceil(GROUP)).any(|group| {
        let slot = if group < 32 { WRP1R } else { WRP2R };
        state.stored[slot] & (1 << (group % 32)) == 0
    })
}

// All the H5-specific control bits fit in one otherwise unused word
// (OPSR isn't exposed). The engine uses its own NSCR and NSSR encoding.
const CONTROL: u64 = 0x18;

// PGSERR includes invalid program sequences, STRBERR reports a write
// with invalid strobes and INCERR a conflicting programmed quad-word.
const FLAGS: &[(u32, u32)] = &[
    (SR_EOP, EOP),
    (SR_WRPERR, 1 << 17),
    (SR_PGSERR | SR_PGAERR, 1 << 18),
    (L4_SR_SIZERR, 1 << 19),
    (SR_PROGERR, 1 << 20),
    (U5_SR_OPTWERR, OPTCHANGEERR),
];

fn status(state: &State) -> u32 {
    let sr = state.word(U5_NSSR);
    let mut value = u32::from(sr & SR_BSY != 0) | (u32::from(sr & U5_SR_WDW != 0) << 1);
    for &(mask, flag) in FLAGS {
        if sr & mask != 0 {
            value |= flag;
        }
    }
    value
}

pub(super) fn error_irq(state: &State) -> bool {
    state.word(CONTROL) & ERROR_MASK & status(state) != 0
}

pub(super) fn read(state: &State, offset: u64) -> u32 {
    match offset {
        ACR => state.word(ACR),
        U5_NSSR => status(state),
        U5_NSCR => state.word(CONTROL) | u32::from(state.word(U5_NSCR) & CR_LOCK != 0),
        OPTCR => {
            u32::from(state.word(U5_NSCR) & L4_CR_OPTLOCK != 0)
                | (u32::from(state.pending == Pending::Option) << 1)
        }
        _ => {
            let Some(slot) = slot(offset) else { return 0 };
            if offset & 4 == 0 {
                state.stored[slot]
            } else {
                state.word(shadow(slot))
            }
        }
    }
}

impl Shared {
    /// RM0481 §§7.4.3, 7.9.4, 7.9.12. An invalid set is rejected as
    /// a whole, leaving the proposed words visible for correction.
    fn start_h5_options(&self, state: &mut State) {
        if self.busy(state) || state.wbuf_mask != 0 || state.word(U5_NSSR) & U5_ERRORS != 0 {
            self.fail(state, SR_PGSERR);
            return;
        }
        // These boards have a fixed boot configuration and product state.
        for (slot, mutable) in [(OPTSR, USER), (OPTSR2, USER2), (NSBOOTR, 0)] {
            if (state.word(shadow(slot)) ^ state.stored[slot]) & !mutable != 0 {
                self.fail(state, U5_SR_OPTWERR);
                return;
            }
        }
        self.start_options(state);
    }

    pub(super) fn write_h5(&self, state: &mut State, offset: u64, value: u32) -> MemResult<After> {
        match offset {
            ACR => *state.word_mut(ACR) = value & 0x13f, // PRFTEN, WRHIGHFREQ, LATENCY
            NSKEYR => self.write_key(state, value)?,
            OPTKEYR => {
                // A wrong or repeated unlock requires a system reset
                // (RM0481 §§7.9.13, 7.11.4 and 7.11.8).
                if self.opt_unlocked(state) {
                    *state.word_mut(U5_NSCR) |= L4_CR_OPTLOCK;
                    state.optkey_error = true;
                }
                self.write_optkey(state, value)?;
                if state.optkey_error {
                    return Err(BusError::BadAccess);
                }
            }
            OPTCR if self.opt_unlocked(state) => {
                if value & LOCK != 0 {
                    *state.word_mut(U5_NSCR) |= L4_CR_OPTLOCK;
                } else if value & START_OPT != 0 {
                    self.start_h5_options(state);
                }
            }
            NSCCR => {
                for &(mask, flag) in FLAGS {
                    if value & flag != 0 {
                        *state.word_mut(U5_NSSR) &= !mask;
                    }
                }
            }
            U5_NSCR if state.word(U5_NSCR) & CR_LOCK == 0 => {
                let active = value & (PG | SER | BER | MER | SNB | BKSEL | EOP | ERROR_MASK);
                *state.word_mut(CONTROL) = active;
                let mut cr = (active & (PG | SER)) >> 1 | (active & SNB) >> 3;
                if active & BKSEL != 0 {
                    cr |= L4_CR_BKER;
                }
                if active & MER != 0 {
                    cr |= L4_CR_MER1 | L4_CR_MER2;
                } else if active & BER != 0 {
                    cr |= if active & BKSEL != 0 {
                        L4_CR_MER2
                    } else {
                        L4_CR_MER1
                    };
                }
                if active & EOP != 0 {
                    cr |= CR_EOPIE;
                }
                if value & LOCK != 0 {
                    cr |= CR_LOCK;
                }
                *state.word_mut(U5_NSCR) = cr | (state.word(U5_NSCR) & L4_CR_OPTLOCK);
                if value & START != 0 {
                    self.erase_u5(state, cr, U5_NS);
                }
            }
            _ if offset & 4 != 0
                && self.opt_unlocked(state)
                && state.pending != Pending::Option =>
            {
                if let Some(slot) = slot(offset) {
                    *state.word_mut(shadow(slot)) = value;
                } else if matches!(
                    offset,
                    0x64 | 0x6c | 0x8c | 0x94 | 0xe4 | 0xf4 | 0xfc | 0x1e4 | 0x1f4 | 0x1fc
                ) {
                    // Unsupported option groups must not silently appear to commit.
                    return Err(BusError::BadAccess);
                }
            }
            _ => {}
        }
        Ok(After::default())
    }
}
