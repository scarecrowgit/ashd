//! Stroke icons (24 grid, 1.6 stroke) from `ashd/assets/icons/*.svg`
//! (fm's set + the glyphs of docs/design/pages/sys-07-icons.html, and the app glyphs of the
//! dock: `App*`, mapped to app ids by `ashd_shell_core::apps::dock_glyph`, drawn as the Lumen
//! boards draw them).
//! Tinted with the element's text colour: `icon(Icon::Wifi, 16.).text_color(t.fg)`.
//!
//! Drawn by [`IconElement`]: the glyph is grid-fitted to the device pixel size it is painted
//! at (`hint.rs`: strokes centred on whole pixels, filled edges on pixel edges, at least one
//! device pixel wide), cached per (icon, device size), and handed to GPUI's monochrome
//! sprite path (`Window::paint_svg`) on a device-pixel-aligned box. The mask is tinted at
//! draw time, so theme switches never re-rasterise; a new scale factor is a new device size.
//!
//! Glyphs that stand next to text (the bar's status row, tiles, the lock screen) are drawn
//! with their ink centred on the grid's middle row (y = 12): the bar centres the boxes on the
//! text, so an off-centre drawing shows as a glyph sitting high or low. The Wi-Fi set
//! (`wifi`, `wifi_0`, `wifi_1`, `wifi_off`) once had its ink at y ≈ 8.8–20.8 (centre 14.8,
//! 1.6 px low at 14 px) and was moved up by 3 units to 5.8–17.8.
//!
//! Adding an icon (additive edit, list it in your report): drop `name.svg` into
//! `ashd/assets/icons/` (stroke `#000`, it is recoloured; square ends, sharp joins, no rounded
//! corners) and add a line below. `icons/level-0/` and `level-1/` hold the rounder drawings of the
//! other two levels (`metrics::strict`); an icon without a file there is the same at all of them.
//!
//! The Classic design draws `ashd/assets/icons/classic/<name>.svg`, the whole set as it was
//! before Lumen (commit `08ac11d`) and round drawings of what came later: put a file of a new icon
//! there too. So a drawing in `assets/icons/` changes Lumen alone.

use std::{
    collections::HashMap,
    path::Path,
    sync::{Arc, LazyLock, Mutex},
};

use gpui::{
    AnyElement, App, Animation, AnimationExt as _, Bounds, Element, ElementId, GlobalElementId, Hitbox,
    InspectorElementId, InteractiveElement, Interactivity, IntoElement, LayoutId, Pixels, Radians, SharedString,
    StyleRefinement, Styled, StyledImage as _, TransformationMatrix, Window, percentage, point, px, size,
};

use ashd_tokens::metrics::strict;

use crate::theme::{Design, theme};

macro_rules! icons {
    ($($variant:ident => $file:literal),* $(,)?) => {
        #[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
        pub enum Icon { $($variant),* }
        impl Icon {
            pub const ALL: &'static [Icon] = &[$(Icon::$variant),*];
            /// Asset path (`icons/<file>.svg`).
            pub fn path(self) -> &'static str {
                match self { $(Icon::$variant => concat!("icons/", $file, ".svg")),* }
            }
            /// Where the Classic design keeps its own drawing of it, if it has one.
            fn classic_path(self) -> &'static str {
                match self { $(Icon::$variant => concat!("icons/classic/", $file, ".svg")),* }
            }
            /// Its drawing in Lumen at a level of `metrics::strict`. The owner's app marks have one
            /// file for all of them.
            fn level_path(self, level: usize) -> &'static str {
                let path = match (level, self) {
                    $((0, Icon::$variant) => concat!("icons/level-0/", $file, ".svg"),
                      (1, Icon::$variant) => concat!("icons/level-1/", $file, ".svg"),)*
                    _ => return self.path(),
                };
                if crate::Assets::get(path).is_some() { path } else { self.path() }
            }
        }
    };
}

