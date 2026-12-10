//! The Linux screenshot rules that don't need Linux: displays in points, cutting the portal's
//! one image of the whole desktop into displays, the portal's stored permission, and the GNOME
//! custom keyboard shortcut that stands in for a global shortcut on Wayland. Plain functions, so
//! they are tested on every OS; the D-Bus, portal and GTK calls live in `linux_*`.

use super::{CapturePermission, Rect};
use crate::delivery::linux_rules::SessionKind;

/// A display as the windowing toolkit (tao) reports it: GTK's geometry times the scale, and
/// the scale.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Monitor {
    pub id: u32,
    pub x: i32,
    pub y: i32,
    pub w: u32,
    pub h: u32,
    pub scale: f64,
}

/// How the desktop lays out its displays, which is what GTK's geometry is in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Layout {
    /// In points: X11, KDE, and GNOME on Wayland with fractional scaling.
    Logical,
    /// In pixels: GNOME on Wayland without fractional scaling (Mutter's default). A display at
    /// scale 2 is twice as big there as in points, while a window on it counts in points.
    Physical,
}

/// Mutter's `layout-mode` (DisplayConfig's `GetCurrentState`): 2 is physical, anything else
/// (1, or no answer: not Mutter, not Wayland) is logical.
pub fn layout_from_mutter(mode: Option<u32>) -> Layout {
    if mode == Some(2) {
        Layout::Physical
    } else {
        Layout::Logical
    }
}

impl Monitor {
    fn scale_or_one(&self) -> f64 {
        if self.scale > 0.0 {
            self.scale
        } else {
            1.0
        }
    }

    /// The display's place in the desktop's layout: GTK's geometry. The screenshot portal's
    /// image of the whole desktop is laid out the same way.
    pub fn place(&self) -> Rect {
        let s = self.scale_or_one();
        Rect {
            x: self.x as f64 / s,
            y: self.y as f64 / s,
            w: self.w as f64 / s,
            h: self.h as f64 / s,
        }
    }

    /// The display's frame in points: its window covers that many. In a physical layout its
    /// top-left stays where the layout puts it, and its size is the layout's divided by the
    /// scale.
    pub fn frame(&self, layout: Layout) -> Rect {
        let p = self.place();
        match layout {
            Layout::Logical => p,
            Layout::Physical => {
                let s = self.scale_or_one();
                Rect {
                    w: p.w / s,
                    h: p.h / s,
                    ..p
                }
            }
        }
    }
}

/// A display to cut from the desktop image: its id, its frame in points and its place in the
/// layout (see [`Monitor`]).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Display {
    pub id: u32,
    pub frame: Rect,
    pub place: Rect,
}

/// The smallest rectangle around every frame; `None` for none.
pub fn union(frames: &[Rect]) -> Option<Rect> {
    let first = frames.first()?;
    let (mut x0, mut y0) = (first.x, first.y);
    let (mut x1, mut y1) = (first.x + first.w, first.y + first.h);
    for f in &frames[1..] {
        x0 = x0.min(f.x);
        y0 = y0.min(f.y);
        x1 = x1.max(f.x + f.w);
        y1 = y1.max(f.y + f.h);
    }
    Some(Rect {
        x: x0,
        y: y0,
        w: x1 - x0,
        h: y1 - y0,
    })
}

/// One display's part of the desktop image.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cut {
    pub id: u32,
    pub frame: Rect,
    /// Image pixels per point.
    pub scale: f64,
    /// The crop in image pixels: x, y, width, height.
    pub px: (u32, u32, u32, u32),
}

