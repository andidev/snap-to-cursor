//! Capture cards: which small corner cards show, and when a system
//! notification stands in. Pure state here; the window is in [`ui`].

pub mod ui;

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use base64::Engine;
use serde::{Deserialize, Serialize};

/// The window title of the card window.
pub const CARD_TITLE: &str = "SnapToCursor Card";

/// The most cards shown at once.
pub const MAX_CARDS: usize = 3;

/// The widest a card's thumbnail is made, in pixels (it shows at 56 points, twice on Retina).
const THUMB_WIDTH: u32 = 160;

/// A small JPEG of the image at `path` as a `data:image/jpeg;base64,…` URL, for a card's
/// thumbnail: at most [`THUMB_WIDTH`] pixels wide. `None` for a file that isn't an image this
/// app reads (a video) or can't be read.
pub fn thumb_data_url(path: &Path) -> Option<String> {
    let img = image::ImageReader::open(path)
        .ok()?
        .with_guessed_format()
        .ok()?
        .decode()
        .ok()?;
    let img = if img.width() > THUMB_WIDTH {
        img.thumbnail(THUMB_WIDTH, u32::MAX)
    } else {
        img
    };
    let mut jpeg = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, 80)
        .encode_image(&img.to_rgb8())
        .ok()?;
    let b64 = base64::engine::general_purpose::STANDARD.encode(jpeg);
    Some(format!("data:image/jpeg;base64,{b64}"))
}

/// A card's detail line for a saved file: where it went and its name.
pub fn place(folder: &str, file: &str) -> String {
    crate::i18n::t(
        "card-place",
        &[("folder", folder.into()), ("file", file.into())],
    )
}

/// What a card reports on.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CardKind {
    /// A screenshot.
    Screenshot,
    /// A photo from the phone.
    Photo,
    /// A video from the phone.
    Video,
    /// Another file from the phone.
    File,
    /// A screen recording export.
    Recording,
}

/// Where a card's job stands: `{"state":"progress","pct":5}`, `{"state":"done"}`.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum CardStatus {
    /// Still working, `pct` percent done.
    Progress { pct: u8 },
    /// Finished.
    Done,
    /// Copied, not pasted while you record.
    Held,
    /// Did not finish.
    Failed,
}

/// A button on a card: `{"kind":"cancel_export","job":3}`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum CardAction {
    /// Cancel the export job.
    CancelExport { job: u64 },
    /// Run the export again.
    TryAgain { dir: PathBuf },
    /// Export the recording as MP4.
    SaveAsMp4 { dir: PathBuf },
    /// Open the recording in the editor.
    OpenInEditor { dir: PathBuf },
    /// Paste the capture now.
    Paste { capture: PathBuf },
    /// Open the capture in its editor.
    Edit { file: PathBuf },
}

impl CardAction {
    /// The button's words, in the app's language.
    pub fn label(&self) -> String {
        let id = match self {
            CardAction::CancelExport { .. } => "rec-menu-cancel-export",
            CardAction::TryAgain { .. } => "rec-menu-try-again",
            CardAction::SaveAsMp4 { .. } => "rec-card-save-as-mp4",
            CardAction::OpenInEditor { .. } => "card-edit",
            CardAction::Paste { .. } => "card-paste",
            CardAction::Edit { .. } => "card-edit",
        };
        crate::i18n::t(id, &[])
    }
}

/// A card's actions for the page: each as its tagged fields plus its `label`. The page sends
/// one back as it got it; the label is ignored then.
fn labelled<S: serde::Serializer>(actions: &[CardAction], s: S) -> Result<S::Ok, S::Error> {
    use serde::ser::{Error, SerializeSeq};
    let mut seq = s.serialize_seq(Some(actions.len()))?;
    for a in actions {
        let mut v = serde_json::to_value(a).map_err(S::Error::custom)?;
        if let Some(map) = v.as_object_mut() {
            map.insert("label".into(), a.label().into());
        }
        seq.serialize_element(&v)?;
    }
    seq.end()
}

/// One card.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Card {
    /// `rec-{job}` for exports, the capture's file stem for the others.
    pub id: String,
    /// What the card reports on.
    pub kind: CardKind,
    /// Where the job stands.
    pub status: CardStatus,
    /// The first line.
    pub title: String,
    /// The second line.
    pub detail: String,
    /// The file a click reveals.
    pub file: Option<PathBuf>,
    /// A `data:image/jpeg;base64,…` preview.
    pub thumb: Option<String>,
    /// The buttons, each with its label (see [`labelled`]).
    #[serde(serialize_with = "labelled")]
    pub actions: Vec<CardAction>,
    /// The localized click hint; set only when `file` is.
    pub hint: Option<String>,
    /// The display the card shows on.
    pub display: Option<u32>,
}

