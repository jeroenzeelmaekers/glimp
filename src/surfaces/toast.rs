//! A brief confirmation at the top of the screen ("Copied to clipboard"): a small capsule of
//! regular Liquid Glass with body text in the label colour and one symbol, untinted except for an
//! error's red mark. It materializes into place rather than only fading (WWDC25 "Meet Liquid
//! Glass"), and only fades under Reduce Motion.

use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use rune::{Anim, Cx, El, Spring, SpringPair, Transition, col, icon, row, text};

use crate::ui::theme::{Theme, metric, type_};
use crate::hub;
use crate::ui::{self, icons};

pub const SIZE: (f32, f32) = (460.0, 76.0);
const SHOWN_FOR: Duration = Duration::from_millis(1800);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Kind {
    #[default]
    Done,
    Error,
}

#[derive(Default)]
pub struct Toast {
    pub kind: Kind,
    pub text: String,
    /// Which toast this is: each new one mounts afresh, so it materializes again.
    pub shown: u64,
}

static GENERATION: AtomicU64 = AtomicU64::new(0);

/// Show `text` for a moment. Safe to call from any thread; a newer toast replaces an older one.
pub fn show(kind: Kind, text: String) {
    let Some(hub) = hub::get() else { return };
    let generation = GENERATION.fetch_add(1, Ordering::Relaxed) + 1;
    hub.toast.update(move |t, tx| {
        t.kind = kind;
        t.text = text;
        t.shown = generation;
        // Nothing in the toast's window caused this, so ask for its entrance.
        tx.animated();
    });
    hub.toast.fade_in(Duration::from_millis(160));
    // Errors stay up longer: they're read, not glanced at.
    let hold = if kind == Kind::Error { SHOWN_FOR * 2 } else { SHOWN_FOR };
    // On Rune's one timer thread, rather than a thread of its own asleep for each toast.
    let _ = rune::task::spawn_after("glimp.toast", hold, move || {
        if GENERATION.load(Ordering::Relaxed) == generation {
            if let Some(hub) = hub::get() {
                hub.toast.fade_out(Duration::from_millis(220));
            }
        }
    });
}

pub fn view(s: &Toast, cx: &mut Cx<Toast>) -> El {
    let t = Theme::of(cx);
    let (glyph, tint) = match s.kind {
        Kind::Done => (&icons::CHECK, t.label),
        // An error's mark is the one status colour (HIG › Color: sparingly, for status).
        Kind::Error => (&icons::CLOSE, t.red),
    };
    let enter = if t.reduce_motion {
        Transition::opacity()
    } else {
        // About 250 ms with a little bounce: the glass swells into place.
        Transition::scale(0.9).springs(SpringPair::new(Spring::new(0.25, 0.1), Spring::new(0.2, 0.0)))
    };
    let pill = row()
        .key(format!("pill-{}", s.shown))
        .h(metric::CONTROL_XL_H)
        .px(16.0)
        .gap(6.0)
        .center()
        // A replaced toast goes at once; the window's own fade takes the last one away.
        .transition(enter)
        .transition_motion(if t.reduce_motion { Spring::new(0.15, 0.0) } else { Spring::new(0.25, 0.1) }, Anim::INSTANT)
        .child(icon(glyph, 14.0).color(tint))
        .child(text(s.text.as_str()).font(type_::BODY).color(t.label));
    col().key("toast").w_full().h_full().center().child(ui::system_glass(pill, metric::CONTROL_XL_H / 2.0, &t))
}
