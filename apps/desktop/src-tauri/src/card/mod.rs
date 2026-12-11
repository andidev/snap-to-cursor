//! Capture cards: which small corner cards show, and when a system
//! notification stands in. Pure state, no windows.

use std::collections::BTreeSet;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

/// The window title of the card window.
pub const CARD_TITLE: &str = "SnapToCursor Card";

/// The most cards shown at once.
const MAX_CARDS: usize = 3;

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
    /// A screen recording export.
    Recording,
}

/// Where a card's job stands.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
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

/// A button on a card.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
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
    /// The buttons.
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

    /// Hide a card and remember the user closed it.
    pub fn close(&mut self, id: &str) -> Vec<Card> {
        self.closed.insert(id.to_string());
        self.expire(id)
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
    fn expire_forgets_without_closing() {
        let mut hub = CardHub::new();
        hub.report(card("a", CardStatus::Done), true);
        assert!(hub.expire("a").is_empty());
        let cards = shown(hub.report(card("a", CardStatus::Progress { pct: 1 }), true));
        assert_eq!(ids(&cards), ["a"]);
    }
}
