//! The face of the Classic design (`ashd_ui::Design::Classic`, the theme `ash`): the dock as it was
//! before Lumen (`08ac11d`), over today's state, pins, cycle and window pictures.

mod dock;
mod menu;
mod model;
mod preview;
mod tooltip;

pub(crate) use dock::ClassicState;
pub(crate) use preview::{PICTURE, scroll_to};
