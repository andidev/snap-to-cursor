//! The card window: a small transparent window in the bottom-right corner of a display that
//! shows the [`CardHub`]'s cards (`index.html#card`). It never takes the keyboard, is in no
//! window list, and is left out of screenshots and recordings by its title ([`CARD_TITLE`]).

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use tauri::{AppHandle, Emitter, EventTarget, Manager, State, WebviewUrl, WebviewWindowBuilder};

use super::{Card, CardAction, CardHub, Effect, CARD_TITLE};
use crate::delivery::{Delivery, DeliverySettings};
use crate::notify::Notifier;
use crate::screenshot::Rect;

/// The card window's label.
pub const CARD_LABEL: &str = "card";

/// The cards now shown, oldest first: `Vec<Card>`.
pub const CARDS_EVENT: &str = "card://cards";

/// The pointer over the card window, in its points, or `None` once it left. On macOS the window
/// is never the key window, and a web view follows the mouse only in the key window, so the page
/// sees no hover of its own (as with the recording pill).
pub const POINTER_EVENT: &str = "card://pointer";

/// The window's width, in points.
const WIDTH: f64 = 300.;
/// Each card's height in the window, gap included, in points.
const SLOT: f64 = 104.;
/// The window's room above and below the cards, in points.
const PAD: f64 = 16.;
/// How far in from the work area's bottom-right corner the window sits, in points.
const INSET: f64 = 14.;

/// Takes a card report: the screenshot, recording and phone code report here.
pub trait Reporter: Send + Sync {
    fn report(&self, card: Card);

    /// [`Reporter::report`], with `note` (title, body) as the words of a notification sent
    /// instead of the card, when the card setting is off: a capture's end says what its toast
    /// said before cards. A reporter with no notifications ignores the note.
    fn report_with_note(&self, card: Card, _note: Option<(String, String)>) {
        self.report(card);
    }

    /// Takes the card `id` away (its job is done another way). A reporter that shows no cards
    /// ignores it.
    fn expire(&self, _id: &str) {}
}

/// Reports nowhere: the placeholder until a session is given the app's reporter.
pub struct NoReporter;

impl Reporter for NoReporter {
    fn report(&self, _card: Card) {}
}

/// Reports to the app's [`CardReporter`], found in Tauri state when a card is reported (it is
/// managed after the sessions that report to it are built).
pub struct AppReporter(pub AppHandle);

impl Reporter for AppReporter {
    fn report(&self, card: Card) {
        self.report_with_note(card, None);
    }

    fn report_with_note(&self, card: Card, note: Option<(String, String)>) {
        if let Some(cards) = self.0.try_state::<Arc<CardReporter>>() {
            Reporter::report_with_note(&**cards.inner(), card, note);
        }
    }

    fn expire(&self, id: &str) {
        if let Some(cards) = self.0.try_state::<Arc<CardReporter>>() {
            CardReporter::expire(cards.inner(), id);
        }
    }
}

/// Runs a card's buttons. Each part of the app handles its own actions.
pub trait CardActions: Send + Sync {
    /// `None`: not one of mine.
    fn act(&self, action: &CardAction) -> Option<Result<(), String>>;
}

/// Shows reported cards in the card window, or a system notification instead when the setting
/// is off. Kept in Tauri state.
pub struct CardReporter {
    app: AppHandle,
    delivery: Arc<DeliverySettings>,
    notifier: Arc<dyn Notifier>,
    deliverer: Arc<dyn Delivery>,
    hub: Mutex<CardHub>,
    actions: Mutex<Vec<Arc<dyn CardActions>>>,
    /// The picker is open: the window stays hidden until it closes.
    capturing: AtomicBool,
    /// The pointer follower has started (with the window).
    following: AtomicBool,
}

impl CardReporter {
    pub fn new(
        app: AppHandle,
        delivery: Arc<DeliverySettings>,
        notifier: Arc<dyn Notifier>,
        deliverer: Arc<dyn Delivery>,
    ) -> Arc<CardReporter> {
        Arc::new(CardReporter {
            app,
            delivery,
            notifier,
            deliverer,
            hub: Mutex::new(CardHub::new()),
            actions: Mutex::new(Vec::new()),
            capturing: AtomicBool::new(false),
            following: AtomicBool::new(false),
        })
    }

