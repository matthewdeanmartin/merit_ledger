//! What the board's own touch screen asks for.
use super::*;

impl App {
    /// Records a practice from the board's own touch menu (Sprint 13):
    /// household trust, no session. Returns the entry id.
    pub fn record_from_board(&self, person: u32, kind: &str) -> Result<u32, ApiError> {
        let input = EntryInput {
            person,
            kind: kind.into(),
            ..Default::default()
        };
        self.mutate(|inner| inner.state.record(Actor::Board, &input, wall()))
    }

    /// Who the board's touch menu can record for: everyone active, by name.
    pub fn board_people(&self) -> Vec<crate::screen::ui::Person> {
        let mut people: Vec<crate::screen::ui::Person> = self
            .lock()
            .state
            .people
            .iter()
            .filter(|p| !p.disabled)
            .map(|p| crate::screen::ui::Person {
                id: p.id,
                name: p.display_name.clone(),
            })
            .collect();
        people.sort_by_key(|p| p.name.to_lowercase());
        people
    }

    /// The touch menu's undo: only an entry the board itself recorded in
    /// the last minute.
    pub fn undo_from_board(&self, entry: u32) -> Result<(), ApiError> {
        let now = wall().unwrap_or(0);
        self.mutate(|inner| {
            let fresh = inner.state.entries.iter().any(|e| {
                e.id == entry && e.recorded_by == 0 && now.saturating_sub(e.created) <= 60
            });
            if !fresh {
                return Err(ApiError::new(409, "too_late", "Too late to undo that here"));
            }
            // Checked above; `delete_entry` refuses id 0 as a viewer, rightly.
            inner.state.entries.retain(|e| e.id != entry);
            Ok(())
        })
    }

    /// The touch menu's call to practice: everyone, from "the board".
    pub fn call_from_board(&self) -> Result<usize, ApiError> {
        let now = wall().ok_or_else(crate::ledger::clock_not_set)?;
        let input = CallInput {
            message: String::new(),
            when: "now".into(),
            to: Vec::new(),
        };
        self.mutate(|inner| inner.state.call_to_service(Actor::Board, &input, now))
    }

    /// The board saw a touch (for calibrating the flips on the admin page).
    pub fn note_touch(&self, raw: (i32, i32), on_screen: (i32, i32)) {
        self.lock().state.screen.last_touch = format!(
            "raw {},{} → screen {},{}",
            raw.0, raw.1, on_screen.0, on_screen.1
        );
    }

    /// A kind's display name (the touch menu's "Recorded" message).
    pub fn kind_name(&self, key: &str) -> String {
        self.lock()
            .state
            .kind(key)
            .map_or_else(|| key.to_string(), |k| k.name)
    }
}
