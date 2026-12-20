//! STM32H573 flash registers in non-secure user-flash boot mode.
//!
//! Sources: ST RM0481, FLASH interface, and ST CMSIS stm32h573xx.h
//! (Apache-2.0, 884b8dc7), FLASH_TypeDef and FLASH_CR/SR/CCR bit positions.
//! ST stm32h5xx_hal_flash_ex.h (BSD-3-Clause, d38485c5) supplies the
//! encodings of the fixed product state, TZEN and boot-lock options.

use super::*;

const NSKEYR: u64 = 0x04;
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
const ERROR_MASK: u32 = 0x001e_0000;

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
        OPTCR => 1,                 // OPTLOCK
        0x50 | 0x54 => 0xed << 8,   // OPTSR_CUR/PRG, open part
        0x70 | 0x74 => 0xc3 << 24,  // OPTSR2_CUR/PRG, TrustZone disabled
        0x80 | 0x84 => 0x0800_00c3, // NSBOOTR_CUR/PRG, user flash
        _ => 0,
    }
}

impl Shared {
    pub(super) fn write_h5(&self, state: &mut State, offset: u64, value: u32) -> MemResult<After> {
        match offset {
            ACR => *state.word_mut(ACR) = value & 0x13f, // PRFTEN, WRHIGHFREQ, LATENCY
            NSKEYR => self.write_key(state, value)?,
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
                *state.word_mut(U5_NSCR) = cr | L4_CR_OPTLOCK;
                if value & START != 0 {
                    self.erase_u5(state, cr, U5_NS);
                }
            }
            _ => {}
        }
        Ok(After::default())
    }
}