    /// Adds a handler for card buttons; [`CardReporter::act`] tries each in turn.
    pub fn add_actions(&self, actions: Arc<dyn CardActions>) {
        self.actions.lock().unwrap().push(actions);
    }

    /// What pastes and copies, for the buttons that do.
    pub fn deliverer(&self) -> Arc<dyn Delivery> {
        self.deliverer.clone()
    }

    /// The cards now shown, oldest first.
    pub fn cards(&self) -> Vec<Card> {
        self.hub.lock().unwrap().cards()
    }

    /// The ✕: hides the card (one still working stays closed until it ends).
    pub fn close(&self, id: &str) {
        let cards = self.hub.lock().unwrap().close(id);
        self.show(cards);
    }

    /// The card faded out.
    pub fn expire(&self, id: &str) {
        let cards = self.hub.lock().unwrap().expire(id);
        self.show(cards);
    }

    /// The setting was turned off: every card goes, and the window hides.
    pub fn clear(&self) {
        self.hub.lock().unwrap().clear();
        self.show(Vec::new());
    }

    /// Runs a card's button through the first handler that takes it.
    pub fn act(&self, action: &CardAction) -> Result<(), String> {
        let handlers = self.actions.lock().unwrap().clone();
        dispatch(&handlers, action)
    }

    /// Sends `cards` to the page, and shows, moves or hides the window to fit them.
    fn show(&self, cards: Vec<Card>) {
        let _ = self
            .app
            .emit_to(EventTarget::webview_window(CARD_LABEL), CARDS_EVENT, &cards);
        let hidden = self.capturing.load(Ordering::SeqCst);
        let app = self.app.clone();
        let _ = self
            .app
            .run_on_main_thread(move || apply(&app, &cards, hidden));
        self.follow_pointer();
    }

    /// Starts the pointer follower once (not on Linux, where the page sees the mouse itself).
    fn follow_pointer(&self) {
        if self.following.swap(true, Ordering::SeqCst) || cfg!(target_os = "linux") {
            return;
        }
        #[cfg(not(target_os = "linux"))]
        {
            let app = self.app.clone();
            std::thread::spawn(move || follow(app));
        }
    }
}

impl Reporter for CardReporter {
    fn report(&self, card: Card) {
        self.report_with_note(card, None);
    }

    fn report_with_note(&self, mut card: Card, note: Option<(String, String)>) {
        if card.file.is_some() && card.hint.is_none() {
            card.hint = Some(show_in_folder_hint());
        }
        let on = self.delivery.get().card;
        let effect = with_note(self.hub.lock().unwrap().report(card, on), note);
        match effect {
            Effect::Show(cards) => self.show(cards),
            Effect::Notify { title, body } => self.notifier.notify(&title, &body),
            Effect::None => {}
        }
    }

    fn expire(&self, id: &str) {
        CardReporter::expire(self, id);
    }
}

/// `effect`, with a notification's words replaced by `note` when given.
pub(crate) fn with_note(effect: Effect, note: Option<(String, String)>) -> Effect {
    match (effect, note) {
        (Effect::Notify { .. }, Some((title, body))) => Effect::Notify { title, body },
        (effect, _) => effect,
    }
}

/// `action` through the first of `handlers` that takes it.
fn dispatch(handlers: &[Arc<dyn CardActions>], action: &CardAction) -> Result<(), String> {
    handlers
        .iter()
        .find_map(|h| h.act(action))
        .unwrap_or_else(|| Err("Nothing handles this action".into()))
}

/// The card's click hint: "Click to show in Finder", File Explorer or Files.
pub fn show_in_folder_hint() -> String {
    let file_manager = if cfg!(target_os = "macos") {
        "Finder"
    } else if cfg!(target_os = "windows") {
        "File Explorer"
    } else {
        "Files"
    };
    crate::i18n::t(
        "card-show-in-folder",
        &[("fileManager", file_manager.into())],
    )
}

/// Whether `label` is the card window's. Code that hands the keyboard back when none of the
/// app's windows is up leaves the card out: it never has the keyboard.
pub fn is_card(label: &str) -> bool {
    label == CARD_LABEL
}