icons! {
    // fm set
    File => "file", Folder => "folder", Sliders => "sliders", Image => "image", Code => "code",
    Pin => "pin", Grid => "grid", Clipboard => "clipboard", Trash => "trash",
    ChevronRight => "chevron_right", ChevronLeft => "chevron_left", ChevronDown => "chevron_down",
    ChevronUp => "chevron_up", Search => "search", Minus => "minus", Plus => "plus", List => "list",
    Pause => "pause", Play => "play", Music => "music", Eject => "eject", Eye => "eye",
    Fullscreen => "fullscreen", Close => "close", Globe => "globe", Terminal => "terminal",
    Home => "home", Disk => "disk", Archive => "archive", Link => "link", Download => "download",
    Tag => "tag", Copy => "copy", Move => "move", Pencil => "pencil", Info => "info",
    Check => "check", Video => "video", Refresh => "refresh", GitBranch => "git_branch",
    Lock => "lock",
    // design set (sys-07)
    Activity => "act", Battery => "bat", Calc => "calc", Canvas => "canvas", Chat => "chat",
    Clip => "clip", Columns => "cols", Fit => "fit", Left => "left", Note => "note",
    Right => "right", SkipBack => "skipb", SkipForward => "skipf", Swatch => "swatch",
    Term => "term", Text => "text", Volume => "vol", Wifi => "wifi",
    // kit set: session
    Unlock => "unlock", Power => "power", Reboot => "reboot", Logout => "logout", Moon => "moon",
    // connectivity
    Bluetooth => "bluetooth", BluetoothOff => "bluetooth_off", Ethernet => "ethernet",
    EthernetOff => "ethernet_off", Shield => "shield", ShieldCheck => "shield_check",
    GlobeOff => "globe_off", Wifi0 => "wifi_0", Wifi1 => "wifi_1", WifiOff => "wifi_off",
    Airplane => "airplane",
    // notifications / audio
    Bell => "bell", BellOff => "bell_off", Mic => "mic", MicOff => "mic_off", Volume0 => "vol_0",
    Volume1 => "vol_1", VolumeMute => "vol_mute", Headphones => "headphones",
    // Bluetooth devices and the charging bolt of the device battery glyph
    Earbuds => "earbuds", Mouse => "mouse", Gamepad => "gamepad", Phone => "phone", Bolt => "bolt",
    // hardware / system
    Sun => "sun", Keyboard => "keyboard", User => "user", Cpu => "cpu", Memory => "memory",
    Monitor => "monitor", Camera => "camera", Record => "record", Crop => "crop",
    Calendar => "calendar", Clock => "clock", Settings => "settings", App => "app",
    Window => "window",
    // battery
    Battery0 => "battery_0", Battery25 => "battery_25", Battery50 => "battery_50",
    Battery75 => "battery_75", Battery100 => "battery_100", BatteryCharging => "battery_charging",
    // generic
    EyeOff => "eye_off", Upload => "upload", AlertTriangle => "alert_triangle",
    AlertCircle => "alert_circle", CheckCircle => "check_circle", Help => "help", Dots => "dots",
    ArrowUp => "arrow_up", ArrowDown => "arrow_down", ArrowLeft => "arrow_left",
    ArrowRight => "arrow_right", External => "external", Spinner => "spinner", Star => "star", CheckBold => "check_bold",
    // quick settings (theme row)
    Contrast => "contrast",
    // Lumen: the overview's prism (rail), the scratchpad (bar), media modes
    Prism => "prism", Scratchpad => "scratchpad", Shuffle => "shuffle", Repeat => "repeat",
    // "stay awake": a cup that steams; with a lid on it, for the laptop's lid
    Awake => "awake", AwakeLid => "awake_lid",
    // app glyphs as the Lumen boards draw them (Bar.dc.html): line glyphs for the apps the mock
    // has, in the dock, the launcher and the notifications; every other app keeps its own icon
    AppKitty => "app_kitty", AppZen => "app_zen", AppObsidian => "app_obsidian", AppMail => "app_mail",
    AppDiscord => "app_discord", AppSpotify => "app_spotify", AppClaude => "app_claude",
    AppAyugram => "app_ayugram", AppPlayer => "app_player", AppTaskMonitor => "app_task_monitor",
}

