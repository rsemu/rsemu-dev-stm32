//! What the integration tests and benchmarks share: the catalog they build
//! the STM32 boards from, under the names the rsemu umbrella crate gives it.
//!
//! These files came from rsemu's `tests/` and `benches/`, where
//! `rsemu::machine::catalog` composed every family in the build. Here the
//! catalog is the families an STM32 board can name: this crate, the cores
//! (`cpu.arm`, and `cpu.riscv` for the test boards that drive a peripheral
//! from a hart), the bus fabrics, and the device families a board file
//! places beside the chip (dev-dependencies at the versions the crate
//! itself asks for). `machine` and `host` below are rsemu-core's modules
//! with that catalog and the panel capture added, so a moved file changes
//! its `rsemu::` prefix and nothing else.

// Every test binary includes this module and each uses a different part.
#![allow(dead_code, unused_imports, unreachable_pub)]

/// rsemu-core's `machine` module, plus [`catalog`](machine::catalog).
pub mod machine {
    pub use rsemu_core::machine::*;

    /// The composed catalog: the free functions rsemu's
    /// `machine::catalog` has, over the families this crate's tests need.
    pub mod catalog {
        use rsemu_core::Registry;
        use rsemu_core::Result;
        use rsemu_core::machine::{Bindings, BuildOptions, Catalog, CatalogEntry, ClassTable};

        /// Every family an STM32 board, or a test board beside one, names.
        ///
        /// # Errors
        ///
        /// If two families claim the same class.
        pub fn compose() -> Result<Catalog> {
            let mut c = Catalog::new();
            rsemu_cpu_riscv::register(&mut c)?;
            rsemu_cpu_arm::register(&mut c)?;
            rsemu_bus::register(&mut c)?;
            rsemu_dev_storage::register(&mut c)?;
            rsemu_dev_display::register(&mut c)?;
            rsemu_dev_periph::register(&mut c)?;
            rsemu_dev_secure::register(&mut c)?;
            rsemu_dev_usb::register(&mut c)?;
            // The crate is empty without a component (its `#![cfg]`).
            #[cfg(any(
                feature = "dev-stm32",
                feature = "dev-stm32-dma",
                feature = "dev-stm32-dma2d",
                feature = "dev-stm32-ltdc",
                feature = "dev-stm32-dsi",
                feature = "dev-stm32-dmamux",
                feature = "dev-stm32-sdmmc",
                feature = "dev-stm32-sdio",
                feature = "dev-stm32-spi",
                feature = "dev-stm32-spi-h7",
                feature = "dev-stm32-octospi",
                feature = "dev-stm32-quadspi",
                feature = "dev-stm32-i2c",
                feature = "dev-stm32-i2c-v2",
                feature = "dev-stm32-tim",
                feature = "dev-stm32-exti",
                feature = "dev-stm32-firewall",
                feature = "dev-stm32-gtzc",
                feature = "dev-stm32-gpdma",
                feature = "dev-stm32-wdg",
                feature = "dev-stm32-dbgmcu",
                feature = "dev-stm32-crc",
                feature = "dev-stm32-fmc",
                feature = "dev-stm32-usbfs",
                feature = "dev-stm32-hash",
                feature = "dev-stm32-cryp",
                feature = "dev-stm32-saes",
                feature = "dev-stm32-aes",
                feature = "dev-stm32-pka",
                feature = "dev-stm32-flash",
                feature = "dev-stm32-flash-h7",
                feature = "dev-stm32-flash-f0",
                feature = "dev-stm32-rcc",
                feature = "dev-stm32-rcc-f0",
                feature = "dev-stm32-pwr",
                feature = "dev-stm32-icache",
                feature = "dev-stm32-rtc",
                feature = "dev-stm32-tamp",
                feature = "dev-stm32-rng",
                feature = "dev-stm32-ipcc",
                feature = "dev-stm32-hsem",
                feature = "dev-stm32-crs",
                feature = "dev-stm32-adc",
                feature = "dev-stm32-tsc",
                feature = "dev-stm32-wb-cpu2",
                feature = "machine-spi-flash"
            ))]
            rsemu_dev_stm32::register(&mut c)?;
            Ok(c)
        }

        fn composed() -> Catalog {
            compose().expect("this build's families compose")
        }

        /// The device classes the families register.
        pub fn registry() -> Result<Registry> {
            Ok(compose()?.registry().clone())
        }

        /// The families' bindings.
        pub fn bindings() -> Result<Bindings> {
            Ok(compose()?.bindings().clone())
        }

        /// The validator's class table.
        pub fn classes() -> ClassTable {
            composed().classes().clone()
        }

        /// Build options wired to the families' classes, bindings, shipped
        /// descriptions and snapshot migrations.
        pub fn build_options() -> Result<BuildOptions> {
            Ok(compose()?.build_options())
        }

        /// Every board the families ship.
        pub fn machines() -> Vec<&'static CatalogEntry> {
            composed().machines().to_vec()
        }

        /// One shipped board by name, with or without its `.machine` suffix.
        pub fn machine(name: &str) -> Option<&'static CatalogEntry> {
            compose().ok()?.machine(name)
        }

        /// The chip templates the families ship, as `(stem, text)`.
        pub fn templates() -> Vec<(&'static str, &'static str)> {
            composed().templates().to_vec()
        }

        /// One chip template by name, stem or file name.
        pub fn template(name: &str) -> Option<&'static str> {
            let file = name.strip_prefix("machines/").unwrap_or(name);
            let stem = file.strip_suffix(".machine").unwrap_or(file);
            templates()
                .into_iter()
                .find(|(t, _)| *t == stem || t.strip_suffix("-chip") == Some(stem))
                .map(|(_, text)| text)
        }
    }
}

/// rsemu-core's `host` seams, plus [`panel`](host::display::panel).
pub mod host {
    pub use rsemu_core::host::*;

    /// rsemu-core's display seam, plus the panel capture.
    pub mod display {
        pub use rsemu_core::host::display::*;

        /// Getting a host a scanout out of a described machine's panel.
        pub mod panel {
            pub use rsemu_dev_display::lcd::panel_display::PanelScanout;

            /// The interception that keeps a handle on every panel built.
            pub mod capture {
                use rsemu_core::Result;
                use rsemu_core::machine::BuildOptions;
                use rsemu_dev_display::lcd::panel::PanelClass;

                pub use rsemu_dev_display::lcd::panel_display::capture::{
                    CAPTURE_NAME, install_classes, take,
                };

                /// Replace every panel class's constructor in `options`
                /// with one that keeps a handle.
                ///
                /// # Errors
                ///
                /// If something else already claimed the capture table.
                pub fn install(options: &mut BuildOptions) -> Result<()> {
                    install_classes(options, &classes())
                }

                /// The display family's panel classes, then the LTDC.
                pub fn classes() -> Vec<PanelClass> {
                    #[allow(unused_mut)]
                    let mut out = rsemu_dev_display::lcd::panel_display::capture::classes();
                    #[cfg(feature = "dev-stm32-ltdc")]
                    out.push(rsemu_dev_stm32::ltdc::LTDC_PANEL);
                    out
                }
            }
        }
    }
}
