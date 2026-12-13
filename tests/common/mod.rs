//! Board catalog shared by the integration tests and benchmarks.

// Each test binary uses a different subset of the helpers.
#![allow(dead_code)]

pub(crate) mod catalog {
    use rsemu_core::machine::{Bindings, BuildOptions, Catalog, CatalogEntry, ClassTable};
    use rsemu_core::{Registry, Result};

    /// Every family an STM32 board, or a test board beside one, names.
    ///
    /// # Errors
    ///
    /// If two families claim the same class.
    fn compose() -> Result<Catalog> {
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
    pub(crate) fn registry() -> Result<Registry> {
        Ok(compose()?.registry().clone())
    }

    /// The families' bindings.
    pub(crate) fn bindings() -> Result<Bindings> {
        Ok(compose()?.bindings().clone())
    }

    /// The validator's class table.
    pub(crate) fn classes() -> ClassTable {
        composed().classes().clone()
    }

    /// Build options wired to the families' classes, bindings, shipped
    /// descriptions and snapshot migrations.
    pub(crate) fn build_options() -> Result<BuildOptions> {
        Ok(compose()?.build_options())
    }

    /// Every board the families ship.
    pub(crate) fn machines() -> Vec<&'static CatalogEntry> {
        composed().machines().to_vec()
    }

    /// One shipped board by name, with or without its `.machine` suffix.
    pub(crate) fn machine(name: &str) -> Option<&'static CatalogEntry> {
        compose().ok()?.machine(name)
    }

    /// The chip templates the families ship, as `(stem, text)`.
    pub(crate) fn templates() -> Vec<(&'static str, &'static str)> {
        composed().templates().to_vec()
    }

    /// One chip template by name, stem or file name.
    pub(crate) fn template(name: &str) -> Option<&'static str> {
        let file = name.strip_prefix("machines/").unwrap_or(name);
        let stem = file.strip_suffix(".machine").unwrap_or(file);
        templates()
            .into_iter()
            .find(|(t, _)| *t == stem || t.strip_suffix("-chip") == Some(stem))
            .map(|(_, text)| text)
    }
}

/// Capture both the display family's panels and the STM32 LCD controller.
pub(crate) fn install_panel_capture(
    options: &mut rsemu_core::machine::BuildOptions,
) -> rsemu_core::Result<()> {
    use rsemu_dev_display::lcd::panel_display::capture;

    #[allow(unused_mut)]
    let mut classes = capture::classes();
    #[cfg(feature = "dev-stm32-ltdc")]
    classes.push(rsemu_dev_stm32::ltdc::LTDC_PANEL);
    capture::install_classes(options, &classes)
}
