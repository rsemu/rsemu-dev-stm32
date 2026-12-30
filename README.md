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

Add these dependencies to `Cargo.toml`.

```toml
[dependencies]
rsemu-core = "0.2"
rsemu-dev-stm32 = { version = "0.3", features = ["dev-stm32-i2c"] }
```

Put this in `src/main.rs` and run `cargo run` to check the registered classes.

```rust
use rsemu_core::machine::Catalog;

fn main() -> rsemu_core::Result<()> {
    let mut catalog = Catalog::new();
    rsemu_dev_stm32::register(&mut catalog)?;
    assert!(catalog.registry().get("st.i2c").is_some());
    Ok(())
}
```

Component features include `dev-stm32`, `dev-stm32-adc`, `dev-stm32-aes`,
`dev-stm32-crc`, `dev-stm32-crs`, `dev-stm32-cryp`, `dev-stm32-dbgmcu`,
`dev-stm32-dcmi`, `dev-stm32-dma`, `dev-stm32-dma2d`, `dev-stm32-dmamux`,
`dev-stm32-dsi`.
The only default feature is `std`. See [Cargo.toml](Cargo.toml) for the full
feature list. For a `no_std` build with `alloc`, set `default-features = false`
on both dependencies and keep the component features you need.

The rsemu dependencies declared by this crate are `rsemu-core`, `rsemu-bus`,
`rsemu-cpu-riscv`, `rsemu-cpu-arm`, `rsemu-dev-storage`, `rsemu-dev-display`,
`rsemu-dev-periph`, `rsemu-dev-usb`, `rsemu-dev-secure`.

## Device guides

- [DMA engines](docs/devices/dma.md) covers peripheral requests and bus access.
- [Interrupts and timers](docs/devices/interrupts-timers.md) covers interrupt routing, timer triggers and watchdogs.
- [Clock and power control](docs/devices/stm32-clock-power.md) describes the RCC and power domains.

## STM32WB application core

The `stm32wb35` and `stm32wb55` machines accept `-p engine=jit-host`
for the Cortex-M4F application core. Build with `cpu-arm-v7m-lift` and
the host backend (`jit-x86` or `jit-arm64`). The default is `interp`.
The CPU may select the interpreter when a backend lacks the operations
it needs. The wireless coprocessor and the snapshot format stay the same.

## Developing

Clone [rsemu-dev](https://github.com/rsemu/rsemu-dev) and run these commands
from its root.

```sh
./clone-all.sh
cd crates/rsemu-dev-stm32
cargo test --all-features
```

The script checks out the crates side by side and writes
`crates/.cargo/config.toml`. Run Cargo inside the crate directory to use
the local dependencies. Each checkout has its own Git history.

See [the project guidelines](https://github.com/rsemu/rsemu/blob/master/CLAUDE.md)
for design rules, source provenance and commit conventions.

## License

MIT. See [LICENSE](LICENSE).