/// Cuts the portal's image of the whole desktop (every display, laid out as in the display
/// settings, at one pixel density) into one image per display. The image spans the union of
/// the displays' places, so its width over the union's width is its pixels per layout unit.
/// Each cut's scale is its pixels per point. Crops are clamped to the image; a display left
/// with nothing is skipped.
pub fn cut_desktop(displays: &[Display], img_w: u32, img_h: u32) -> Vec<Cut> {
    let places: Vec<Rect> = displays.iter().map(|d| d.place).collect();
    let Some(all) = union(&places) else {
        return Vec::new();
    };
    if all.w <= 0.0 || all.h <= 0.0 || img_w == 0 || img_h == 0 {
        return Vec::new();
    }
    let density = img_w as f64 / all.w;
    let px = |v: f64, max: u32| ((v * density).round().max(0.0) as u32).min(max);
    displays
        .iter()
        .filter_map(|d| {
            let p = d.place;
            let x0 = px(p.x - all.x, img_w);
            let y0 = px(p.y - all.y, img_h);
            let x1 = px(p.x + p.w - all.x, img_w);
            let y1 = px(p.y + p.h - all.y, img_h);
            let scale = if d.frame.w > 0.0 {
                density * p.w / d.frame.w
            } else {
                density
            };
            (x1 > x0 && y1 > y0).then_some(Cut {
                id: d.id,
                frame: d.frame,
                scale,
                px: (x0, y0, x1 - x0, y1 - y0),
            })
        })
        .collect()
}

/// The app id xdg-desktop-portal gives a process outside a sandbox, from its `/proc/<pid>/cgroup`:
/// the id in a systemd unit named `app-[<launcher>-]<id>-<random>.scope` or
/// `app-[<launcher>-]<id>[-autostart][@<random>].service` (systemd's desktop naming), unescaped;
/// `""` for any other unit (a terminal, ssh). GNOME's autostart and app grid start SnapToCursor
/// in `app-gnome-SnapToCursor-<pid>.scope`, so its id is `SnapToCursor`. Portals keep their
/// answers per id.
pub fn portal_app_id(cgroup: &str) -> String {
    let unit = cgroup
        .lines()
        .find_map(|l| l.strip_prefix("0::"))
        .and_then(|path| path.rsplit('/').next())
        .unwrap_or("");
    let alnum = |s: &str| !s.is_empty() && s.chars().all(|c| c.is_ascii_alphanumeric());
    let escaped = if let Some(rest) = unit.strip_prefix("app-").and_then(|u| u.strip_suffix(".scope")) {
        match rest.rsplit_once('-') {
            Some((id, random)) if alnum(random) => id,
            _ => return String::new(),
        }
    } else if let Some(rest) = unit.strip_prefix("app-").and_then(|u| u.strip_suffix(".service")) {
        let rest = match rest.rsplit_once('@') {
            Some((id, random)) if random.chars().all(|c| c.is_ascii_alphanumeric()) => id,
            _ => rest,
        };
        rest.strip_suffix("-autostart").unwrap_or(rest)
    } else {
        return String::new();
    };
    // An optional launcher first ("gnome-"), when an id is left after it.
    let id = match escaped.split_once('-') {
        Some((launcher, id)) if alnum(launcher) && !id.is_empty() => id,
        _ => escaped,
    };
    unescape_unit(id)
}

