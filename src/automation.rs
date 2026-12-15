use crate::capture::Mode;
use crate::{hub, platform};

pub const SCHEME: &str = "glimp";

const MODES: [(&str, Mode); 7] = [
    ("area", Mode::Area),
    ("region", Mode::Region),
    ("window", Mode::Window),
    ("fullscreen", Mode::Fullscreen),
    ("scrolling", Mode::Scrolling),
    ("timed", Mode::Timed),
    ("previous", Mode::Previous),
];

pub fn mode_named(name: &str) -> Option<Mode> {
    let name = name.trim();
    MODES
        .iter()
        .find(|(id, _)| id.eq_ignore_ascii_case(name))
        .map(|(_, mode)| *mode)
}

fn mode_id(mode: Mode) -> &'static str {
    MODES.iter().find(|(_, m)| *m == mode).map_or("area", |(id, _)| *id)
}

pub fn capture_url(mode: Mode) -> String {
    format!("{SCHEME}://capture/{}", mode_id(mode))
}

pub fn mode_in_url(url: &str) -> Option<Mode> {
    let (scheme, rest) = url.trim().split_once("://")?;
    if !scheme.eq_ignore_ascii_case(SCHEME) {
        return None;
    }
    let path = rest.split(['?', '#']).next()?.trim_end_matches('/');
    let (action, name) = path.split_once('/')?;
    if !action.eq_ignore_ascii_case("capture") {
        return None;
    }
    mode_named(name)
}

pub fn open_url(url: &str) {
    match mode_in_url(url) {
        Some(mode) => hub::start(mode),
        None => hub::toast_error("Glimp doesn't know that link".into()),
    }
}

pub fn capture_arg(args: &[String]) -> Option<Result<Mode, String>> {
    let at = args.iter().position(|a| a == "--capture")?;
    let name = args.get(at + 1).map_or("", String::as_str);
    Some(mode_named(name).ok_or_else(|| {
        let known: Vec<&str> = MODES.iter().map(|(id, _)| *id).collect();
        format!("unknown capture mode {name:?}: use {}", known.join(", "))
    }))
}

pub fn hand_to_running(mode: Mode) -> bool {
    platform::launch::other_instance_running() && platform::launch::open_url(&capture_url(mode))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_mode_has_a_link_that_reads_back() {
        for (id, mode) in MODES {
            assert_eq!(mode_named(id), Some(mode));
            assert_eq!(mode_in_url(&capture_url(mode)), Some(mode), "{id}");
        }
    }

    #[test]
    fn links_are_read_strictly() {
        assert_eq!(mode_in_url("GLIMP://Capture/Window/"), Some(Mode::Window));
        assert_eq!(mode_in_url("glimp://capture/area?from=raycast"), Some(Mode::Area));
        assert_eq!(mode_in_url("glimp://capture/everything"), None);
        assert_eq!(mode_in_url("glimp://delete/area"), None);
        assert_eq!(mode_in_url("https://capture/area"), None);
        assert_eq!(mode_in_url("glimp://capture"), None);
    }

    #[test]
    fn the_capture_flag_names_a_mode() {
        let args = |a: &[&str]| a.iter().map(ToString::to_string).collect::<Vec<_>>();
        assert_eq!(capture_arg(&args(&["glimp"])), None);
        assert_eq!(
            capture_arg(&args(&["glimp", "--capture", "region"])),
            Some(Ok(Mode::Region))
        );
        assert!(matches!(capture_arg(&args(&["glimp", "--capture"])), Some(Err(_))));
        assert!(matches!(
            capture_arg(&args(&["glimp", "--capture", "pdf"])),
            Some(Err(_))
        ));
    }
}
