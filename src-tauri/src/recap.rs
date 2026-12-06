//! Listening recap: what was played most, from the plays counted by the player. Stays on this computer.

use tauri::State;

use crate::db::Recap;
use crate::state::AppState;

/// Songs, artists and albums shown per list.
const TOP: usize = 10;

/// `recent_since` and `year_since` are unix seconds the interface works out in local time
/// (30 days ago, and January 1 of this year).
#[tauri::command(async)]
pub fn recap_stats(recent_since: i64, year_since: i64, state: State<'_, AppState>) -> Result<Recap, String> {
    state.db().recap(recent_since, year_since, TOP).map_err(|e| e.to_string())
}