/// The window's height for `n` cards, in points.
fn window_height(n: usize) -> f64 {
    n as f64 * SLOT + PAD
}

/// The window's frame for `n` cards: [`INSET`] in from the bottom-right corner of `work`.
fn card_frame(work: Rect, n: usize) -> Rect {
    let h = window_height(n);
    Rect {
        x: work.x + work.w - INSET - WIDTH,
        y: work.y + work.h - INSET - h,
        w: WIDTH,
        h,
    }
}

/// The work area of `display` (the main display, at the origin, when `None` or not found): its
/// own when known (`works`, Linux), else its frame above the Dock (`docks`).
fn work_area(
    display: Option<u32>,
    displays: &[(u32, Rect)],
    docks: &HashMap<u32, f64>,
    works: &HashMap<u32, Rect>,
) -> Option<Rect> {
    let main = || {
        displays
            .iter()
            .find(|(_, f)| f.x == 0. && f.y == 0.)
            .or(displays.first())
    };
    let &(id, frame) = display
        .and_then(|d| displays.iter().find(|(id, _)| *id == d))
        .or_else(main)?;
    if let Some(w) = works.get(&id) {
        return Some(*w);
    }
    let dock = docks.get(&id).copied().unwrap_or(0.).max(0.);
    Some(Rect {
        h: frame.h - dock,
        ..frame
    })
}

/// Linux: every display's work area; nothing elsewhere.
fn work_areas() -> HashMap<u32, Rect> {
    #[cfg(target_os = "linux")]
    return crate::screenshot::linux_grab::work_areas();
    #[cfg(not(target_os = "linux"))]
    HashMap::new()
}

/// Puts the window in step with `cards`: hidden with none (or while `hidden`), else sized to
/// them in the corner of the newest card's display. Main thread only.
fn apply(app: &AppHandle, cards: &[Card], hidden: bool) {
    if cards.is_empty() || hidden {
        if let Some(w) = app.get_webview_window(CARD_LABEL) {
            hide(app, &w);
        }
        return;
    }
    let Some(w) = window(app) else {
        return;
    };
    let displays = crate::screenshot::display_frames();
    let docks = crate::screenshot::ui::dock_insets(app, &displays).unwrap_or_default();
    let display = cards.last().and_then(|c| c.display);
    let Some(work) = work_area(display, &displays, &docks, &work_areas()) else {
        return;
    };
    place(&w, card_frame(work, cards.len()));
    let _ = w.show();
}

/// Builds the card window, hidden, at setup: macOS recordings leave out only the windows that
/// exist when they start, so one built later would be in the video. Main thread only.
pub fn build_window(app: &AppHandle) {
    let _ = window(app);
}

/// The card window: built at setup ([`build_window`]), or now if that failed. Main thread only.
fn window(app: &AppHandle) -> Option<tauri::WebviewWindow> {
    if let Some(w) = app.get_webview_window(CARD_LABEL) {
        return Some(w);
    }
    let built =
        WebviewWindowBuilder::new(app, CARD_LABEL, WebviewUrl::App("index.html#card".into()))
            .title(CARD_TITLE)
            .decorations(false)
            .transparent(true)
            .shadow(false)
            .resizable(false)
            .skip_taskbar(true)
            .always_on_top(true)
            .visible_on_all_workspaces(true)
            .accept_first_mouse(true)
            .focused(false)
            .focusable(false)
            .visible(false)
            .inner_size(WIDTH, window_height(1))
            .build();
    match built {
        Ok(w) => Some(w),
        Err(e) => {
            eprintln!("card: could not build the window: {e}");
            None
        }
    }
}

/// Moves the window over `frame` (global points), above everything. Main thread only.
fn place(w: &tauri::WebviewWindow, frame: Rect) {
    #[cfg(target_os = "macos")]
    if let Ok(ns) = w.ns_window() {
        // SAFETY: the NSWindow of a live window, on the main thread.
        unsafe {
            crate::screenshot::macos_overlay::configure(ns, frame);
            stays_when_the_app_hides(ns);
        }
        return;
    }
    #[cfg(not(target_os = "macos"))]
    crate::hidden::before_show(w);
    let _ = w.set_position(tauri::LogicalPosition::new(frame.x, frame.y));
    let _ = w.set_size(tauri::LogicalSize::new(frame.w, frame.h));
}

