use std::sync::Arc;

use crate::platform::text::{Line, Word};
use crate::{hub, platform};

use super::Editor;
use super::annot::{self, Annotation, PALETTE, Tool, WIDTHS};

const MARGIN: f32 = 2.0;
const KEY_PREFIXES: [&str; 12] = [
    "sk-",
    "sk_",
    "pk_",
    "rk_",
    "ghp_",
    "gho_",
    "ghs_",
    "github_pat_",
    "xoxb-",
    "xoxp-",
    "AKIA",
    "AIza",
];

fn trimmed(word: &str) -> &str {
    word.trim_matches(|c: char| {
        matches!(
            c,
            '(' | ')' | '[' | ']' | '<' | '>' | '"' | '\'' | ',' | ';' | ':' | '.'
        )
    })
}

fn is_email(word: &str) -> bool {
    let Some((local, domain)) = word.split_once('@') else {
        return false;
    };
    !local.is_empty()
        && domain
            .split_once('.')
            .is_some_and(|(host, tld)| !host.is_empty() && tld.len() >= 2)
        && !domain.contains('@')
}

fn passes_luhn(digits: &[u32]) -> bool {
    let sum: u32 = digits
        .iter()
        .rev()
        .enumerate()
        .map(|(i, d)| {
            if i % 2 == 1 {
                if d * 2 > 9 { d * 2 - 9 } else { d * 2 }
            } else {
                *d
            }
        })
        .sum();
    sum.is_multiple_of(10)
}

fn is_card(word: &str) -> bool {
    let digits: Vec<u32> = word.chars().filter_map(|c| c.to_digit(10)).collect();
    word.chars().all(|c| c.is_ascii_digit() || c == '-') && (13..=19).contains(&digits.len()) && passes_luhn(&digits)
}

fn is_key(word: &str) -> bool {
    let tokenish = word.chars().all(|c| c.is_ascii_alphanumeric() || "-_+/=.".contains(c));
    if !tokenish {
        return false;
    }
    if KEY_PREFIXES.iter().any(|p| word.starts_with(p)) && word.len() >= 16 {
        return true;
    }
    if word.starts_with("eyJ") && word.matches('.').count() == 2 {
        return true;
    }
    let hex = word.chars().all(|c| c.is_ascii_hexdigit());
    let switches = word
        .as_bytes()
        .windows(2)
        .filter(|p| {
            p[0].is_ascii_alphabetic() && p[1].is_ascii_digit() || p[0].is_ascii_digit() && p[1].is_ascii_alphabetic()
        })
        .count();
    (hex && word.len() >= 32) || (word.len() >= 20 && switches >= 4)
}

pub fn sensitive(word: &str) -> bool {
    let word = trimmed(word);
    is_email(word) || is_card(word) || is_key(word)
}

fn padded([x, y, w, h]: [f32; 4]) -> [f32; 4] {
    [x - MARGIN, y - MARGIN, w + 2.0 * MARGIN, h + 2.0 * MARGIN]
}

fn union(a: [f32; 4], b: [f32; 4]) -> [f32; 4] {
    let (x0, y0) = (a[0].min(b[0]), a[1].min(b[1]));
    let (x1, y1) = ((a[0] + a[2]).max(b[0] + b[2]), (a[1] + a[3]).max(b[1] + b[3]));
    [x0, y0, x1 - x0, y1 - y0]
}

fn centre_in([x, y, w, h]: [f32; 4], area: [f32; 4]) -> bool {
    let (cx, cy) = (x + w / 2.0, y + h / 2.0);
    cx >= area[0] && cx <= area[0] + area[2] && cy >= area[1] && cy <= area[1] + area[3]
}

pub fn boxes(lines: &[Line], area: Option<[f32; 4]>) -> Vec<[f32; 4]> {
    let mut out = Vec::new();
    for line in lines {
        match area {
            Some(area) => {
                let words: Vec<&Word> = line.words.iter().filter(|w| centre_in(w.rect, area)).collect();
                if let Some(first) = words.first() {
                    out.push(padded(words.iter().fold(first.rect, |acc, w| union(acc, w.rect))));
                }
            }
            None => out.extend(line.words.iter().filter(|w| sensitive(&w.text)).map(|w| padded(w.rect))),
        }
    }
    out
}

pub fn shifted(lines: &mut [Line], d: [f32; 2]) {
    for line in lines {
        for r in std::iter::once(&mut line.rect).chain(line.words.iter_mut().map(|w| &mut w.rect)) {
            r[0] += d[0];
            r[1] += d[1];
        }
    }
}

