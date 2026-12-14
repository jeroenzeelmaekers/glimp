//! Line icons on a 24-unit grid, drawn in the weight and proportions of SF Symbols so they sit
//! naturally beside system text and the system's own toolbar symbols. They take the colour of
//! the element they are placed in: monochrome, as symbols on glass are (HIG › Toolbars).
//!
//! The stroke is SF Symbols' Regular weight. Measured on macOS 27, a Regular `circle` symbol's
//! stroke is 0.084 of its ink diameter at every point size (2.0 of 23.9 at 24 pt); a 1.5-unit
//! stroke on these 17-unit shapes gives 0.081. (1.75 read as Medium, 0.10.) Shapes keep within
//! the same ~17-unit optical box, so every icon reads at the same size in a row.
//!
//! They stay vector paths rather than SF Symbols: Rune has no symbol element, and rasterising
//! `NSImage` symbols per size, scale and colour would lose the tinting these get from their
//! element and tie headless snapshots to AppKit. Native menus (the menu bar item's) do use real
//! SF Symbols; see `tray.rs`.

#![allow(dead_code)]

use rune::Icon;

macro_rules! icons {
    ($($name:ident = $body:expr;)*) => {
        $(pub static $name: Icon = Icon { name: stringify!($name), view: 24.0, body: $body };)*
    };
}