/// macOS: the card stays on screen when the app hides to hand the keyboard back (after a
/// screenshot, or a recording's editor).
///
/// # Safety
/// `ns` must be the `NSWindow` of a live Tauri window; main thread only.
#[cfg(target_os = "macos")]
unsafe fn stays_when_the_app_hides(ns: *mut std::ffi::c_void) {
    if let Some(window) = (ns as *const objc2_app_kit::NSWindow).as_ref() {
        window.setCanHide(false);
    }
}

/// macOS: how long the shrunk window stays ordered in so its page draws at that size.
#[cfg(target_os = "macos")]
const HIDE_AFTER_DRAW: Duration = Duration::from_millis(150);

/// Hides the window. macOS: shrunk to a point at once and hidden a moment later, so WebKit
/// doesn't keep its layers (see `recording::ui::hide_soon`); elsewhere [`crate::hidden::hide`].
/// Main thread only.
fn hide(app: &AppHandle, w: &tauri::WebviewWindow) {
    #[cfg(target_os = "macos")]
    {
        if !w.is_visible().unwrap_or(false) {
            return;
        }
        crate::screenshot::ui::shrink_hidden(w);
        let (app, w) = (app.clone(), w.clone());
        std::thread::spawn(move || {
            std::thread::sleep(HIDE_AFTER_DRAW);
            let _ = app.run_on_main_thread(move || {
                // Placed again meanwhile: leave it.
                if w.outer_size().is_ok_and(|s| s.width <= 2 && s.height <= 2) {
                    let _ = w.hide();
                    crate::screenshot::ui::ordered_out(&w);
                }
            });
        });
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = app;
        crate::hidden::hide(w);
    }
}

/// Follows the pointer over the card window every 50 ms while it shows cards, and tells the
/// page (see [`POINTER_EVENT`]).
#[cfg(not(target_os = "linux"))]
fn follow(app: AppHandle) {
    let mut last: Option<(i32, i32)> = None;
    loop {
        std::thread::sleep(Duration::from_millis(50));
        let shown = app
            .try_state::<Arc<CardReporter>>()
            .is_some_and(|r| !r.hub.lock().unwrap().is_empty());
        let now = if shown {
            app.get_webview_window(CARD_LABEL)
                .and_then(|w| pointer_over(&w))
        } else {
            None
        };
        if now != last {
            let _ = app.emit_to(EventTarget::webview_window(CARD_LABEL), POINTER_EVENT, now);
            last = now;
        }
    }
}

/// The pointer in the window's points, when it is over the window.
#[cfg(not(target_os = "linux"))]
fn pointer_over(w: &tauri::WebviewWindow) -> Option<(i32, i32)> {
    if !w.is_visible().ok()? {
        return None;
    }
    let at = w.cursor_position().ok()?;
    let pos = w.inner_position().ok()?;
    let size = w.inner_size().ok()?;
    let scale = w.scale_factor().ok()?;
    let (x, y) = (at.x - f64::from(pos.x), at.y - f64::from(pos.y));
    let inside = x >= 0. && y >= 0. && x < f64::from(size.width) && y < f64::from(size.height);
    inside.then(|| ((x / scale).round() as i32, (y / scale).round() as i32))
}

/// macOS: a click on a card made the app active, though the card never takes the keyboard.
/// Unless another window of ours has it, the app that was in front gets it back.
fn let_go(app: &AppHandle) {
    #[cfg(target_os = "macos")]
    let _ = app.run_on_main_thread(|| {
        give_up_active();
    });
    #[cfg(not(target_os = "macos"))]
    let _ = app;
}

/// macOS: stops being the active app unless one of our windows has the keyboard. Main thread
/// only. Returns whether the app is still active.
#[cfg(target_os = "macos")]
fn give_up_active() -> bool {
    let Some(mtm) = objc2::MainThreadMarker::new() else {
        return false;
    };
    let ns = objc2_app_kit::NSApplication::sharedApplication(mtm);
    if ns.isActive() && ns.keyWindow().is_none() {
        ns.deactivate();
    }
    ns.isActive()
}

/// How long a card's Paste waits for the app that was in front to be in front again.
#[cfg(target_os = "macos")]
const HAND_BACK_WAIT: Duration = Duration::from_millis(500);

