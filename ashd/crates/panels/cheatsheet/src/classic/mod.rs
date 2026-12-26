//! The old cheatsheet (`08ac11d`) over today's data: `view.rs` draws it, `keys.rs` words it.

pub(crate) mod keys;
mod view;

/// What only this face needs.
#[derive(Default)]
pub(crate) struct ClassicState {
    /// The binds as the old sheet groups them.
    pub sections: Vec<keys::Section>,
}