/// Undoes systemd's `\xNN` escaping in a unit name.
fn unescape_unit(s: &str) -> String {
    let mut out = Vec::with_capacity(s.len());
    let b = s.as_bytes();
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'\\' && b.get(i + 1) == Some(&b'x') {
            if let Some(v) = s.get(i + 2..i + 4).and_then(|h| u8::from_str_radix(h, 16).ok()) {
                out.push(v);
                i += 4;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// The permission the screenshot portal has stored for this app (its id in the `screenshot`
/// table), as the store's `Lookup` returns it. Nothing stored yet counts as granted: the portal
/// asks once, on the first grab, and remembers the answer.
pub fn stored_permission(stored: Option<&[String]>) -> CapturePermission {
    match stored.and_then(|v| v.first()).map(String::as_str) {
        Some("no") => CapturePermission::Denied,
        _ => CapturePermission::Granted,
    }
}

/// Where SnapToCursor keeps its GNOME custom shortcut.
pub const GNOME_BINDING_PATH: &str =
    "/org/gnome/settings-daemon/plugins/media-keys/custom-keybindings/snaptocursor-screenshot/";
/// The name GNOME's Keyboard settings show for it.
pub const GNOME_BINDING_NAME: &str = "SnapToCursor: Take Screenshot";
/// The argument that takes a screenshot in the running app (or starts it and takes one).
pub const SCREENSHOT_ARG: &str = "--screenshot";
/// The argument that acts as the record shortcut in the running app (or starts it and opens
/// the picker in Video mode): opens the picker, or stops a recording.
pub const RECORD_ARG: &str = "--record";

/// One of the app's GNOME custom shortcuts: where it lives, its name in GNOME's Keyboard
/// settings, and the argument its command passes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GnomeBinding {
    pub path: &'static str,
    pub name: &'static str,
    pub arg: &'static str,
}

/// The screenshot shortcut.
pub const SCREENSHOT_BINDING: GnomeBinding = GnomeBinding {
    path: GNOME_BINDING_PATH,
    name: GNOME_BINDING_NAME,
    arg: SCREENSHOT_ARG,
};

/// The record shortcut.
pub const RECORD_BINDING: GnomeBinding = GnomeBinding {
    path: "/org/gnome/settings-daemon/plugins/media-keys/custom-keybindings/snaptocursor-record/",
    name: "SnapToCursor: Record Screen",
    arg: RECORD_ARG,
};

/// A Tauri accelerator (`Alt+Shift+1`) as GNOME writes a key binding (`<Alt><Shift>1`); `None`
/// when GNOME can't bind it (no key, or a key it has no name for).
pub fn gnome_binding(accelerator: &str) -> Option<String> {
    let mut mods = String::new();
    let mut key = None;
    for part in accelerator.split('+').map(str::trim) {
        match part.to_ascii_uppercase().as_str() {
            // Ctrl stands where the Mac has ⌘.
            "CMDORCTRL" | "CMDORCONTROL" | "COMMANDORCONTROL" | "COMMANDORCTRL" | "CTRL"
            | "CONTROL" => mods.push_str("<Control>"),
            "SUPER" | "CMD" | "COMMAND" | "META" => mods.push_str("<Super>"),
            "ALT" | "OPTION" => mods.push_str("<Alt>"),
            "SHIFT" => mods.push_str("<Shift>"),
            _ => {
                if key.is_some() {
                    return None;
                }
                key = Some(gnome_key(part)?);
            }
        }
    }
    Some(format!("{mods}{}", key?))
}

/// A key as an X keysym name.
fn gnome_key(key: &str) -> Option<String> {
    let k = key
        .strip_prefix("Key")
        .or_else(|| key.strip_prefix("Digit"))
        .filter(|rest| !rest.is_empty())
        .unwrap_or(key);
    if k.len() == 1 && k.chars().all(|c| c.is_ascii_alphanumeric()) {
        return Some(k.to_ascii_lowercase());
    }
    if let Some(n) = k.strip_prefix('F').and_then(|n| n.parse::<u8>().ok()) {
        return (1..=24).contains(&n).then(|| format!("F{n}"));
    }
    let named = match k {
        "Minus" | "-" => "minus",
        "Equal" | "=" => "equal",
        "BracketLeft" | "[" => "bracketleft",
        "BracketRight" | "]" => "bracketright",
        "Backslash" | "\\" => "backslash",
        "Semicolon" | ";" => "semicolon",
        "Quote" | "'" => "apostrophe",
        "Comma" | "," => "comma",
        "Period" | "." => "period",
        "Slash" | "/" => "slash",
        "Backquote" | "`" => "grave",
        "Space" => "space",
        "Up" | "ArrowUp" => "Up",
        "Down" | "ArrowDown" => "Down",
        "Left" | "ArrowLeft" => "Left",
        "Right" | "ArrowRight" => "Right",
        "PrintScreen" | "Print" => "Print",
        "Home" => "Home",
        "End" => "End",
        "PageUp" => "Page_Up",
        "PageDown" => "Page_Down",
        "Insert" => "Insert",
        "Delete" => "Delete",
        _ => return None,
    };
    Some(named.to_string())
}

/// Quotes a word for the shell GNOME parses a shortcut's command with (`g_shell_parse_argv`).
fn sh_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', r"'\''"))
}

/// The command GNOME runs on the shortcut: tell the running app over D-Bus (through the
/// single-instance plugin's own service, so no second copy has to start, which is slow for an
/// AppImage), or start the app with `arg` (`--screenshot`, `--record`) when none runs.
pub fn gnome_command(exe: &str, dbus_name: &str, dbus_path: &str, arg: &str) -> String {
    let call = format!(
        "gdbus call --session --dest {dbus_name} --object-path {dbus_path} --method org.SingleInstance.DBus.ExecuteCallback \"['snaptocursor', '{arg}']\" '' >/dev/null 2>&1 || exec {} {arg}",
        sh_quote(exe),
    );
    format!("sh -c {}", sh_quote(&call))
}

/// The single-instance plugin's D-Bus name and object path for an app identifier.
pub fn single_instance_bus(identifier: &str) -> (String, String) {
    let name = format!("{identifier}.SingleInstance");
    let path = format!("/{}", name.replace('.', "/").replace('-', "_"));
    (name, path)
}

/// A GSettings string list as `gsettings get` prints it (`@as []`, `['/a/', '/b/']`).
pub fn parse_string_list(s: &str) -> Vec<String> {
    let s = s.trim();
    let s = s.strip_prefix("@as").unwrap_or(s).trim();
    let inner = s
        .strip_prefix('[')
        .and_then(|s| s.strip_suffix(']'))
        .unwrap_or("");
    inner
        .split(',')
        .map(|p| p.trim().trim_matches('\'').trim_matches('"').to_string())
        .filter(|p| !p.is_empty())
        .collect()
}

/// A string list as `gsettings set` takes it.
pub fn format_string_list(items: &[String]) -> String {
    let quoted: Vec<String> = items.iter().map(|i| format!("'{i}'")).collect();
    format!("[{}]", quoted.join(", "))
}

/// A string as `gsettings set` takes it: a GVariant string literal, so quotes and backslashes
/// in it are kept as they are.
pub fn gvariant_string(s: &str) -> String {
    format!("'{}'", s.replace('\\', r"\\").replace('\'', r"\'"))
}

/// A GSettings string as `gsettings get` prints it (`'<Alt>1'`), unquoted.
pub fn parse_string(s: &str) -> String {
    let s = s.trim();
    s.strip_prefix('\'')
        .and_then(|s| s.strip_suffix('\''))
        .unwrap_or(s)
        .to_string()
}

/// Two GNOME bindings for the same keys, written either way (`<Shift><Alt>1` = `<Alt><Shift>1`,
/// `<Ctrl>` = `<Control>` = `<Primary>`).
pub fn same_binding(a: &str, b: &str) -> bool {
    fn norm(s: &str) -> Option<(Vec<String>, String)> {
        let mut mods = Vec::new();
        let mut rest = s.trim();
        while let Some(r) = rest.strip_prefix('<') {
            let end = r.find('>')?;
            let m = r[..end].to_ascii_lowercase();
            mods.push(match m.as_str() {
                "ctrl" | "primary" => "control".to_string(),
                _ => m,
            });
            rest = &r[end + 1..];
        }
        mods.sort();
        mods.dedup();
        (!rest.is_empty()).then(|| (mods, rest.to_ascii_lowercase()))
    }
    match (norm(a), norm(b)) {
        (Some(x), Some(y)) => x == y,
        _ => false,
    }
}

/// How the screenshot shortcut is registered.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Route {
    /// The global-shortcut plugin grabs the keys (X11 only).
    Plugin,
    /// A GNOME custom keyboard shortcut.
    Gnome,
    /// None: the desktop gives apps no global shortcuts.
    None,
}