impl Icon {
    /// The file drawn in `design`. Classic has a set of its own in `icons/classic/`: the drawings
    /// from before Lumen, and of the few icons that came with it the round ones (level 0).
    pub fn path_in(self, design: Design) -> &'static str {
        match design {
            Design::Classic if crate::Assets::get(self.classic_path()).is_some() => self.classic_path(),
            _ => self.level_path(strict::level()),
        }
    }

    /// The plain circle of a copied colour and of the theme row (same as [`Icon::Swatch`]).
    pub const CIRCLE: Icon = Icon::Swatch;
    /// The strip and the canvas in the bar's mode switch.
    pub const MODE_STRIP: Icon = Icon::Columns;
    pub const MODE_CANVAS: Icon = Icon::Canvas;
    /// `x` — the close glyph (same as [`Icon::Close`]).
    pub const X: Icon = Icon::Close;
    /// Speaker with two waves (full volume; same as [`Icon::Volume`]).
    pub const VOLUME_2: Icon = Icon::Volume;
    /// Wifi with all arcs (same as [`Icon::Wifi`]).
    pub const WIFI_FULL: Icon = Icon::Wifi;

    /// Battery glyph for a charge `fraction` (0..=1), or the charging bolt.
    pub fn battery(fraction: f32, charging: bool) -> Icon {
        if charging {
            return Icon::BatteryCharging;
        }
        match fraction {
            f if f < 0.125 => Icon::Battery0,
            f if f < 0.375 => Icon::Battery25,
            f if f < 0.625 => Icon::Battery50,
            f if f < 0.875 => Icon::Battery75,
            _ => Icon::Battery100,
        }
    }

    /// Speaker glyph for a volume `fraction` (0..=1, above 1 counts as full) or muted.
    pub fn volume(fraction: f32, muted: bool) -> Icon {
        match fraction {
            _ if muted => Icon::VolumeMute,
            f if f <= 0.0 => Icon::Volume0,
            f if f < 0.5 => Icon::Volume1,
            _ => Icon::Volume,
        }
    }

    /// The speaker as `(all of it, what is lit)` for [`level_glyph`]: its waves are out from the outer
    /// one inwards, under 50 % and at 0. Muted has a mark of its own.
    pub fn volume_level(fraction: f32, muted: bool) -> (Icon, Icon) {
        let lit = Icon::volume(fraction, muted);
        (if muted { lit } else { Icon::Volume }, lit)
    }

    /// Wifi glyph for a signal `strength` (0..=1); `None` = radio off / disconnected.
    pub fn wifi(strength: Option<f32>) -> Icon {
        match strength {
            None => Icon::WifiOff,
            Some(s) if s < 0.25 => Icon::Wifi0,
            Some(s) if s < 0.6 => Icon::Wifi1,
            Some(_) => Icon::Wifi,
        }
    }
}

/// An icon element of `size` px. Colour it with `.text_color(..)`; it does not inherit.
#[track_caller]
pub fn icon(icon: Icon, size: f32) -> IconElement {
    IconElement { icon, interactivity: Interactivity::new(), rotation: None }.size(px(size)).flex_none()
}

/// Opacity of the part of a [`level_glyph`] that is above the present level.
pub const LEVEL_OUT: f32 = 0.28;

/// A glyph `size` px large, centred on a box of `room` px, of which `lit` is on. The rest of `full` is
/// there at 28 %, as the mock draws the signal in the list of networks: a low value does not make a
/// small glyph.
pub fn level_glyph((full, lit): (Icon, Icon), size: f32, room: f32, color: gpui::Hsla) -> gpui::Div {
    use gpui::{ParentElement as _, prelude::FluentBuilder as _};
    let out = px((room - size) / 2.0);
    let at = |ic: Icon| gpui::div().absolute().top(out).left(out).child(icon(ic, size).text_color(color));
    gpui::div().relative().flex_none().size(px(room)).when(lit != full, |d| d.child(at(full).opacity(LEVEL_OUT))).child(at(lit))
}

/// A spinning [`Icon::Spinner`] (one turn per second, linear). Under reduced motion it
/// stays still. `id` must be unique among siblings.
pub fn spinner(id: impl Into<gpui::ElementId>, size: f32, color: gpui::Hsla) -> impl IntoElement {
    icon(Icon::Spinner, size).text_color(color).with_animation(
        id,
        Animation::new(std::time::Duration::from_millis(900)).repeat(),
        |el, t| el.with_rotation(percentage(t)),
    )
}

/// A stroke glyph drawn grid-fitted to the device pixels it lands on (see the module docs).
/// Built by [`icon`]; styled like any element (`text_color` is the tint).
pub struct IconElement {
    icon: Icon,
    interactivity: Interactivity,
    rotation: Option<Radians>,
}

impl IconElement {
    /// Rotate the drawing about its centre (layout and hit box are unchanged).
    pub fn with_rotation(mut self, angle: impl Into<Radians>) -> Self {
        self.rotation = Some(angle.into());
        self
    }
}