macro_rules! stroke {
    ($d:literal) => {
        concat!(r#"<g fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round">"#, $d, "</g>")
    };
}

icons! {
    // Viewfinder with a crosshair: capture an area.
    AREA = stroke!(r#"<path d="M4 8V6a2 2 0 0 1 2-2h2M16 4h2a2 2 0 0 1 2 2v2M20 16v2a2 2 0 0 1-2 2h-2M8 20H6a2 2 0 0 1-2-2v-2"/><path d="M12 9v6M9 12h6"/>"#);
    // A window with a title bar.
    WINDOW = stroke!(r#"<rect x="3.5" y="5" width="17" height="14" rx="2.5"/><path d="M3.5 9.5h17"/>"#);
    // A display on a stand.
    SCREEN = stroke!(r#"<rect x="3" y="4.5" width="18" height="12" rx="2"/><path d="M9 20h6M12 16.5V20"/>"#);
    RECORD = stroke!(r#"<circle cx="12" cy="12" r="8.5"/><circle cx="12" cy="12" r="3.5" fill="currentColor"/>"#);
    CLOSE = stroke!(r#"<path d="M7 7l10 10M17 7L7 17"/>"#);
    PIN = stroke!(r#"<path d="M9 4h6l-1 6 3 3H7l3-3-1-6zM12 13v7"/>"#);
    PENCIL = stroke!(r#"<path d="M4 20l1-4L16.5 4.5a2.1 2.1 0 0 1 3 3L8 19l-4 1zM14.5 6.5l3 3"/>"#);
    COPY = stroke!(r#"<rect x="8.5" y="8.5" width="11" height="11" rx="2.5"/><path d="M15.5 8.5V7a2.5 2.5 0 0 0-2.5-2.5H7A2.5 2.5 0 0 0 4.5 7v6A2.5 2.5 0 0 0 7 15.5h1.5"/>"#);
    SAVE = stroke!(r#"<path d="M12 4v11M7.5 10.5L12 15l4.5-4.5M5 19.5h14"/>"#);
    ARROW = stroke!(r#"<path d="M5 19L19 5M10 5h9v9"/>"#);
    RECT = stroke!(r#"<rect x="4" y="5.5" width="16" height="13" rx="2"/>"#);
    ELLIPSE = stroke!(r#"<ellipse cx="12" cy="12" rx="8.5" ry="6.5"/>"#);
    LINE = stroke!(r#"<path d="M5 19L19 5"/>"#);
    PEN = stroke!(r#"<path d="M4 17c2-6 4-9 6-9s1 6 3 6 3-5 7-7"/>"#);
    HIGHLIGHT = stroke!(r#"<path d="M9 14l6.5-8.5 3 2.3L12 16.3l-3-2.3zM9 14l-2 4.5 5-2.2M5 20h14"/>"#);
    TYPE = stroke!(r#"<path d="M6 6.5V5h12v1.5M12 5v14M9.5 19h5"/>"#);
    BLUR = stroke!(r#"<path d="M5 5h3v3H5zM10.5 5h3v3h-3zM16 5h3v3h-3zM5 10.5h3v3H5zM10.5 10.5h3v3h-3zM16 10.5h3v3h-3zM5 16h3v3H5zM10.5 16h3v3h-3zM16 16h3v3h-3z" stroke-width="1.25"/>"#);
    DROPLET = stroke!(r#"<path d="M12 3.5c3.2 3.6 6 6.6 6 10a6 6 0 0 1-12 0c0-3.4 2.8-6.4 6-10z"/>"#);
    SPOTLIGHT = stroke!(r#"<rect x="3.5" y="5" width="17" height="14" rx="2.5" stroke-dasharray="2.5 2.5"/><rect x="8" y="9" width="8" height="6" rx="1" fill="currentColor"/>"#);
    FILL = stroke!(r#"<rect x="5" y="5" width="14" height="14" rx="3" fill="currentColor"/>"#);
    TRASH = stroke!(r#"<path d="M5 7h14M10 7V5h4v2M7 7l1 12h8l1-12M10.5 10.5v5M13.5 10.5v5"/>"#);
    SHADOW = stroke!(r#"<rect x="4" y="4" width="12" height="12" rx="2.5"/><path d="M8.5 20H17a3 3 0 0 0 3-3V8.5"/>"#);
    PADDING = stroke!(r#"<rect x="3.5" y="3.5" width="17" height="17" rx="3" stroke-dasharray="2.5 2.5"/><rect x="8" y="8" width="8" height="8" rx="1.5"/>"#);
    COUNTER = stroke!(r#"<circle cx="12" cy="12" r="8.5"/><path d="M10.5 9.5L12.5 8v8"/>"#);
    CROP = stroke!(r#"<path d="M7 3v14h14M3 7h14v14"/>"#);
    UNDO = stroke!(r#"<path d="M8 5L4 9l4 4M4 9h10a5.5 5.5 0 0 1 0 11h-3"/>"#);
    REDO = stroke!(r#"<path d="M16 5l4 4-4 4M20 9H10a5.5 5.5 0 0 0 0 11h3"/>"#);
    // A toothed gear, like the `gearshape` symbol (a ring of rays read as brightness).
    GEAR = stroke!(r#"<path d="M9.44 5.81L10.49 5.47L10.8 3.48H13.2L13.51 5.47L14.57 5.81L15.55 6.32L17.18 5.13L18.87 6.82L17.68 8.45L18.19 9.44L18.53 10.49L20.52 10.8V13.2L18.53 13.51L18.19 14.57L17.68 15.55L18.87 17.18L17.18 18.87L15.55 17.68L14.56 18.19L13.51 18.53L13.2 20.52H10.8L10.49 18.53L9.43 18.19L8.45 17.68L6.82 18.87L5.13 17.18L6.32 15.55L5.81 14.56L5.47 13.51L3.48 13.2V10.8L5.47 10.49L5.81 9.43L6.32 8.45L5.13 6.82L6.82 5.13L8.45 6.32Z"/><circle cx="12" cy="12" r="2.75"/>"#);
    KEYBOARD = stroke!(r#"<rect x="3" y="6.5" width="18" height="11" rx="2.5"/><path d="M7 10.5h.01M10.5 10.5h.01M14 10.5h.01M17.5 10.5h.01M8 14h8"/>"#);
    PHOTO = stroke!(r#"<rect x="3.5" y="5" width="17" height="14" rx="2.5"/><circle cx="9" cy="10" r="1.5"/><path d="M4 17l4.5-4 3.5 3 3-2.5 5 4"/>"#);
    CHECK = stroke!(r#"<path d="M5 12.5l4.5 4.5L19 7.5"/>"#);
    CHEVRON_UP_DOWN = stroke!(r#"<path d="M8 9.5L12 5.5l4 4M8 14.5l4 4 4-4"/>"#);
    SELECT = stroke!(r#"<path d="M6 4l12 8-5.2 1.2L16 19l-2.2 1-3-5.6L6 18V4z"/>"#);
}