/// GNOME's own custom shortcut wherever GNOME runs, on X11 too: then one place holds the keys, a
/// session switched between Wayland and X11 never keeps a stale second binding, and the shortcut
/// starts the app when it isn't running. Other X11 desktops: the plugin. Other Wayland desktops:
/// none.
pub fn shortcut_route(session: SessionKind, gnome: bool) -> Route {
    match session {
        SessionKind::None => Route::None,
        _ if gnome => Route::Gnome,
        SessionKind::X11 => Route::Plugin,
        SessionKind::Wayland => Route::None,
    }
}

/// The X server's work areas (`_GTK_WORKAREAS_D<n>`, else `_NET_WORKAREA`: four cardinals
/// each), in X root px divided by `x_scale`, so in the layout's coordinates ([`Display::place`]).
/// X11 sessions scale the root by the display's scale; Xwayland's root is the layout itself (1).
pub fn work_rects(cardinals: &[u32], x_scale: f64) -> Vec<Rect> {
    let s = if x_scale > 0. { x_scale } else { 1. };
    cardinals
        .chunks_exact(4)
        .map(|c| Rect {
            x: c[0] as f64 / s,
            y: c[1] as f64 / s,
            w: c[2] as f64 / s,
            h: c[3] as f64 / s,
        })
        .collect()
}