/// `(atlas key, hinted SVG)` of `icon` in `design` for an `n`×`n` device pixel box, built once.
fn hinted(icon: Icon, design: Design, n: u32) -> Option<(SharedString, Arc<[u8]>)> {
    type Cache = HashMap<(Icon, Design, u32), Option<(SharedString, Arc<[u8]>)>>;
    static CACHE: LazyLock<Mutex<Cache>> = LazyLock::new(Default::default);
    let mut cache = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    cache
        .entry((icon, design, n))
        .or_insert_with(|| {
            let path = icon.path_in(design);
            let src = crate::Assets::get(path)?.data;
            let src = std::str::from_utf8(&src).ok()?;
            // a glyph outside the hinter's subset is drawn as it is, scaled
            let svg = crate::hint::hint(src, n).unwrap_or_else(|| src.to_string());
            Some((SharedString::from(format!("{path}#{n}")), Arc::from(svg.into_bytes())))
        })
        .clone()
}

/// GPUI's device-pixel rounding (`round_half_toward_zero`), so the box we fit to is the one
/// `paint_svg` rasterises.
fn device_round(v: f32) -> f32 {
    (v.abs() - 0.5).ceil().copysign(v)
}

impl Element for IconElement {
    type RequestLayoutState = ();
    type PrepaintState = Option<Hitbox>;

    fn id(&self) -> Option<ElementId> {
        self.interactivity.element_id.clone()
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        self.interactivity.source_location()
    }

    fn request_layout(
        &mut self,
        global_id: Option<&GlobalElementId>,
        inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let layout_id = self.interactivity.request_layout(global_id, inspector_id, window, cx, |style, window, cx| {
            window.request_layout(style, None, cx)
        });
        (layout_id, ())
    }

    fn prepaint(
        &mut self,
        global_id: Option<&GlobalElementId>,
        inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<Hitbox> {
        self.interactivity.prepaint(global_id, inspector_id, bounds, bounds.size, window, cx, |_, _, hitbox, _, _| hitbox)
    }

    fn paint(
        &mut self,
        global_id: Option<&GlobalElementId>,
        inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        hitbox: &mut Option<Hitbox>,
        window: &mut Window,
        cx: &mut App,
    ) {
        let (glyph, rotation) = (self.icon, self.rotation);
        self.interactivity.paint(global_id, inspector_id, bounds, hitbox.as_ref(), window, cx, |style, window, cx| {
            // its own colour, else the text colour around it
            let color = style.text.color.unwrap_or_else(|| window.text_style().color);
            // the square device-pixel box the glyph is fitted to, centred in the layout box
            let sf = window.scale_factor();
            let (l, r) = (device_round(f32::from(bounds.left()) * sf), device_round(f32::from(bounds.right()) * sf));
            let (t, b) = (device_round(f32::from(bounds.top()) * sf), device_round(f32::from(bounds.bottom()) * sf));
            let n = (r - l).min(b - t);
            if n < 1.0 {
                return;
            }
            let x = l + ((r - l - n) / 2.0).floor();
            let y = t + ((b - t - n) / 2.0).floor();
            let Some((key, data)) = hinted(glyph, crate::design(cx), n as u32) else { return };
            let device = Bounds::new(point(px(x / sf), px(y / sf)), size(px(n / sf), px(n / sf)));
            let transformation = rotation
                .map(|angle| {
                    let c = device.center().scale(sf);
                    TransformationMatrix::unit().translate(c).rotate(angle).translate(point(-c.x, -c.y))
                })
                .unwrap_or_default();
            let _ = window.paint_svg(device, key, Some(&data), transformation, color, cx);
        })
    }
}

impl Styled for IconElement {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.interactivity.base_style
    }
}

impl InteractiveElement for IconElement {
    fn interactivity(&mut self) -> &mut Interactivity {
        &mut self.interactivity
    }
}

