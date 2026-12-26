//! The `Panel` contract: how a panel crate plugs into the shell.
//!
//! A panel is a GPUI view (`Render`) plus this trait. `ashd-shell` registers every panel
//! type once (`reg.register::<RailPanel>()`); shell-core then creates instances:
//!
//! | placement | instances | window |
//! |---|---|---|
//! | `Frame(slot)` | one per display | that display's rail / bar / scratchpad surface |
//! | `Passive` | one per display | that display's passive overlay (created while any passive panel `is_live`) |
//! | `Desk` | one per display | a Bottom-layer surface under the windows (created while any of its panels `is_live`) |
//! | `Modal(_)` | one, app-wide | the modal overlay of the focused display, only while it is the open modal |
//!
//! Requests from the CLI are offered to modal panels and to the instances on the focused
//! display, in registration order; the first `Some(response)` wins.

use std::{any::Any, fmt, rc::Rc};

use gpui::{AnyView, App, AppContext as _, Context, Entity, Render, Window};
use ashd_ipc::{Request, Response};
use ashd_ui::Design;

use crate::{DisplayInfo, ModalRank, ShellHandle, shell::Services};

/// Stable panel id (`"launcher"`, `"quick-settings"`). Also what `ashd status` reports
/// as the open modal.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, PartialOrd, Ord)]
pub struct PanelId(pub &'static str);

impl fmt::Display for PanelId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.0)
    }
}

/// Region of a frame surface. Panels in the same slot are laid out in registration order.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Slot {
    /// Left rail surface (RAIL_W, anchored top|bottom|left).
    Rail,
    /// Bottom bar, left block (status bar, as wide as its content).
    BarStart,
    /// Bottom bar, middle of the output: the dock, as wide as its content.
    BarCenter,
    /// Bottom bar, right block (recording, column map, strip | canvas, scratchpad, session).
    BarEnd,
    /// Right scratchpad surface (SCRATCH_W, anchored top|bottom|right).
    Scratchpad,
}

/// How the modal overlay presents a modal panel.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct ModalStyle {
    /// Dim everything behind (60 % `scrim_power`): launcher, session, polkit, dialogs.
    /// Popups standing over the bar (quick settings, calendar, …) use `false`. (62 %.)
    pub scrim: bool,
    /// Which part of the output takes pointer and touch input while the modal is open.
    pub input: ModalInput,
}

impl ModalStyle {
    /// Dimmed background, input on the whole output.
    pub const SCRIM: Self = Self { scrim: true, input: ModalInput::Full };
    /// No dimming, input on the whole output.
    pub const PLAIN: Self = Self { scrim: false, input: ModalInput::Full };
}

/// Where an open modal takes pointer and touch input. The keyboard is Exclusive either way.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum ModalInput {
    /// The whole output; a click outside the panel's `.occlude()`d content dismisses it.
    #[default]
    Full,
    /// Only the panel's [`hit_area`](crate::hit_area)s. Clicks and drags elsewhere reach what
    /// is below and do not dismiss it; Escape, `--close` and another modal still do.
    Hits,
}

