//! The face of the Classic design (`ashd_ui::Design::Classic`): quick settings as they were before
//! Lumen (`08ac11d`), over today's state and services.

mod awake;
mod battery;
mod bluetooth;
mod display;
pub mod identity;
mod network;
mod power;
mod sparkline;
mod themes;
mod view;
mod wifi;

pub(crate) use view::ClassicState;
