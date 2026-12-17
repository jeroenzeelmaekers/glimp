use rune::El;

use super::{change, footnote, segmented};
use crate::prefs::Prefs;
use crate::ui;
use crate::ui::theme::Theme;

pub(super) fn capture_history(p: &Prefs, t: &Theme) -> El {
    let days = crate::prefs::HISTORY_DAYS.map(|v| (history_choice(v), v == p.history_days));
    ui::section("History", t)
        .child(ui::group(t).child(ui::row("Keep captures for", t).child(segmented(
            "keep-history",
            "Keep captures for",
            &days,
            t,
            |s, i| {
                change(s, |p| p.history_days = crate::prefs::HISTORY_DAYS[i]);
                crate::history::retention_changed();
            },
        ))))
        .child(footnote(
            "Recent Captures in the menu bar lists the latest captures to reopen with their marks still editable, copy, save or delete. They stay on this Mac, in Glimp's cache folder; Off deletes them.",
            t,
        ))
}

fn history_choice(days: u32) -> &'static str {
    match days {
        0 => "Off",
        1 => "1 day",
        7 => "1 week",
        _ => "1 month",
    }
}
