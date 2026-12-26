//! The old clipboard manager (`08ac11d`) over today's state: `view.rs` draws it, `model.rs` words it.

mod model;
mod view;

pub(crate) use model::MAX_VISIBLE;