/// Before a card's Paste: the click on the card made the app active, so the keystroke would go
/// nowhere. Hands the keyboard back ([`let_go`]) and waits, up to [`HAND_BACK_WAIT`], until the
/// app is no longer active. Off the main thread.
pub fn hand_back_for_paste(app: &AppHandle) {
    #[cfg(target_os = "macos")]
    {
        let start = std::time::Instant::now();
        loop {
            let active = Arc::new(AtomicBool::new(true));
            let seen = active.clone();
            on_main_and_wait(app, move || seen.store(give_up_active(), Ordering::SeqCst));
            if !active.load(Ordering::SeqCst) || start.elapsed() >= HAND_BACK_WAIT {
                return;
            }
            std::thread::sleep(Duration::from_millis(25));
        }
    }
    #[cfg(not(target_os = "macos"))]
    let _ = app;
}

/// Runs `f` on the main thread and waits for it (up to half a second): at once when already
/// there.
fn on_main_and_wait(app: &AppHandle, f: impl FnOnce() + Send + 'static) {
    if std::thread::current().name() == Some("main") {
        f();
        return;
    }
    let (tx, rx) = std::sync::mpsc::channel();
    let sent = app.run_on_main_thread(move || {
        f();
        let _ = tx.send(());
    });
    if sent.is_ok() {
        let _ = rx.recv_timeout(Duration::from_millis(500));
    }
}

fn reporter(app: &AppHandle) -> Option<Arc<CardReporter>> {
    app.try_state::<Arc<CardReporter>>()
        .map(|s| s.inner().clone())
}

/// The picker is opening: the cards hide until [`after_capture`], so they're never in the
/// screenshot (Linux grabs before its overlays show). Returns once hidden.
pub fn hide_for_capture(app: &AppHandle) {
    let Some(r) = reporter(app) else {
        return;
    };
    r.capturing.store(true, Ordering::SeqCst);
    let handle = app.clone();
    on_main_and_wait(app, move || {
        if let Some(w) = handle.get_webview_window(CARD_LABEL) {
            hide(&handle, &w);
        }
    });
}

/// The picker closed: the cards show again.
pub fn after_capture(app: &AppHandle) {
    let Some(r) = reporter(app) else {
        return;
    };
    if r.capturing.swap(false, Ordering::SeqCst) {
        r.show(r.cards());
    }
}

/// The setting was turned off: the cards go.
pub fn turned_off(app: &AppHandle) {
    if let Some(r) = reporter(app) {
        r.clear();
    }
}

/// The cards now shown, for the page as it loads.
#[tauri::command]
pub fn card_list(state: State<'_, Arc<CardReporter>>) -> Vec<Card> {
    state.cards()
}

/// The ✕.
#[tauri::command]
pub fn card_close(app: AppHandle, state: State<'_, Arc<CardReporter>>, id: String) {
    state.close(&id);
    let_go(&app);
}

/// The card faded out.
#[tauri::command]
pub fn card_expire(state: State<'_, Arc<CardReporter>>, id: String) {
    state.expire(&id);
}

/// A click on the card: shows its file in Finder, File Explorer or the file manager. A card
/// without a file does nothing.
#[tauri::command]
pub fn card_open(app: AppHandle, state: State<'_, Arc<CardReporter>>, id: String) {
    let file = state
        .cards()
        .into_iter()
        .find(|c| c.id == id)
        .and_then(|c| c.file);
    match file {
        Some(f) => crate::platform::show_in_folder(&f),
        None => let_go(&app),
    }
}