impl Editor {
    pub(super) fn cover(&mut self, tool: Tool, rects: &[[f32; 4]]) -> usize {
        if rects.is_empty() {
            return 0;
        }
        self.checkpoint();
        for r in rects {
            let mut ann = Annotation::new(tool, [r[0], r[1]], PALETTE[self.color].1, WIDTHS[self.width]);
            ann.b = [r[0] + r[2], r[1] + r[3]];
            self.doc.items.push(ann);
        }
        self.sync();
        rects.len()
    }

    pub fn redact_tool(&self) -> Tool {
        if matches!(self.tool, Tool::Pixelate | Tool::Blur) {
            self.tool
        } else {
            Tool::Pixelate
        }
    }

    pub fn find_text(&mut self, tool: Tool, area: Option<[f32; 4]>) {
        let Some(shot) = self.shot.clone() else { return };
        if self.scanning {
            return;
        }
        let region = match area {
            Some(a) => match annot::pixel_rect(&shot, a) {
                Some(r) => Some(r),
                None => return,
            },
            None => None,
        };
        self.scanning = true;
        std::thread::spawn(move || {
            let piece = region.map_or_else(|| shot.clone(), |r| shot.crop(r));
            let offset = region.map_or([0.0, 0.0], |r| [r[0] as f32 / shot.scale, r[1] as f32 / shot.scale]);
            let found = platform::text::recognize(&piece).map(|mut lines| {
                shifted(&mut lines, offset);
                boxes(&lines, area)
            });
            let Some(hub) = hub::get() else { return };
            hub.editor.update(move |e, _| {
                e.scanning = false;
                let same = e.shot.as_ref().is_some_and(|s| Arc::ptr_eq(&s.rgba, &shot.rgba));
                match found {
                    Ok(_) if !same => {}
                    Ok(rects) => match (e.cover(tool, &rects), area) {
                        (0, Some(_)) => hub::toast_error("No text found in that area".into()),
                        (0, None) => hub::toast_done("Nothing sensitive found".into()),
                        (n, None) => hub::toast_done(format!("Redacted {n} item{}", if n == 1 { "" } else { "s" })),
                        _ => {}
                    },
                    Err(err) => hub::toast_error(format!("Couldn't read the text: {err}")),
                }
            });
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spots_emails_keys_and_card_numbers() {
        for yes in [
            "jane.doe@example.com",
            "<ops@glimp.dev>,",
            "sk-proj-4f9aZk2LmQ8rT1vX",
            "ghp_16C7e42F292c6912E7710c838347Ae178B4a",
            "AKIAIOSFODNN7EXAMPLE",
            "eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxIn0.dozjgNryP4J3jVmNHl0w5N_XgL0n3I9PlFUP0THsR8U",
            "4111111111111111",
            "4111-1111-1111-1111",
            "d41d8cd98f00b204e9800998ecf8427e",
            "Zm9vYmFyYmF6cXV4MTIzNDU2Nzg5",
        ] {
            assert!(sensitive(yes), "{yes}");
        }
        for no in [
            "hello",
            "@handle",
            "user@localhost",
            "2026-12-15",
            "4111111111111112",
            "internationalization",
            "https://example.com/docs",
            "screenshot-2026-12-15-at-10.42.png",
        ] {
            assert!(!sensitive(no), "{no}");
        }
    }

    fn word(text: &str, x: f32) -> Word {
        Word {
            text: text.into(),
            rect: [x, 10.0, 40.0, 12.0],
        }
    }

    fn sample() -> Vec<Line> {
        vec![Line {
            text: "mail me@x.io now".into(),
            rect: [0.0, 10.0, 140.0, 12.0],
            words: vec![word("mail", 0.0), word("me@x.io", 50.0), word("now", 100.0)],
        }]
    }

    #[test]
    fn an_area_covers_its_words_as_one_band_per_line() {
        let rects = boxes(&sample(), Some([30.0, 0.0, 200.0, 40.0]));
        assert_eq!(
            rects,
            [[48.0, 8.0, 94.0, 16.0]],
            "from the second word to the last, padded"
        );
        assert!(boxes(&sample(), Some([0.0, 100.0, 50.0, 50.0])).is_empty());
    }

    #[test]
    fn the_sensitive_pass_covers_only_what_matches() {
        assert_eq!(boxes(&sample(), None), [[48.0, 8.0, 44.0, 16.0]]);
        let mut lines = sample();
        shifted(&mut lines, [5.0, 5.0]);
        assert_eq!(lines[0].words[1].rect, [55.0, 15.0, 40.0, 12.0]);
    }
}
