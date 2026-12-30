# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

`rsemu-dev-stm32` was split out of [`rsemu`](https://github.com/rsemu/rsemu) after
rsemu 0.0.29. For the history of this code before 0.1.0, see
[rsemu's changelog](https://github.com/rsemu/rsemu/blob/master/CHANGELOG.md).

## [Unreleased]
## [0.3.9](https://github.com/rsemu/rsemu-dev-stm32/compare/v0.3.8...v0.3.9) - 2026-12-30

### Added

- *(stm32wb)* expose the application core engine on WB35 and WB55
## [0.3.8](https://github.com/rsemu/rsemu-dev-stm32/compare/v0.3.7...v0.3.8) - 2026-12-30

### Fixed

- *(dcmi)* preserve pixel clocks and batch selected bytes by row
## [0.3.7](https://github.com/rsemu/rsemu-dev-stm32/compare/v0.3.6...v0.3.7) - 2026-12-20

### Added

- *(stm32h573)* boot a Secure first bank and hand off to a Non-secure application
- *(gtzc)* model the STM32H573 peripheral and SRAM gate layout
- *(stm32h573)* program flash user options and sector write protection

### Other

- *(dcmi)* borrow cropped rows and batch aligned 8-bit samples
## [0.3.6](https://github.com/rsemu/rsemu-dev-stm32/compare/v0.3.5...v0.3.6) - 2026-12-20

### Other

- require the SC031GS camera release for the H573 fixture
- *(stm32h573)* exercise Keycard Shell buses and all twelve keypad contacts
- *(stm32h573)* configure SC031GS over I2C and capture mono frames with GPDMA
- *(stm32h573)* exercise panel, camera DMA and timed USART from Thumb
## [0.3.5](https://github.com/rsemu/rsemu-dev-stm32/compare/v0.3.4...v0.3.5) - 2026-12-20

### Added

- *(machine)* wire STM32H573 USB FS and exercise EP0 from Thumb firmware
- *(dev-usbfs)* model the STM32H573 USB DRD FS device registers and PMA
- *(dev-flash)* model STM32H573 non-secure flash programming and erase
- *(machine)* add the STM32H573 user-flash boot board and chip template
- *(dev-gpdma)* support the eight-channel STM32H573 controllers
- *(dev-pwr)* model STM32H573 voltage scaling and backup domain access
- *(dev-rcc)* add the STM32H573 clock tree and reset banks

### Fixed

- *(dev-usbfs)* reconcile bus attachment on RCC reset and snapshot load
- *(dev-dcmi)* capture JPEG packets across short VSYNC pulses

### Other

- *(stm32)* avoid temporary H7 SPI pin and DMA allocations
- *(stm32)* mirror the Cortex-M SEVONPEND workload
## [0.3.4](https://github.com/rsemu/rsemu-dev-stm32/compare/v0.3.3...v0.3.4) - 2026-12-20

### Added

- *(dev-stm32)* add the STM32L475RG machine
- *(dev-stm32)* offer an STM32L476 board with the firewall

### Fixed

- *(dev-stm32)* pack and unpack DMA stream items in FIFO mode
- *(dev-stm32)* finish an armed DCMI snapshot on software stop
- *(spi-h7)* recognize an initially low slave select
## [0.3.3](https://github.com/rsemu/rsemu-dev-stm32/compare/v0.3.2...v0.3.3) - 2026-12-14

### Fixed

- *(dev-stm32)* wire the U5G9 OTG_HS core to its embedded PHY
- *(dev-stm32)* keep the U5 generator in sync with the LTDC template
- *(dev-stm32)* apply live TZSC attributes to LTDC transfer probes
## [0.3.2](https://github.com/rsemu/rsemu-dev-stm32/compare/v0.3.1...v0.3.2) - 2026-12-13

### Other

- *(dev-stm32)* reuse timer direction between events
## [0.3.1](https://github.com/rsemu/rsemu-dev-stm32/compare/v0.3.0...v0.3.1) - 2026-12-13

### Other

- build sibling crates only for components that need them
- publish releases using crates.io trusted publishing
- import split crates directly in STM32
- align contributor guidance with the split repositories
- show a runnable catalog example and the local checkout layout
- point clock references in board files and generators at rsemu-core
- keep DMA, interrupt and timer guides with the STM32 peripherals
## [0.3.0](https://github.com/rsemu/rsemu-dev-stm32/compare/v0.2.3...v0.3.0) - 2026-12-13

### Added

- *(machine)* register the family version with the catalog
- expose the crate version for snapshot metadata
- *(machine)* expose seeded sram power-on patterns on stm32h7 boards
- *(dev-stm32-spi-h7)* clock slave frames from a transactional SPI master
- *(machine)* wire I2C5 and I2C6 on the STM32U5G9

### Other

- require rsemu-core 0.2.3 for versioned registration
- *(machine)* measure H753 events only inside the timed interval
- *(machine)* check pb7 release timing before a tim4 update on stm32f205
## [0.2.3](https://github.com/rsemu/rsemu-dev-stm32/compare/v0.2.2...v0.2.3) - 2026-12-13

### Other

- move to rsemu-cpu-arm 0.4 and rsemu-cpu-x86 0.4
## [0.2.2](https://github.com/rsemu/rsemu-dev-stm32/compare/v0.2.1...v0.2.2) - 2026-12-12

### Other

- move to rsemu-cpu-arm 0.3 and rsemu-cpu-x86 0.3
## [0.2.1](https://github.com/rsemu/rsemu-dev-stm32/compare/v0.2.0...v0.2.1) - 2026-12-12

### Other

- take stm32wb-cpu2 from rsemu, and fix links that left with the split
- move tft_panel's tearing-effect test from rsemu
- run the L4 lockstep suites and board tests on a native aarch64 runner
- restore v7m_dispatch's board table and firewall rows as v7m_board_dispatch
- point the usage snippet at the 0.2 series
- move the STM32L4 benchmarks from rsemu
- move the STM32 integration tests from rsemu
- point the machine generators at this crate's layout
## [0.2.0](https://github.com/rsemu/rsemu-dev-stm32/compare/v0.1.0...v0.2.0) - 2026-12-11

### Added

- *(machine)* map the U5's SYSCFG and the U5G9's GPIOJ
- *(dev-rcc)* take the HSE crystal as one machine parameter
- *(machine)* place LPTIM1/3/4 and RAMCFG on the STM32U5 boards
- *(dev-ramcfg)* the STM32U5 SRAM configuration controller
- *(dev-lptim)* the STM32U5 low-power timer on its CCIPR3 kernel clock
- *(dev-dma2d)* convert the H7's YCbCr foreground
- *(machine)* stm32u5g9-tz, the larger U5 die the Trezor Safe 7 runs on
- *(dev-stm32)* the STM32U5G9's GFXMMU, GPU2D, DSI host, GTZC1 and 4 MiB flash

### Fixed

- *(dev-gpdma)* count burst beats only on the 2D channels
- *(machine)* take a system reset at the instruction that asked for it
- *(dev-flash)* keep FLASH_ACR.EMPTY across a system reset
- *(dev-flash)* decode the 256-page U5 parts' block-based words to +0x10C
- *(dev-jpeg)* let the H7's MDMA triggers follow the FIFO flags
- *(dev-stm32-tim)* record an input edge driven ahead of the timer in a dispatched round
- *(machine)* give the H7 boards' SDMMC1 the bus its IDMA masters
- *(dev-atecc)* stamp a UART host's tokens with when they were on the wire
- *(dev-stm32-tim)* place a clock-gate or trigger edge where its writer stands on a shared crystal

### Other

- start the 0.2 series with rsemu-core 0.2
- ask for every rsemu crate at 0.2
- *(dev-stm32-dma2d)* name alloc's vec! where std's prelude is absent
- *(dev-stm32-spi)* end no round at a frame only unseen parts hear
- *(dev-stm32)* name private items in quiet_between_events without linking them
- *(dev-stm32)* pass DMA2D and MDMA by at a round's close while they have no event
- *(dev-stm32-ltdc)* count frames forward exactly as the timing generator walks
- *(dev-stm32)* say why DMA2D and MDMA stay caught up every round
- *(dev-stm32-ltdc)* let a round's close pass by the LTDC, counting its frames to the present
- *(dev-stm32-usart)* let a round's close pass by a timed USART on a character port
- unlink private items from public documentation again
- *(dev-stm32-i2c-v2)* deliver an operation's edges whole on a wired link, and stay quiet between events
- *(dev-stm32)* let a round's close pass by the STM32 devices that are quiet between events
- stop linking two private items from public documentation
- *(dev-stm32-spi-h7)* stay quiet between events, and take a catch-up's edges with one look-up
- *(dev-stm32-dma)* decode a unit once per beat, and re-drive only the channels a request moved
- *(dev-stm32-spi-h7)* deliver a wired frame whole when only SPI parts see its edges
## [0.1.0](https://github.com/rsemu/rsemu-dev-stm32/releases/tag/v0.1.0) - 2026-12-09

### Added

- First release as a crate of its own, split out of [rsemu](https://github.com/rsemu/rsemu) (`docs/split/design.md`, Phase B). The code's history is rsemu's: see its changelog.
