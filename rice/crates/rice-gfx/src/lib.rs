//! Non-GPUI rendering for surfaces GPUI cannot create: the ext-session-lock surfaces of
//! `rice-lock` and the greeter. smithay-client-toolkit owns the Wayland objects; this
//! crate turns a `wl_surface` into a wgpu surface and draws a vello scene (text via
//! parley) into it. wgpu is the same build gpui uses (one wgpu in Cargo.lock).
//!
//! Owner: lock. M0: the intended API with failing bodies; nothing renders yet.

use std::{ffi::c_void, ptr::NonNull, time::Instant};

pub use {parley, vello, wgpu};

/// Shared GPU state (one per process).
pub struct Gfx {
    pub instance: wgpu::Instance,
    pub adapter: wgpu::Adapter,
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
    pub renderer: vello::Renderer,
}

impl Gfx {
    /// Pick an adapter compatible with Wayland surfaces and create the vello renderer.
    pub fn new() -> anyhow::Result<Self> {
        anyhow::bail!("rice-gfx: Gfx::new is not implemented yet (owner: lock)")
    }

    /// Draw `draw` into `target` and present.
    pub fn render(&mut self, target: &mut SurfaceTarget, text: &mut Text, draw: &mut dyn Draw) -> anyhow::Result<()> {
        let _ = (target, text, draw);
        anyhow::bail!("rice-gfx: render is not implemented yet (owner: lock)")
    }
}

/// A wgpu surface for one `wl_surface` (one per output while locked).
pub struct SurfaceTarget {
    pub surface: wgpu::Surface<'static>,
    pub config: wgpu::SurfaceConfiguration,
    /// Output scale factor (logical → physical).
    pub scale: f64,
}

impl SurfaceTarget {
    /// # Safety
    /// `display` / `surface` must be valid `wl_display*` / `wl_surface*` pointers that
    /// outlive the returned target.
    pub unsafe fn from_wayland(
        gfx: &Gfx,
        display: NonNull<c_void>,
        surface: NonNull<c_void>,
        width: u32,
        height: u32,
        scale: f64,
    ) -> anyhow::Result<Self> {
        let _ = (gfx, display, surface, width, height, scale);
        anyhow::bail!("rice-gfx: SurfaceTarget::from_wayland is not implemented yet (owner: lock)")
    }

    /// Reconfigure after a `configure` with a new logical size or scale.
    pub fn resize(&mut self, gfx: &Gfx, width: u32, height: u32, scale: f64) {
        let _ = (gfx, width, height, scale);
    }
}

/// Text shaping state (parley), reused across frames.
#[derive(Default)]
pub struct Text {
    pub fonts: parley::FontContext,
    pub layouts: parley::LayoutContext,
}

/// Something that draws a frame. `size` is logical px.
pub trait Draw {
    fn draw(&mut self, scene: &mut vello::Scene, text: &mut Text, size: (f64, f64), scale: f64, now: Instant);
    /// Keep rendering frames (animations running).
    fn animating(&self) -> bool {
        false
    }
}

/// rice token colour → vello colour.
pub fn color(c: rice_tokens::Rgba) -> vello::peniko::Color {
    vello::peniko::Color::from_rgba8(c.r, c.g, c.b, c.a)
}