/// How the overlay host moves a modal panel in and out (ARCHITECTURE.md "Overlay host
/// motion"). The host does it for every modal; a panel only says when the default is
/// wrong, by setting [`Panel::MOTION`].
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum PanelMotion {
    /// Every popup and dialog, with or without a scrim: 180 ms on `EASE_MOVE`, up by 8 px with a
    /// fade; it leaves by fading, 120 ms. The scrim only fades.
    #[default]
    Auto,
    /// Fade only, never travel: a panel that is not a popup (the search field over the
    /// overview, the canvas map).
    Fade,
    /// Appears and disappears at once: panels that are a *picture of the screen* (the
    /// screenshot overlay must be gone before the capture).
    Instant,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Placement {
    Frame(Slot),
    Passive,
    /// One per display on a surface of its own *under the windows and every other surface of the
    /// shell* (layer Bottom, no keyboard): the question on an empty workspace. Otherwise like
    /// [`Self::Passive`]: it exists while a panel of it `is_live`, takes the pointer only in its
    /// `hit_area`s and is as large as the output.
    Desk,
    Modal(ModalStyle),
}

/// Where a popup should attach, in output-local logical px (e.g. the bounds of the bar
/// button that opened it, converted with `DisplayInfo::bar_to_output`). Modal panels read
/// it via `ShellHandle::modal_anchor`.
pub type ModalAnchor = gpui::Bounds<gpui::Pixels>;

/// What a panel gets at construction. Cheap to clone; keep it in your struct.
#[derive(Clone)]
pub struct PanelContext {
    /// Shell-level operations (open/close modals, spawn apps, niri actions …).
    pub shell: ShellHandle,
    /// Service states (entities, observe them) and handles (send commands).
    pub services: Services,
    /// niri state (observe it) — also reachable as `services.niri`.
    pub niri: Entity<ashd_niri::NiriState>,
    pub niri_handle: ashd_niri::NiriHandle,
    /// The display this instance lives on. `None` for modal panels (they move to the
    /// focused display; use `shell.modal_display(cx)`).
    pub display: Option<DisplayInfo>,
}

pub trait Panel: Render + Sized + 'static {
    const ID: PanelId;
    const PLACEMENT: Placement;

    /// Modal popups: named anchors (`crate::anchors::names`) this panel grows from when it
    /// is opened without an explicit anchor (keybind, `ashd …`); the first one a frame
    /// panel published on the target display wins. Panels keep honouring an explicit anchor.
    const ANCHORS: &'static [&'static str] = &[];

    /// Modal panels: how the overlay host moves the panel in and out. The default fits
    /// every popup and dialog; see [`PanelMotion`].
    const MOTION: PanelMotion = PanelMotion::Auto;

    /// Modal panels that open by themselves: which of them stays on screen when two want to,
    /// see [`ModalRank`].
    const RANK: ModalRank = ModalRank::Popup;

    /// The designs this panel exists in. One that exists in a single design is built when that
    /// design comes on and dropped when it goes, so that it observes nothing in the other: it
    /// must keep nothing worth saving. Two panels may share an [`ID`](Self::ID) when no design
    /// has both.
    const DESIGNS: &'static [Design] = &Design::ALL;

    /// Modal panels: how the overlay shows this one in the Classic design, where that differs
    /// from [`PLACEMENT`](Self::PLACEMENT).
    const CLASSIC_STYLE: Option<ModalStyle> = None;

    /// Modal panels: stays open when the design changes, in the design it was opened in (the
    /// panels a theme is picked in, theme switcher and quick settings, which would otherwise go or
    /// turn into the other picker under the pointer).
    /// [`on_design`](Self::on_design) comes when it has closed. Its listeners ask
    /// [`ShellHandle::face`] which design they are in.
    const KEEPS_DESIGN: bool = false;

    /// Build the panel. No `Window` here: modal panels are created at startup before any
    /// overlay window exists. Subscribe to what you render:
    /// `cx.observe(&ctx.services.sysinfo.state, |_, _, cx| cx.notify()).detach();`
    fn new(ctx: PanelContext, cx: &mut Context<Self>) -> Self;

    /// Claim an IPC request. Return `None` to let the next panel see it.
    fn on_request(&mut self, _request: &Request, _cx: &mut Context<Self>) -> Option<Response> {
        None
    }

    /// Passive panels: whether anything is on screen right now. The passive overlay of a
    /// display exists only while at least one of its passive panels is live; call
    /// `ctx.shell.refresh_overlays(cx)` after a change that flips this.
    fn is_live(&self, _cx: &App) -> bool {
        false
    }

    /// Modal panels: the modal overlay just started showing this panel. Focus your
    /// `TextInput` here.
    fn on_open(&mut self, _window: &mut Window, _cx: &mut Context<Self>) {}

    /// Modal panels with a [`RANK`](Self::RANK): this one waited for another modal to close; is
    /// there still something to show? Default: yes.
    fn still_wanted(&self, _cx: &App) -> bool {
        true
    }

    /// The shell is in another design now: put page, scroll and hover back to where the new face
    /// starts. What the user has typed, picked or started stays. `window`: the surface the panel
    /// is drawn in, if it has one now (to move the keyboard focus). Not called for a panel that
    /// was built for the new design. A request or an alarm that stays open gets `on_open` after
    /// it; an ordinary popup has been closed (`on_close`) before it.
    fn on_design(&mut self, _design: Design, _window: Option<&mut Window>, _cx: &mut Context<Self>) {}

    /// Modal panels: Escape was pressed and nothing in the panel took it. Return `true` when it
    /// was used up here (one page back, a menu closed): the modal stays open. Default: the
    /// host closes the panel. A focused `TextInput` still gets the key first and reports
    /// `TextInputEvent::Cancel`.
    fn on_escape(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> bool {
        false
    }

    /// Modal panels: dismissed (outside click, Escape, `ashd … --close`, another modal
    /// opened, `Request::Dismiss`). Reset transient state here.
    ///
    /// The surface fades out first (≤ 100 ms) and stays drawn from the panel's state as it
    /// was, so this runs when that exit is over, not at the moment of dismissal (at once
    /// for [`PanelMotion::Instant`]). If the same panel is opened again while it leaves,
    /// the exit is reversed and neither `on_close` nor a second construction happens:
    /// only `on_open` runs again.
    ///
    /// Not called when a panel with a [`RANK`](Self::RANK) is only set aside for a higher one:
    /// it opens again (`on_open`) with the state it had.
    fn on_close(&mut self, _cx: &mut Context<Self>) {}
}