/// What a report asks the caller to do.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub enum Effect {
    /// Show these cards, oldest first.
    Show(Vec<Card>),
    /// Send a system notification instead.
    Notify { title: String, body: String },
    /// Nothing.
    None,
}

/// The cards on screen, and the ids the user closed.
#[derive(Debug, Default)]
pub struct CardHub {
    /// Shown cards, oldest first; the newest sits nearest the corner.
    cards: Vec<Card>,
    /// Ids closed while still working.
    closed: BTreeSet<String>,
}

impl CardHub {
    /// An empty hub.
    pub fn new() -> Self {
        Self::default()
    }

    /// Take a card report and say what to do about it.
    pub fn report(&mut self, card: Card, enabled: bool) -> Effect {
        let working = matches!(card.status, CardStatus::Progress { .. });
        if !enabled {
            return if working {
                Effect::None
            } else {
                Self::notify(&card)
            };
        }
        if self.closed.contains(&card.id) {
            if working {
                return Effect::None;
            }
            self.closed.remove(&card.id);
            if card.status != CardStatus::Failed {
                return Self::notify(&card);
            }
        }
        match self.cards.iter_mut().find(|c| c.id == card.id) {
            Some(slot) => *slot = card,
            None => {
                self.cards.push(card);
                if self.cards.len() > MAX_CARDS {
                    self.cards.remove(0);
                }
            }
        }
        Effect::Show(self.cards.clone())
    }

    /// Hide a card; one closed while still working is remembered, so its end doesn't bring it
    /// back (see [`CardHub::report`]).
    pub fn close(&mut self, id: &str) -> Vec<Card> {
        let working = self
            .cards
            .iter()
            .any(|c| c.id == id && matches!(c.status, CardStatus::Progress { .. }));
        if working {
            self.closed.insert(id.to_string());
        }
        self.expire(id)
    }

    /// Drop every card and every remembered close: the setting was turned off.
    pub fn clear(&mut self) {
        self.cards.clear();
        self.closed.clear();
    }

    /// A new capture is starting: drop the finished cards ("Screenshot copied" and the like), so
    /// an earlier result doesn't show over the new one. Failed and held cards, which wait for the
    /// user, and exports still running stay. Returns the cards left.
    pub fn drop_finished(&mut self) -> Vec<Card> {
        self.cards.retain(|c| c.status != CardStatus::Done);
        self.cards.clone()
    }

    /// Hide a card without remembering it.
    pub fn expire(&mut self, id: &str) -> Vec<Card> {
        self.cards.retain(|c| c.id != id);
        self.cards.clone()
    }

    /// A notification carrying the card's own words.
    fn notify(card: &Card) -> Effect {
        Effect::Notify {
            title: card.title.clone(),
            body: card.detail.clone(),
        }
    }

    /// The cards now shown, oldest first.
    pub fn cards(&self) -> Vec<Card> {
        self.cards.clone()
    }

