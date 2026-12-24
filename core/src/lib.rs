//! Everything Korogrub knows about GRUB, without any window: reading and changing its files,
//! drawing its menu as GRUB does, and making themes.
pub mod defaults;
pub mod files;
pub mod intro;
pub mod menu;
pub mod script;
pub mod store;

#[cfg(feature = "art")]
pub mod design;
#[cfg(feature = "art")]
pub mod font;
#[cfg(feature = "art")]
pub mod paint;
#[cfg(feature = "art")]
pub mod system;
#[cfg(feature = "art")]
pub mod theme;
#[cfg(feature = "art")]
pub mod view;
#[cfg(feature = "art")]
pub mod vm;