// ── type-erased registry ──────────────────────────────────────────────────────

/// A live panel instance, type-erased.
#[derive(Clone)]
pub struct PanelInstance {
    pub id: PanelId,
    pub placement: Placement,
    /// [`Panel::ANCHORS`].
    pub anchors: &'static [&'static str],
    /// [`Panel::MOTION`].
    pub motion: PanelMotion,
    /// [`Panel::RANK`].
    pub rank: ModalRank,
    /// [`Panel::DESIGNS`].
    pub designs: &'static [Design],
    /// [`Panel::KEEPS_DESIGN`].
    pub keeps_design: bool,
    pub(crate) classic_style: Option<ModalStyle>,
    pub view: AnyView,
    pub(crate) vtable: Rc<dyn PanelVTable>,
    pub(crate) entity: Rc<dyn Any>,
}

pub(crate) trait PanelVTable {
    fn on_request(&self, entity: &dyn Any, req: &Request, cx: &mut App) -> Option<Response>;
    fn is_live(&self, entity: &dyn Any, cx: &App) -> bool;
    fn still_wanted(&self, entity: &dyn Any, cx: &App) -> bool;
    fn on_open(&self, entity: &dyn Any, window: &mut Window, cx: &mut App);
    fn on_escape(&self, entity: &dyn Any, window: &mut Window, cx: &mut App) -> bool;
    fn on_close(&self, entity: &dyn Any, cx: &mut App);
    fn on_design(&self, entity: &dyn Any, design: Design, window: Option<&mut Window>, cx: &mut App);
}

struct VTable<P>(std::marker::PhantomData<P>);

impl<P: Panel> PanelVTable for VTable<P> {
    fn on_request(&self, entity: &dyn Any, req: &Request, cx: &mut App) -> Option<Response> {
        let e = entity.downcast_ref::<Entity<P>>()?;
        e.update(cx, |p, cx| p.on_request(req, cx))
    }
    fn is_live(&self, entity: &dyn Any, cx: &App) -> bool {
        entity.downcast_ref::<Entity<P>>().is_some_and(|e| e.read(cx).is_live(cx))
    }
    fn still_wanted(&self, entity: &dyn Any, cx: &App) -> bool {
        entity.downcast_ref::<Entity<P>>().is_some_and(|e| e.read(cx).still_wanted(cx))
    }
    fn on_open(&self, entity: &dyn Any, window: &mut Window, cx: &mut App) {
        if let Some(e) = entity.downcast_ref::<Entity<P>>() {
            e.update(cx, |p, cx| p.on_open(window, cx));
        }
    }
    fn on_escape(&self, entity: &dyn Any, window: &mut Window, cx: &mut App) -> bool {
        entity.downcast_ref::<Entity<P>>().is_some_and(|e| e.update(cx, |p, cx| p.on_escape(window, cx)))
    }
    fn on_close(&self, entity: &dyn Any, cx: &mut App) {
        if let Some(e) = entity.downcast_ref::<Entity<P>>() {
            e.update(cx, |p, cx| p.on_close(cx));
        }
    }
    fn on_design(&self, entity: &dyn Any, design: Design, window: Option<&mut Window>, cx: &mut App) {
        if let Some(e) = entity.downcast_ref::<Entity<P>>() {
            e.update(cx, |p, cx| p.on_design(design, window, cx));
        }
    }
}

impl PanelInstance {
    /// It stays open when the shell goes over to another design (`overlay::design_closes`).
    pub(crate) fn survives_design(&self) -> bool {
        self.keeps_design || self.rank != ModalRank::Popup
    }
    pub fn on_request(&self, req: &Request, cx: &mut App) -> Option<Response> {
        self.vtable.on_request(self.entity.as_ref(), req, cx)
    }
    pub fn is_live(&self, cx: &App) -> bool {
        self.vtable.is_live(self.entity.as_ref(), cx)
    }
    pub fn still_wanted(&self, cx: &App) -> bool {
        self.vtable.still_wanted(self.entity.as_ref(), cx)
    }
    pub fn on_open(&self, window: &mut Window, cx: &mut App) {
        self.vtable.on_open(self.entity.as_ref(), window, cx)
    }
    pub fn on_escape(&self, window: &mut Window, cx: &mut App) -> bool {
        self.vtable.on_escape(self.entity.as_ref(), window, cx)
    }
    pub fn on_close(&self, cx: &mut App) {
        self.vtable.on_close(self.entity.as_ref(), cx)
    }
    pub fn on_design(&self, design: Design, window: Option<&mut Window>, cx: &mut App) {
        self.vtable.on_design(self.entity.as_ref(), design, window, cx)
    }
    /// The same panel object, not only the same kind.
    pub(crate) fn same(&self, other: &PanelInstance) -> bool {
        self.view.entity_id() == other.view.entity_id()
    }
    /// How the overlay shows this modal panel in `design`.
    pub fn style(&self, design: Design) -> ModalStyle {
        match (self.placement, design, self.classic_style) {
            (_, Design::Classic, Some(style)) | (Placement::Modal(style), _, _) => style,
            _ => ModalStyle::default(),
        }
    }
    /// The concrete entity, if this instance is a `P`.
    pub fn downcast<P: Panel>(&self) -> Option<Entity<P>> {
        self.entity.downcast_ref::<Entity<P>>().cloned()
    }
}