    /// Whether no card shows.
    pub fn is_empty(&self) -> bool {
        self.cards.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn card(id: &str, status: CardStatus) -> Card {
        Card {
            id: id.into(),
            kind: CardKind::Recording,
            status,
            title: format!("title {id}"),
            detail: format!("detail {id}"),
            file: None,
            thumb: None,
            actions: vec![],
            hint: None,
            display: None,
        }
    }

    fn ids(cards: &[Card]) -> Vec<&str> {
        cards.iter().map(|c| c.id.as_str()).collect()
    }

    fn shown(effect: Effect) -> Vec<Card> {
        match effect {
            Effect::Show(cards) => cards,
            other => panic!("expected Show, got {other:?}"),
        }
    }

    #[test]
    fn progress_then_done_updates_in_place() {
        let mut hub = CardHub::new();
        hub.report(card("a", CardStatus::Progress { pct: 10 }), true);
        hub.report(card("b", CardStatus::Progress { pct: 20 }), true);
        let cards = shown(hub.report(card("a", CardStatus::Done), true));
        assert_eq!(ids(&cards), ["a", "b"]);
        assert_eq!(cards[0].status, CardStatus::Done);
    }

    #[test]
    fn fourth_card_drops_the_oldest() {
        let mut hub = CardHub::new();
        for id in ["a", "b", "c"] {
            hub.report(card(id, CardStatus::Done), true);
        }
        let cards = shown(hub.report(card("d", CardStatus::Done), true));
        assert_eq!(ids(&cards), ["b", "c", "d"]);
        assert_eq!(ids(&hub.cards()), ["b", "c", "d"]);
    }

    #[test]
    fn disabled_notifies_only_on_end() {
        let mut hub = CardHub::new();
        assert_eq!(
            hub.report(card("a", CardStatus::Progress { pct: 5 }), false),
            Effect::None
        );
        for status in [CardStatus::Done, CardStatus::Held, CardStatus::Failed] {
            assert_eq!(
                hub.report(card("a", status), false),
                Effect::Notify {
                    title: "title a".into(),
                    body: "detail a".into()
                }
            );
        }
        assert!(hub.cards().is_empty());
    }

    #[test]
    fn closed_progress_then_done_notifies_once() {
        let mut hub = CardHub::new();
        hub.report(card("a", CardStatus::Progress { pct: 5 }), true);
        assert!(hub.close("a").is_empty());
        assert_eq!(
            hub.report(card("a", CardStatus::Progress { pct: 50 }), true),
            Effect::None
        );
        assert_eq!(
            hub.report(card("a", CardStatus::Done), true),
            Effect::Notify {
                title: "title a".into(),
                body: "detail a".into()
            }
        );
        let cards = shown(hub.report(card("a", CardStatus::Done), true));
        assert_eq!(ids(&cards), ["a"]);
    }

    #[test]
    fn closed_progress_then_fail_shows_again() {
        let mut hub = CardHub::new();
        hub.report(card("a", CardStatus::Progress { pct: 5 }), true);
        hub.close("a");
        let cards = shown(hub.report(card("a", CardStatus::Failed), true));
        assert_eq!(ids(&cards), ["a"]);
        // Forgotten: progress shows again too.
        let cards = shown(hub.report(card("a", CardStatus::Progress { pct: 1 }), true));
        assert_eq!(ids(&cards), ["a"]);
    }

    #[test]
    fn statuses_and_actions_serialize_tagged() {
        assert_eq!(
            json(&CardStatus::Progress { pct: 5 }),
            serde_json::json!({"state": "progress", "pct": 5})
        );
        assert_eq!(
            json(&CardStatus::Done),
            serde_json::json!({"state": "done"})
        );
        assert_eq!(
            json(&CardStatus::Held),
            serde_json::json!({"state": "held"})
        );
        assert_eq!(
            json(&CardStatus::Failed),
            serde_json::json!({"state": "failed"})
        );
        assert_eq!(
            json(&CardAction::CancelExport { job: 3 }),
            serde_json::json!({"kind": "cancel_export", "job": 3})
        );
        assert_eq!(
            json(&CardAction::SaveAsMp4 { dir: "/r".into() }),
            serde_json::json!({"kind": "save_as_mp4", "dir": "/r"})
        );
        // The page sends an action back as it got it.
        let back: CardAction =
            serde_json::from_value(serde_json::json!({"kind": "paste", "capture": "/c.png"}))
                .unwrap();
        assert_eq!(
            back,
            CardAction::Paste {
                capture: "/c.png".into()
            }
        );
    }

    fn json<T: Serialize>(v: &T) -> serde_json::Value {
        serde_json::to_value(v).unwrap()
    }

    #[test]
    fn edit_round_trips_and_is_labelled_edit() {
        let a = CardAction::Edit {
            file: "/c/a.jpg".into(),
        };
        assert_eq!(
            json(&a),
            serde_json::json!({"kind": "edit", "file": "/c/a.jpg"})
        );
        let back: CardAction =
            serde_json::from_value(serde_json::json!({"kind": "edit", "file": "/c/a.jpg"}))
                .unwrap();
        assert_eq!(back, a);
        assert_eq!(a.label(), "Edit");
        assert_eq!(
            CardAction::OpenInEditor { dir: "/r".into() }.label(),
            "Edit"
        );
    }

    #[test]
    fn a_cards_actions_carry_their_labels() {
        let mut c = card("a", CardStatus::Failed);
        c.actions = vec![CardAction::TryAgain { dir: "/r".into() }];
        let v = json(&c);
        assert_eq!(v["status"], serde_json::json!({"state": "failed"}));
        assert_eq!(v["actions"][0]["kind"], "try_again");
        assert_eq!(v["actions"][0]["dir"], "/r");
        assert!(v["actions"][0]["label"].is_string());
        // Sent back with its label, it reads as the same action.
        let back: CardAction = serde_json::from_value(v["actions"][0].clone()).unwrap();
        assert_eq!(back, c.actions[0]);
    }

    #[test]
    fn held_with_the_setting_off_notifies() {
        let mut hub = CardHub::new();
        assert_eq!(
            hub.report(card("a", CardStatus::Held), false),
            Effect::Notify {
                title: "title a".into(),
                body: "detail a".into()
            }
        );
    }

    #[test]
    fn closing_a_done_card_leaves_a_later_one_alone() {
        let mut hub = CardHub::new();
        hub.report(card("a", CardStatus::Done), true);
        hub.close("a");
        let cards = shown(hub.report(card("a", CardStatus::Progress { pct: 1 }), true));
        assert_eq!(ids(&cards), ["a"]);
    }

    #[test]
    fn clear_drops_every_card() {
        let mut hub = CardHub::new();
        hub.report(card("a", CardStatus::Done), true);
        hub.report(card("b", CardStatus::Progress { pct: 1 }), true);
        hub.close("b");
        hub.clear();
        assert!(hub.cards().is_empty());
        let cards = shown(hub.report(card("b", CardStatus::Progress { pct: 2 }), true));
        assert_eq!(ids(&cards), ["b"]);
    }

    #[test]
    fn place_joins_folder_and_file() {
        assert_eq!(place("Pictures", "Shot.png"), "Pictures · Shot.png");
    }

    #[test]
    fn a_png_gets_a_small_jpeg_data_url() {
        let dir = tempfile::tempdir().unwrap();
        let png = dir.path().join("shot.png");
        image::RgbaImage::from_pixel(400, 200, image::Rgba([10, 20, 30, 255]))
            .save(&png)
            .unwrap();
        let url = thumb_data_url(&png).unwrap();
        let b64 = url.strip_prefix("data:image/jpeg;base64,").unwrap();
        use base64::Engine;
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(b64)
            .unwrap();
        let img = image::load_from_memory(&bytes).unwrap();
        assert_eq!((img.width(), img.height()), (160, 80));
        // A small one keeps its size.
        image::RgbaImage::from_pixel(40, 30, image::Rgba([0, 0, 0, 255]))
            .save(&png)
            .unwrap();
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(&thumb_data_url(&png).unwrap()["data:image/jpeg;base64,".len()..])
            .unwrap();
        assert_eq!(image::load_from_memory(&bytes).unwrap().width(), 40);
    }

    #[test]
    fn video_and_missing_files_get_no_thumb() {
        let dir = tempfile::tempdir().unwrap();
        let mov = dir.path().join("take.mov");
        std::fs::write(&mov, b"not an image").unwrap();
        assert_eq!(thumb_data_url(&mov), None);
        assert_eq!(thumb_data_url(&dir.path().join("gone.png")), None);
    }

    #[test]
    fn expire_forgets_without_closing() {
        let mut hub = CardHub::new();
        hub.report(card("a", CardStatus::Done), true);
        assert!(hub.expire("a").is_empty());
        let cards = shown(hub.report(card("a", CardStatus::Progress { pct: 1 }), true));
        assert_eq!(ids(&cards), ["a"]);
    }

    #[test]
    fn a_new_capture_drops_finished_cards_and_keeps_the_rest() {
        let mut hub = CardHub::new();
        hub.report(card("done", CardStatus::Done), true);
        hub.report(card("failed", CardStatus::Failed), true);
        hub.report(card("held", CardStatus::Held), true);
        hub.report(card("export", CardStatus::Progress { pct: 40 }), true);
        // MAX_CARDS is 3, so "done" went first; report it again as the newest.
        hub.report(card("done", CardStatus::Done), true);
        assert_eq!(ids(&hub.cards()), ["held", "export", "done"]);
        assert_eq!(ids(&hub.drop_finished()), ["held", "export"]);
        let mut hub = CardHub::new();
        hub.report(card("failed", CardStatus::Failed), true);
        hub.report(card("done", CardStatus::Done), true);
        assert_eq!(ids(&hub.drop_finished()), ["failed"]);
        assert_eq!(ids(&hub.cards()), ["failed"]);
    }
}