/// An application icon from a file (PNG, SVG, … — e.g. a path out of the freedesktop icon
/// theme) at `size` px, aspect preserved, rasterised for the device pixels it is drawn at
/// ([`crate::theme_icon`]). `None`, an unreadable file or a decode error falls back to the
/// generic [`Icon::App`] glyph in `fg-muted`.
pub fn app_icon(path: Option<&Path>, size: f32, cx: &App) -> AnyElement {
    let color = theme(cx).fg_muted;
    let fallback = move || icon(Icon::App, size).text_color(color).into_any_element();
    match path {
        Some(path) => crate::theme_icon(path, size).with_fallback(fallback).into_any_element(),
        None => fallback(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The owner's own app marks: one file, never touched by a level.
    const OWN_MARKS: [&str; 6] = ["app_ayugram", "app_zen", "app_obsidian", "app_spotify", "app_claude", "app_discord"];

    #[test]
    fn the_speaker_keeps_its_size() {
        // Bar.png draws both waves at 62
        let lit = [1.5, 0.62, 0.5, 0.49, 0.05, 0.].map(|v| Icon::volume_level(v, false).1);
        assert_eq!(lit, [Icon::Volume, Icon::Volume, Icon::Volume, Icon::Volume1, Icon::Volume1, Icon::Volume0]);
        // all of the speaker is there at every volume; muted is its own mark
        assert!((0..=150).all(|v| Icon::volume_level(v as f32 / 100., false).0 == Icon::Volume));
        assert_eq!(Icon::volume_level(0.62, true), (Icon::VolumeMute, Icon::VolumeMute));
    }

    #[test]
    fn every_icon_has_an_asset() {
        for ic in Icon::ALL {
            assert!(crate::Assets::get(ic.path()).is_some(), "missing asset for {ic:?}: {}", ic.path());
        }
    }

    #[test]
    fn classic_keeps_its_own_drawings() {
        assert_eq!(Icon::BellOff.path_in(Design::Classic), "icons/classic/bell_off.svg");
        // none falls back on a drawing of Lumen's, which follows the level
        for i in Icon::ALL {
            assert_eq!(i.path_in(Design::Classic), i.classic_path());
        }
    }

    #[test]
    fn a_level_has_its_own_drawings() {
        assert_eq!([0, 1, 2].map(|l| Icon::Bell.level_path(l)), ["icons/level-0/bell.svg", "icons/level-1/bell.svg", "icons/bell.svg"]);
        // the owner's marks are never redrawn
        for level in [0, 1] {
            let same: Vec<_> = Icon::ALL.iter().filter(|i| i.level_path(level) == i.path()).map(|i| i.path()).collect();
            assert_eq!(same.len(), OWN_MARKS.len(), "{same:?}");
            assert!(same.iter().all(|p| OWN_MARKS.iter().any(|m| p.ends_with(&format!("/{m}.svg")))), "{same:?}");
        }
    }

    #[test]
    fn no_orphan_or_malformed_assets() {
        let used: std::collections::HashSet<_> = Icon::ALL.iter().map(|i| i.path()).collect();
        let mut seen = 0;
        for path in crate::Assets::iter().filter(|p| p.starts_with("icons/")) {
            let (set, name) = path.strip_prefix("icons/").unwrap().rsplit_once('/').unwrap_or(("", &path["icons/".len()..]));
            assert!(["", "classic", "level-0", "level-1"].contains(&set), "{path}");
            assert!(used.contains(format!("icons/{name}").as_str()), "{path} has no Icon variant");
            let data = crate::Assets::get(&path).unwrap().data;
            let src = std::str::from_utf8(&data).unwrap();
            assert!(src.starts_with("<svg ") && src.trim_end().ends_with("</svg>"), "{path}");
            let round = ["classic", "level-0"].contains(&set) || OWN_MARKS.contains(&name.trim_end_matches(".svg"));
            let (caps, join): (&[_], _) = match set {
                _ if round => (&["round"], "round"),
                "level-1" => (&["butt", "square"], "miter"),
                _ => (&["square"], "miter"),
            };
            for needle in ["viewBox=\"0 0 24 24\"", "stroke=\"#000\"", &format!("stroke-linejoin=\"{join}\"")] {
                assert!(src.contains(needle), "{path} lacks {needle}");
            }
            assert!(caps.iter().any(|c| src.contains(&format!("stroke-linecap=\"{c}\""))), "{path}: line ends");
            assert!(round || !src.contains("\"round\""), "{path}: a round end or join");
            let stroke = if path.ends_with("check_bold.svg") { "stroke-width=\"3.5\"" } else { "stroke-width=\"1.6\"" };
            assert!(src.contains(stroke), "{path} lacks {stroke}");
            assert!(!src.contains("<span") && !src.contains("<div"), "{path} contains HTML");
            assert_eq!(src.matches("<svg").count(), 1, "{path}");
            seen += usize::from(set.is_empty());
        }
        assert_eq!(seen, used.len());
        let unique: std::collections::HashSet<_> = Icon::ALL.iter().collect();
        assert_eq!(unique.len(), Icon::ALL.len());
    }

    /// Dev aid, not a check: `ASHD_ICON_SHEET=<dir> cargo test -p ashd-ui --lib icon_sheet --
    /// --ignored` writes `<dir>/<icon>.pgm` rows (unhinted | hinted at 13 … 22 px and 38 px), the
    /// alpha mask exactly as GPUI derives it (rasterised at 2× and averaged 2:1).
    #[test]
    #[ignore]
    fn icon_sheet() {
        let Some(dir) = std::env::var_os("ASHD_ICON_SHEET") else { return };
        let dir = std::path::PathBuf::from(dir);
        std::fs::create_dir_all(&dir).unwrap();
        let r = gpui::SvgRenderer::new(Arc::new(crate::Assets));
        let mask = |svg: &[u8], n: u32| -> Vec<u8> {
            let tree = r.parse_svg(svg).unwrap();
            let d = gpui::DevicePixels(2 * n as i32);
            let img = r.render_parsed(&tree, gpui::SvgSize::Size(size(d, d))).unwrap();
            let px = img.as_bytes(0).unwrap();
            let w = 2 * n as usize;
            (0..n as usize * n as usize)
                .map(|i| {
                    let (x, y) = (i % n as usize * 2, i / n as usize * 2);
                    let a = |x: usize, y: usize| px[(y * w + x) * 4 + 3] as u32;
                    ((a(x, y) + a(x + 1, y) + a(x, y + 1) + a(x + 1, y + 1) + 2) / 4) as u8
                })
                .collect()
        };
        let sizes = [13u32, 14, 15, 16, 18, 19, 20, 22, 38];
        let (w, h) = (sizes.iter().map(|n| n + 2).sum::<u32>() as usize, 2 * (38 + 2) as usize);
        // `ASHD_ICON_SHEET_SRC=<dir>`: the SVGs of that directory instead of the assets
        let sources: Vec<(String, Vec<u8>)> = match std::env::var_os("ASHD_ICON_SHEET_SRC") {
            Some(src) => std::fs::read_dir(src)
                .unwrap()
                .flatten()
                .filter(|e| e.path().extension().is_some_and(|x| x == "svg"))
                .map(|e| (e.path().file_stem().unwrap().to_string_lossy().into_owned(), std::fs::read(e.path()).unwrap()))
                .collect(),
            None => Icon::ALL
                .iter()
                .map(|ic| {
                    let name = ic.path().trim_start_matches("icons/").trim_end_matches(".svg").to_string();
                    (name, crate::Assets::get(ic.path()).unwrap().data.into_owned())
                })
                .collect(),
        };
        for (name, src) in sources {
            let mut sheet = vec![0u8; w * h];
            let mut x0 = 0;
            for &n in &sizes {
                let hinted = crate::hint::hint(std::str::from_utf8(&src).unwrap(), n).unwrap();
                for (row, m) in [mask(&src, n), mask(hinted.as_bytes(), n)].iter().enumerate() {
                    for (i, v) in m.iter().enumerate() {
                        let (x, y) = (x0 + 1 + i % n as usize, row * 40 + 1 + i / n as usize);
                        sheet[y * w + x] = *v;
                    }
                }
                x0 += n as usize + 2;
            }
            let mut out = format!("P5\n{w} {h}\n255\n").into_bytes();
            out.extend_from_slice(&sheet);
            std::fs::write(dir.join(format!("{name}.pgm")), out).unwrap();
        }
    }

    #[test]
    fn level_helpers() {
        assert_eq!(Icon::battery(0.05, false), Icon::Battery0);
        assert_eq!(Icon::battery(0.5, false), Icon::Battery50);
        assert_eq!(Icon::battery(1.0, false), Icon::Battery100);
        assert_eq!(Icon::battery(0.3, true), Icon::BatteryCharging);
        assert_eq!(Icon::volume(0.0, false), Icon::Volume0);
        assert_eq!(Icon::volume(0.3, false), Icon::Volume1);
        assert_eq!(Icon::volume(1.2, false), Icon::Volume);
        assert_eq!(Icon::volume(0.9, true), Icon::VolumeMute);
        assert_eq!(Icon::wifi(None), Icon::WifiOff);
        assert_eq!(Icon::wifi(Some(0.1)), Icon::Wifi0);
        assert_eq!(Icon::wifi(Some(0.9)), Icon::Wifi);
    }
}