/// A card's button. Off the main thread: an action may paste or start an export.
#[tauri::command]
pub async fn card_act(
    app: AppHandle,
    state: State<'_, Arc<CardReporter>>,
    id: String,
    action: CardAction,
) -> Result<(), String> {
    let r = state.inner().clone();
    let done = tauri::async_runtime::spawn_blocking(move || r.act(&action))
        .await
        .map_err(|e| e.to_string())?;
    if let Err(e) = &done {
        eprintln!("card {id}: {e}");
    }
    let_go(&app);
    done
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(x: f64, y: f64, w: f64, h: f64) -> Rect {
        Rect { x, y, w, h }
    }

    #[test]
    fn the_window_grows_with_the_cards_in_the_corner() {
        assert_eq!(window_height(1), 120.);
        assert_eq!(window_height(3), 328.);
        let f = card_frame(rect(0., 0., 1512., 912.), 2);
        assert_eq!(f, rect(1512. - 14. - 300., 912. - 14. - 224., 300., 224.));
    }

    #[test]
    fn the_work_area_is_the_cards_display_above_its_dock() {
        let displays = [
            (2, rect(1512., -98., 1920., 1080.)),
            (1, rect(0., 0., 1512., 982.)),
        ];
        let docks = HashMap::from([(1, 70.)]);
        let none = HashMap::new();
        // The main display (at the origin) when none is given or it is gone.
        assert_eq!(
            work_area(None, &displays, &docks, &none),
            Some(rect(0., 0., 1512., 912.))
        );
        assert_eq!(
            work_area(Some(9), &displays, &docks, &none),
            Some(rect(0., 0., 1512., 912.))
        );
        assert_eq!(
            work_area(Some(2), &displays, &docks, &none),
            Some(rect(1512., -98., 1920., 1080.))
        );
        // Linux knows the work area itself.
        let works = HashMap::from([(2, rect(1512., -70., 1920., 1000.))]);
        assert_eq!(
            work_area(Some(2), &displays, &docks, &works),
            Some(rect(1512., -70., 1920., 1000.))
        );
        assert_eq!(work_area(None, &[], &docks, &none), None);
    }

    struct Only(&'static str);
    impl CardActions for Only {
        fn act(&self, action: &CardAction) -> Option<Result<(), String>> {
            match action {
                CardAction::Paste { .. } if self.0 == "paste" => Some(Ok(())),
                CardAction::TryAgain { .. } if self.0 == "retry" => {
                    Some(Err("Another take is open".into()))
                }
                _ => None,
            }
        }
    }

    #[test]
    fn an_action_goes_to_the_handler_that_takes_it() {
        let handlers: Vec<Arc<dyn CardActions>> =
            vec![Arc::new(Only("retry")), Arc::new(Only("paste"))];
        let paste = CardAction::Paste {
            capture: "/c.png".into(),
        };
        assert_eq!(dispatch(&handlers, &paste), Ok(()));
        let retry = CardAction::TryAgain { dir: "/r".into() };
        assert_eq!(
            dispatch(&handlers, &retry),
            Err("Another take is open".into())
        );
        let cancel = CardAction::CancelExport { job: 1 };
        assert_eq!(
            dispatch(&handlers, &cancel),
            Err("Nothing handles this action".into())
        );
    }

    #[test]
    fn the_card_window_has_a_capability() {
        // Without one, the page's `listen` is denied and the cards never update.
        let caps: serde_json::Value =
            serde_json::from_str(include_str!("../../capabilities/default.json")).unwrap();
        let windows = caps["windows"].as_array().unwrap();
        assert!(
            windows.iter().any(|w| w.as_str() == Some(CARD_LABEL)),
            "{CARD_LABEL} has no capability in {windows:?}"
        );
    }

    #[test]
    fn a_note_words_the_notification_only() {
        let note = || Some(("Recording copied and saved".into(), "Ready to paste".into()));
        let notify = |t: &str, b: &str| Effect::Notify {
            title: t.into(),
            body: b.into(),
        };
        assert_eq!(
            with_note(notify("GIF copied", "Pictures · a.gif"), note()),
            notify("Recording copied and saved", "Ready to paste")
        );
        assert_eq!(
            with_note(notify("GIF copied", "Pictures · a.gif"), None),
            notify("GIF copied", "Pictures · a.gif")
        );
        assert_eq!(with_note(Effect::None, note()), Effect::None);
        assert_eq!(
            with_note(Effect::Show(Vec::new()), note()),
            Effect::Show(Vec::new())
        );
    }

    #[test]
    fn the_hint_names_the_file_manager() {
        let hint = show_in_folder_hint();
        let name = if cfg!(target_os = "macos") {
            "Finder"
        } else if cfg!(target_os = "windows") {
            "File Explorer"
        } else {
            "Files"
        };
        assert!(hint.contains(name), "{hint}");
    }
}
