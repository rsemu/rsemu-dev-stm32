# rsemu-dev-stm32

[![CI](https://github.com/rsemu/rsemu-dev-stm32/actions/workflows/ci.yml/badge.svg)](https://github.com/rsemu/rsemu-dev-stm32/actions/workflows/ci.yml)
[![crates.io](https://img.shields.io/crates/v/rsemu-dev-stm32.svg)](https://crates.io/crates/rsemu-dev-stm32)
[![docs.rs](https://img.shields.io/docsrs/rsemu-dev-stm32)](https://docs.rs/rsemu-dev-stm32)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)

STM32 microcontrollers peripherals and boards for the rsemu emulator.

Part of [rsemu](https://github.com/rsemu/rsemu), a multiplatform emulator in
pure Rust built bottom-up on a generic framework. rsemu is split into one
crate per family (CPU cores, device families, buses, host frontends), each in
its own repository under [github.com/rsemu](https://github.com/rsemu), so a
program can depend on exactly the parts it runs. `rsemu` itself is the CLI and
browser frontend over all of them.

## Using it

```toml
[dependencies]
rsemu-core = { version = "0.2", features = ["std"] }
rsemu-dev-stm32 = { version = "0.2", features = ["std"] }
```

A device family is used through `rsemu_core::machine::Catalog`:

```rust,ignore
let mut catalog = rsemu_core::machine::Catalog::new();
rsemu_dev_stm32::register(&mut catalog)?;
```

Every component is a Cargo feature, with the same name as in `rsemu`. This
crate's own: `dev-stm32`, `dev-stm32-adc`, `dev-stm32-aes`, `dev-stm32-crc`, `dev-stm32-crs`, `dev-stm32-cryp`, `dev-stm32-dbgmcu`, `dev-stm32-dcmi`, `dev-stm32-dma`, `dev-stm32-dma2d`, `dev-stm32-dmamux`, `dev-stm32-dsi` …. A feature that names a component of another rsemu
crate turns that crate on with it. `std` is a default feature;
`--no-default-features` is the `no_std + alloc` build.

Depends on: `rsemu-core`, `rsemu-bus`, `rsemu-cpu-riscv`, `rsemu-cpu-arm`, `rsemu-dev-storage`, `rsemu-dev-display`, `rsemu-dev-periph`, `rsemu-dev-usb`, `rsemu-dev-secure`.

## Device guides

- [DMA engines](docs/devices/dma.md) covers peripheral requests and bus access.
- [Interrupts and timers](docs/devices/interrupts-timers.md) covers interrupt routing, timer triggers and watchdogs.
- [Clock and power control](docs/devices/stm32-clock-power.md) describes the RCC and power domains.

## Developing

The rsemu crates are developed side by side, without a Cargo workspace. Clone
[rsemu-dev](https://github.com/rsemu/rsemu-dev) and run its `clone-all.sh` and
`gen-patch.py`: they check out every crate next to each other and write a
`.cargo/config.toml` in the parent directory whose `[patch.crates-io]` points
each `rsemu-*` dependency at its local checkout.

Design rules, provenance rules and commit conventions are rsemu's:
[CLAUDE.md](https://github.com/rsemu/rsemu/blob/master/CLAUDE.md).

## License

MIT. See [LICENSE](LICENSE).
