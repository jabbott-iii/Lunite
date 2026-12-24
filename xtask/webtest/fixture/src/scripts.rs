// Written by `lunite sync` from Cargo.toml and the files under src/. Don't edit it by hand.

use lunite_package::{Module, Package};

/// The Lunite modules of this crate.
#[rustfmt::skip]
pub static PACKAGE: Package = Package::new(
    "lunite_fixture",
    env!("CARGO_PKG_VERSION"),
    &[
        Module::exported("", include_bytes!("init.lit")),
        Module::exported("shout", include_bytes!("shout.lit")),
        Module::private("words", include_bytes!("words.lit")),
    ],
    &[],
);