/// A display's work area in points: the work area over its place in the layout (GNOME's top
/// bar and Ubuntu's dock left out), mapped into its frame. `None` when no work area covers
/// part of it (then the whole display counts).
pub fn work_area(display: &Display, works: &[Rect]) -> Option<Rect> {
    let p = display.place;
    let f = display.frame;
    if p.w <= 0. || p.h <= 0. {
        return None;
    }
    let a = works
        .iter()
        .filter_map(|w| w.intersect(&p))
        .max_by(|a, b| (a.w * a.h).total_cmp(&(b.w * b.h)))?;
    let (sx, sy) = (f.w / p.w, f.h / p.h);
    Some(Rect {
        x: f.x + (a.x - p.x) * sx,
        y: f.y + (a.y - p.y) * sy,
        w: a.w * sx,
        h: a.h * sy,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn work_area_leaves_out_the_top_bar_and_the_dock() {
        // The VM's GNOME: top bar 29 px, Ubuntu's dock 66 px on the left.
        let works = work_rects(&[66, 29, 1214, 771], 1.);
        let d = Display { id: 1, frame: r(0., 0., 1280., 800.), place: r(0., 0., 1280., 800.) };
        assert_eq!(work_area(&d, &works), Some(r(66., 29., 1214., 771.)));
        // A second display to the right, which Mutter's per-display list covers on its own.
        let works = work_rects(&[66, 29, 1214, 771, 1280, 0, 1200, 675], 1.);
        let d2 = Display { id: 2, frame: r(1280., 0., 1200., 675.), place: r(1280., 0., 1200., 675.) };
        assert_eq!(work_area(&d2, &works), Some(r(1280., 0., 1200., 675.)));
        // None over it: none.
        assert_eq!(work_area(&d2, &work_rects(&[66, 29, 1214, 771], 1.)), None);
        assert_eq!(work_area(&d, &[]), None);
    }

    #[test]
    fn work_area_follows_the_scale() {
        // Mutter's physical layout: place 2400x1350 px at scale 2, frame 1200x675 points.
        let d = Display { id: 2, frame: r(1280., 0., 1200., 675.), place: r(1280., 0., 2400., 1350.) };
        let works = work_rects(&[1280, 64, 2400, 1286], 1.);
        assert_eq!(work_area(&d, &works), Some(r(1280., 32., 1200., 643.)));
        // An X11 session at scale 2: the root is in px, the layout in points.
        assert_eq!(work_rects(&[0, 58, 2560, 1542], 2.), vec![r(0., 29., 1280., 771.)]);
    }

    #[test]
    fn gnome_keeps_the_shortcut_on_x11_too() {
        assert_eq!(shortcut_route(SessionKind::Wayland, true), Route::Gnome);
        assert_eq!(shortcut_route(SessionKind::X11, true), Route::Gnome);
        assert_eq!(shortcut_route(SessionKind::X11, false), Route::Plugin);
        assert_eq!(shortcut_route(SessionKind::Wayland, false), Route::None);
        assert_eq!(shortcut_route(SessionKind::None, true), Route::None);
    }

    fn cg(unit: &str) -> String {
        format!("0::/user.slice/user-1000.slice/user@1000.service/app.slice/{unit}\n")
    }

    #[test]
    fn the_portal_app_id_comes_from_an_app_unit() {
        assert_eq!(portal_app_id(&cg("app-gnome-SnapToCursor-4242.scope")), "SnapToCursor");
        assert_eq!(portal_app_id(&cg("app-gnome-sh-47265.scope")), "sh");
        assert_eq!(portal_app_id(&cg("app-SnapToCursor-14.scope")), "SnapToCursor");
        assert_eq!(
            portal_app_id(&cg("app-gnome-dev.andidev.snaptocursor-12.scope")),
            "dev.andidev.snaptocursor"
        );
        assert_eq!(portal_app_id(&cg("app-dev.andidev.snaptocursor-12.scope")), "dev.andidev.snaptocursor");
        assert_eq!(portal_app_id(&cg(r"app-gnome-ubuntu\x2dreport-1922.scope")), "ubuntu-report");
        assert_eq!(portal_app_id(&cg("app-gnome-foo-bar-77.scope")), "foo-bar");
        assert_eq!(portal_app_id(&cg("app-gnome-SnapToCursor-autostart.service")), "SnapToCursor");
        assert_eq!(portal_app_id(&cg("app-gnome-SnapToCursor@a1b2.service")), "SnapToCursor");
    }

    #[test]
    fn other_units_have_no_portal_app_id() {
        assert_eq!(portal_app_id(&cg("vte-spawn-0f3c.scope")), "");
        assert_eq!(portal_app_id("0::/user.slice/user-1000.slice/session-3.scope\n"), "");
        assert_eq!(portal_app_id(&cg("snaptocursor-1.scope")), "");
        assert_eq!(portal_app_id(&cg("app-nodash.scope")), "");
        assert_eq!(portal_app_id(""), "");
    }

    fn r(x: f64, y: f64, w: f64, h: f64) -> Rect {
        Rect { x, y, w, h }
    }

    /// A display whose frame and place are the same (a logical layout).
    fn d(id: u32, f: Rect) -> Display {
        Display {
            id,
            frame: f,
            place: f,
        }
    }

    #[test]
    fn monitors_are_points_from_physical_pixels() {
        let m = Monitor {
            id: 1,
            x: 2560,
            y: 0,
            w: 2560,
            h: 1600,
            scale: 2.0,
        };
        assert_eq!(m.frame(Layout::Logical), r(1280., 0., 1280., 800.));
        let odd = Monitor { scale: 0.0, ..m };
        assert_eq!(odd.frame(Layout::Logical).w, 2560.);
    }

    #[test]
    fn in_a_physical_layout_a_scaled_display_is_its_size_over_its_scale() {
        // Mutter without fractional scaling: GTK gives display 2 as 2560x1600 at x=1280 and
        // scale 2, and tao multiplies that by the scale.
        let m = Monitor {
            id: 2,
            x: 2560,
            y: 0,
            w: 5120,
            h: 3200,
            scale: 2.0,
        };
        assert_eq!(m.place(), r(1280., 0., 2560., 1600.));
        assert_eq!(m.frame(Layout::Physical), r(1280., 0., 1280., 800.));
        assert_eq!(m.frame(Layout::Logical), r(1280., 0., 2560., 1600.));
        let one = Monitor {
            id: 1,
            x: 0,
            y: 0,
            w: 1280,
            h: 800,
            scale: 1.0,
        };
        assert_eq!(one.frame(Layout::Physical), one.frame(Layout::Logical));
    }

    #[test]
    fn only_mutters_mode_2_is_physical() {
        assert_eq!(layout_from_mutter(Some(2)), Layout::Physical);
        assert_eq!(layout_from_mutter(Some(1)), Layout::Logical);
        assert_eq!(layout_from_mutter(None), Layout::Logical);
    }

    #[test]
    fn mixed_scales_in_a_physical_layout_are_cut_at_their_own_density() {
        // 1280x800 at scale 1, then 2560x1600 pixels at scale 2; the image is 3840x1600.
        let ds = [
            Display {
                id: 1,
                frame: r(0., 0., 1280., 800.),
                place: r(0., 0., 1280., 800.),
            },
            Display {
                id: 2,
                frame: r(1280., 0., 1280., 800.),
                place: r(1280., 0., 2560., 1600.),
            },
        ];
        let cuts = cut_desktop(&ds, 3840, 1600);
        assert_eq!(cuts[0].px, (0, 0, 1280, 800));
        assert_eq!(cuts[0].scale, 1.0);
        assert_eq!(cuts[1].frame, r(1280., 0., 1280., 800.));
        assert_eq!(cuts[1].px, (1280, 0, 2560, 1600));
        assert_eq!(cuts[1].scale, 2.0);
    }

    #[test]
    fn one_scaled_display_in_a_physical_layout() {
        // A HiDPI laptop at 200%: GTK gives 2560x1600, its windows count 1280x800.
        let ds = [Display {
            id: 1,
            frame: r(0., 0., 1280., 800.),
            place: r(0., 0., 2560., 1600.),
        }];
        let cuts = cut_desktop(&ds, 2560, 1600);
        assert_eq!(cuts[0].px, (0, 0, 2560, 1600));
        assert_eq!(cuts[0].scale, 2.0);
    }

    #[test]
    fn one_display_is_the_whole_image() {
        let cuts = cut_desktop(&[d(1, r(0., 0., 1278., 798.))], 1278, 798);
        assert_eq!(
            cuts,
            [Cut {
                id: 1,
                frame: r(0., 0., 1278., 798.),
                scale: 1.0,
                px: (0, 0, 1278, 798)
            }]
        );
    }

    #[test]
    fn two_displays_are_cut_at_the_images_density() {
        // A 1920x1080 display left of a 1280x800 one placed lower; the image is at 2x.
        let ds = [d(1, r(0., 0., 1920., 1080.)), d(2, r(1920., 200., 1280., 800.))];
        let cuts = cut_desktop(&ds, 6400, 2160);
        assert_eq!(cuts.len(), 2);
        assert_eq!(cuts[0].scale, 2.0);
        assert_eq!(cuts[0].px, (0, 0, 3840, 2160));
        assert_eq!(cuts[1].px, (3840, 400, 2560, 1600));
    }

    #[test]
    fn displays_left_of_or_above_zero_are_measured_from_the_union() {
        let ds = [d(1, r(0., 0., 100., 100.)), d(2, r(-50., -20., 50., 50.))];
        let cuts = cut_desktop(&ds, 150, 120);
        assert_eq!(cuts[0].px, (50, 20, 100, 100));
        assert_eq!(cuts[1].px, (0, 0, 50, 50));
    }

    #[test]
    fn crops_stay_inside_a_short_image() {
        let cuts = cut_desktop(&[d(1, r(0., 0., 100., 100.))], 100, 90);
        assert_eq!(cuts[0].px, (0, 0, 100, 90));
        assert!(cut_desktop(&[], 10, 10).is_empty());
        assert!(cut_desktop(&[d(1, r(0., 0., 100., 100.))], 0, 0).is_empty());
    }

    #[test]
    fn only_a_stored_no_denies() {
        let v = |s: &str| vec![s.to_string()];
        assert_eq!(stored_permission(None), CapturePermission::Granted);
        assert_eq!(stored_permission(Some(&v("yes"))), CapturePermission::Granted);
        assert_eq!(stored_permission(Some(&v("no"))), CapturePermission::Denied);
        assert_eq!(stored_permission(Some(&[])), CapturePermission::Granted);
    }

    #[test]
    fn accelerators_become_gnome_bindings() {
        assert_eq!(gnome_binding("Alt+Shift+1").as_deref(), Some("<Alt><Shift>1"));
        assert_eq!(
            gnome_binding("CmdOrCtrl+Shift+KeyS").as_deref(),
            Some("<Control><Shift>s")
        );
        assert_eq!(gnome_binding("Super+Digit5").as_deref(), Some("<Super>5"));
        assert_eq!(gnome_binding("Ctrl+Alt+F12").as_deref(), Some("<Control><Alt>F12"));
        assert_eq!(gnome_binding("Alt+Slash").as_deref(), Some("<Alt>slash"));
        assert_eq!(
            gnome_binding("Alt+Shift+Backquote").as_deref(),
            Some("<Alt><Shift>grave")
        );
        assert_eq!(gnome_binding("Alt+Shift"), None);
        assert_eq!(gnome_binding("Alt+2+3"), None);
        assert_eq!(gnome_binding("Alt+F30"), None);
        assert_eq!(gnome_binding("Alt+Nope"), None);
    }

    #[test]
    fn the_command_asks_the_running_app_first() {
        let (name, path) = single_instance_bus("dev.andidev.snaptocursor");
        assert_eq!(name, "dev.andidev.snaptocursor.SingleInstance");
        assert_eq!(path, "/dev/andidev/snaptocursor/SingleInstance");
        let cmd = gnome_command(
            "/home/u/Apps/Snap'To.AppImage",
            &name,
            &path,
            SCREENSHOT_BINDING.arg,
        );
        assert!(cmd.starts_with("sh -c '"));
        assert!(cmd.contains("--dest dev.andidev.snaptocursor.SingleInstance"));
        assert!(cmd.contains("--object-path /dev/andidev/snaptocursor/SingleInstance"));
        assert!(cmd.contains("ExecuteCallback"));
        assert!(cmd.ends_with("--screenshot'"));
    }

    #[test]
    fn gnome_record_binding_runs_record_arg() {
        let (name, path) = single_instance_bus("dev.andidev.snaptocursor");
        let cmd = gnome_command("/opt/snaptocursor", &name, &path, RECORD_BINDING.arg);
        assert!(cmd.starts_with("sh -c '"));
        // The running app first, over the single-instance D-Bus service...
        assert!(cmd.contains("gdbus call --session --dest dev.andidev.snaptocursor.SingleInstance"));
        assert!(cmd.contains("ExecuteCallback"));
        assert!(cmd.contains(r#"['\''snaptocursor'\'', '\''--record'\'']"#), "{cmd}");
        // ...else start it with the argument.
        assert!(cmd.contains("|| exec"));
        assert!(cmd.ends_with("--record'"));
        assert!(!cmd.contains("--screenshot"));
        assert_ne!(RECORD_BINDING.path, SCREENSHOT_BINDING.path);
        assert_eq!(RECORD_BINDING.name, "SnapToCursor: Record Screen");
    }

    #[test]
    fn gsettings_lists_and_strings_round_trip() {
        assert!(parse_string_list("@as []").is_empty());
        let l = parse_string_list("['/a/', '/b/']\n");
        assert_eq!(l, ["/a/", "/b/"]);
        assert_eq!(format_string_list(&l), "['/a/', '/b/']");
        assert_eq!(format_string_list(&[]), "[]");
        assert_eq!(parse_string("'<Alt>1'\n"), "<Alt>1");
        assert_eq!(gvariant_string(r"sh -c 'a\b'"), r"'sh -c \'a\\b\''");
    }

    #[test]
    fn bindings_compare_however_they_are_written() {
        assert!(same_binding("<Shift><Alt>1", "<Alt><Shift>1"));
        assert!(same_binding("<Ctrl>s", "<Control>S"));
        assert!(same_binding("<Primary>s", "<Control>s"));
        assert!(!same_binding("<Alt>1", "<Alt><Shift>1"));
        assert!(!same_binding("", ""));
    }
}
