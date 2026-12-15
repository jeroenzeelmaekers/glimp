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
    Previous,
    Timed,
    Text,
    Colour,
    Ruler,
}

impl Mode {
    pub const SHORTCUT_ORDER: [Mode; 10] = [
        Mode::Area,
        Mode::Region,
        Mode::Window,
        Mode::Fullscreen,
        Mode::Scrolling,
        Mode::Previous,
        Mode::Timed,
        Mode::Text,
        Mode::Colour,
        Mode::Ruler,
    ];

    pub fn title(self) -> &'static str {
        match self {
            Mode::Area => "Capture area",
            Mode::Region => "Capture region",
            Mode::Window => "Capture window",
            Mode::Fullscreen => "Capture fullscreen",
            Mode::Scrolling => "Capture scrolling",
            Mode::Previous => "Capture previous area",
            Mode::Timed => "Capture with timer",
            Mode::Text => "Capture text",
            Mode::Colour => "Pick colour",
            Mode::Ruler => "Measure",
        }
    }
}
