pub mod colour;
pub mod file;
pub mod scroll;
pub mod shot;
pub mod watch;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Mode {
    Area,
    Region,
    Window,
    Fullscreen,
    Scrolling,
    Timed,
    Colour,
}

impl Mode {
    pub const SHORTCUT_ORDER: [Mode; 7] = [
        Mode::Area,
        Mode::Region,
        Mode::Window,
        Mode::Fullscreen,
        Mode::Scrolling,
        Mode::Timed,
        Mode::Colour,
    ];

    pub fn title(self) -> &'static str {
        match self {
            Mode::Area => "Capture area",
            Mode::Region => "Capture region",
            Mode::Window => "Capture window",
            Mode::Fullscreen => "Capture fullscreen",
            Mode::Scrolling => "Capture scrolling",
            Mode::Timed => "Capture with timer",
            Mode::Colour => "Pick colour",
        }
    }
}
