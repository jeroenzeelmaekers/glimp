//! Captured pixels: the image type every other part passes around and writing it to a file,
//! the live look at the displays that makes a pick's capture instant, and joining the frames
//! of a scrolling capture.

pub mod file;
pub mod scroll;
pub mod shot;
pub mod watch;

/// What a capture takes, and how it is picked.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Mode {
    /// Drag an area; it's captured the moment the drag ends.
    Area,
    /// Drag a region, then adjust it: its edges snap, can be dragged and nudged, and padding
    /// can be added, before Return or the Capture button takes it.
    Region,
    /// Capture the window that is clicked.
    Window,
    /// Capture the whole display under the pointer.
    Fullscreen,
    /// Pick a region as `Region` does, then capture it as it is scrolled, joined into one
    /// tall image.
    Scrolling,
}

impl Mode {
    /// The modes that have a global shortcut, in the order Settings lists them.
    pub const SHORTCUT_ORDER: [Mode; 5] = [Mode::Area, Mode::Region, Mode::Window, Mode::Fullscreen, Mode::Scrolling];

    pub fn title(self) -> &'static str {
        match self {
            Mode::Area => "Capture area",
            Mode::Region => "Capture region",
            Mode::Window => "Capture window",
            Mode::Fullscreen => "Capture fullscreen",
            Mode::Scrolling => "Capture scrolling",
        }
    }
}