type Factory = Rc<dyn Fn(PanelContext, &mut App) -> PanelInstance>;

/// Filled by `ashd-shell`'s `main` (the only place that knows every panel crate).
#[derive(Clone, Default)]
pub struct PanelRegistry {
    pub(crate) entries: Vec<Entry>,
}

#[derive(Clone)]
pub(crate) struct Entry {
    id: PanelId,
    placement: Placement,
    designs: &'static [Design],
    factory: Factory,
}

impl Entry {
    /// `instance` was built from this entry.
    fn made(&self, instance: &PanelInstance) -> bool {
        instance.id == self.id && instance.designs == self.designs
    }
}

impl PanelRegistry {
    pub fn register<P: Panel>(&mut self) -> &mut Self {
        assert!(
            !self.entries.iter().any(|e| e.id == P::ID && e.designs.iter().any(|d| P::DESIGNS.contains(d))),
            "panel id `{}` registered twice in one design",
            P::ID
        );
        let factory: Factory = Rc::new(|ctx, cx: &mut App| {
            let entity: Entity<P> = cx.new(|cx| P::new(ctx, cx));
            PanelInstance {
                id: P::ID,
                placement: P::PLACEMENT,
                anchors: P::ANCHORS,
                motion: P::MOTION,
                rank: P::RANK,
                designs: P::DESIGNS,
                keeps_design: P::KEEPS_DESIGN,
                classic_style: P::CLASSIC_STYLE,
                view: entity.clone().into(),
                vtable: Rc::new(VTable::<P>(std::marker::PhantomData)),
                entity: Rc::new(entity),
            }
        });
        self.entries.push(Entry { id: P::ID, placement: P::PLACEMENT, designs: P::DESIGNS, factory });
        self
    }

    /// Every registered panel; an id stands here twice when each design has a panel of its own.
    pub fn ids(&self) -> impl Iterator<Item = (PanelId, Placement, &'static [Design])> + '_ {
        self.entries.iter().map(|e| (e.id, e.placement, e.designs))
    }

    /// The panels of `design` whose placement passes `filter`, in registration order. An instance
    /// in `have` is kept; the others are built. What is left in `have` is not of this design.
    pub(crate) fn build(
        &self,
        design: Design,
        filter: impl Fn(Placement) -> bool,
        have: &mut Vec<PanelInstance>,
        ctx: &PanelContext,
        cx: &mut App,
    ) -> Vec<PanelInstance> {
        self.entries
            .iter()
            .filter(|e| filter(e.placement) && e.designs.contains(&design))
            .map(|e| match have.iter().position(|p| e.made(p)) {
                Some(ix) => have.remove(ix),
                None => (e.factory)(ctx.clone(), cx),
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use gpui::{IntoElement, div};

    use super::*;

    macro_rules! panel {
        ($name:ident, $id:literal, $designs:expr) => {
            struct $name;
            impl Render for $name {
                fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
                    div()
                }
            }
            impl Panel for $name {
                const ID: PanelId = PanelId($id);
                const PLACEMENT: Placement = Placement::Modal(ModalStyle::SCRIM);
                const DESIGNS: &'static [Design] = $designs;
                fn new(_: PanelContext, _: &mut Context<Self>) -> Self {
                    Self
                }
            }
        };
    }
    panel!(Old, "board", &[Design::Classic]);
    panel!(New, "board", &[Design::Lumen]);
    panel!(Both, "board", &Design::ALL);

    #[test]
    fn each_design_may_have_a_panel_of_its_own_under_one_id() {
        let mut reg = PanelRegistry::default();
        reg.register::<Old>().register::<New>();
        let of = |d: Design| reg.ids().filter(|(_, _, ds)| ds.contains(&d)).count();
        assert_eq!((of(Design::Classic), of(Design::Lumen)), (1, 1));
    }

    #[test]
    #[should_panic(expected = "registered twice in one design")]
    fn one_design_has_one_panel_of_an_id() {
        PanelRegistry::default().register::<New>().register::<Both>();
    }
}
