//! The old launcher (`08ac11d`) over today's state: `view.rs` draws it, `rows.rs` words it. What is
//! found, its order, the commands and their output are shared with the Lumen face.

mod rows;
mod view;

pub(crate) use view::OUT_LINES;

/// What only this face needs.
#[derive(Default)]
pub(crate) struct ClassicState {
    /// Restarts the entrance on every open.
    pub open_seq: u64,
}
