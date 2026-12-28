pub mod error;
pub mod handle;
pub mod importers;
pub mod model;
pub mod process;
pub mod providers;
pub mod quota;
pub mod resets;
pub mod rex;
pub mod store;
pub mod usage;
pub mod vault;

uniffi::setup_scaffolding!();

#[uniffi::export]
pub fn core_version() -> String {
    env!("CARGO_PKG_VERSION").to_owned()
}
