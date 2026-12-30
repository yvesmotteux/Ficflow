use std::collections::HashSet;

use super::config::LibraryTab;
use super::format::format_status;
use crate::domain::fanfiction::{Fanfiction, ReadingStatus};
use crate::domain::shelf::Shelf;

/// Which view the user is looking at — drives the header title and the
/// center panel's content + filtering.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub enum View {
    #[default]
    AllFics,
    ByStatus(ReadingStatus),
    Shelf(u64),
    Inbox,
    Subscriptions,
    Tasks,
    Settings,
}

impl View {
    /// Name of the current view. For shelf views we look up the
    /// name from the loaded shelf list; if the shelf disappeared (deleted
    /// behind our back), fall back to a generic label.
    pub fn name(&self, shelves: &[Shelf]) -> String {
        match self {
            View::AllFics => "All Fictions".to_string(),
            View::ByStatus(status) => format_status(status).to_string(),
            View::Shelf(id) => shelves
                .iter()
                .find(|s| s.id == *id)
                .map(|s| s.name.clone())
                .unwrap_or_else(|| "Shelf".to_string()),
            View::Inbox => "Inbox".to_string(),
            View::Subscriptions => "Subscriptions".to_string(),
            View::Tasks => "Tasks".to_string(),
            View::Settings => "Settings".to_string(),
        }
    }

    pub fn header_title(&self, shelves: &[Shelf]) -> String {
        self.name(shelves).to_uppercase()
    }

    /// Whether a given fic should appear in the table when this view is active.
    /// `shelf_members` is consulted only for `View::Shelf(_)` and is expected
    /// to be the cached id-set the app maintains when a shelf view is selected.
    pub fn includes(&self, fic: &Fanfiction, shelf_members: &HashSet<u64>) -> bool {
        match self {
            View::AllFics => true,
            View::ByStatus(status) => fic.reading_status == *status,
            View::Shelf(_) => shelf_members.contains(&fic.id),
            View::Inbox | View::Subscriptions | View::Tasks | View::Settings => false,
        }
    }

    /// True when this view shows the library table at all (vs. a stub page).
    pub fn shows_library(&self) -> bool {
        matches!(self, View::AllFics | View::ByStatus(_) | View::Shelf(_))
    }

    /// Converts to the persistable subset of views, or `None` for `Tasks`
    /// and `Settings`, which aren't "tabs" worth restoring on next launch.
    pub fn tab(&self) -> Option<LibraryTab> {
        match self {
            View::AllFics => Some(LibraryTab::AllFics),
            View::ByStatus(status) => Some(LibraryTab::ByStatus(*status)),
            View::Shelf(id) => Some(LibraryTab::Shelf(*id)),
            View::Inbox | View::Subscriptions | View::Tasks | View::Settings => None,
        }
    }

    /// Resolves a tab against the currently loaded shelves,
    /// falling back to `None` if its shelf id no longer exists
    /// (the shelf was deleted since the config was last saved).
    pub fn from_tab(tab: LibraryTab, shelves: &[Shelf]) -> Option<Self> {
        match tab {
            LibraryTab::Shelf(id) if !shelves.iter().any(|s| s.id == id) => None,
            _ => Some(tab.into()),
        }
    }
}

impl From<LibraryTab> for View {
    fn from(tab: LibraryTab) -> Self {
        match tab {
            LibraryTab::AllFics => View::AllFics,
            LibraryTab::ByStatus(status) => View::ByStatus(status),
            LibraryTab::Shelf(id) => View::Shelf(id),
        }
    }
}
