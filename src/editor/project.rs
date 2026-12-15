use std::path::PathBuf;

use rune::Tx;

use crate::capture::shot::{Format, Shot};
use crate::{hub, platform};

use super::annot::{Annotation, Look, Picture, Tool};
use super::render::Backdrop;
use super::{Doc, Editor, folder_name};

pub const EXTENSION: &str = "glimp";
const MAGIC: &str = "GLIMP 1";

fn tool_id(tool: Tool) -> &'static str {
    match tool {
        Tool::Select => "select",
        Tool::Crop => "crop",
        Tool::Arrow => "arrow",
        Tool::Line => "line",
        Tool::Rect => "rect",
        Tool::Ellipse => "ellipse",
        Tool::Pen => "pen",
        Tool::Highlight => "highlight",
        Tool::Text => "text",
        Tool::Counter => "counter",
        Tool::Pixelate => "pixelate",
        Tool::Blur => "blur",
        Tool::Spotlight => "spotlight",
        Tool::Image => "image",
    }
}

fn look_id(look: Look) -> &'static str {
    match look {
        Look::Plain => "plain",
        Look::Label => "label",
        Look::Card => "card",
    }
}

fn pair(p: [f32; 2]) -> String {
    format!("{},{}", p[0], p[1])
}

fn escape(text: &str) -> String {
    text.replace('\\', "\\\\").replace('\n', "\\n")
}

fn unescape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('n') => out.push('\n'),
            Some(other) => out.push(other),
            None => out.push('\\'),
        }
    }
    out
}

const BASE64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

fn base64(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let n = chunk
            .iter()
            .enumerate()
            .fold(0u32, |n, (i, b)| n | (*b as u32) << (16 - 8 * i));
        for i in 0..4 {
            out.push(if i <= chunk.len() {
                BASE64[(n >> (18 - 6 * i) & 63) as usize] as char
            } else {
                '='
            });
        }
    }
    out
}

fn unbase64(text: &str) -> Result<Vec<u8>, String> {
    let mut out = Vec::with_capacity(text.len() / 4 * 3);
    for chunk in text.as_bytes().chunks(4) {
        let mut n = 0u32;
        let mut kept = 0;
        for (i, c) in chunk.iter().enumerate() {
            if *c == b'=' {
                break;
            }
            let v = BASE64.iter().position(|b| b == c).ok_or("a picture is damaged")?;
            n |= (v as u32) << (18 - 6 * i);
            kept = i;
        }
        out.extend((0..kept).map(|i| (n >> (16 - 8 * i)) as u8));
    }
    Ok(out)
}

fn picture_field(picture: &Picture) -> Result<String, String> {
    let png = platform::image::encode_image(&picture.shot, Format::Png)?;
    Ok(format!(
        " picture={}:{}:{}",
        picture.shot.scale,
        u8::from(picture.shot.opaque),
        base64(&png)
    ))
}

fn parse_picture(value: &str) -> Result<Picture, String> {
    let mut parts = value.splitn(3, ':');
    let (Some(scale), Some(opaque), Some(data)) = (parts.next(), parts.next(), parts.next()) else {
        return Err("a picture is damaged".into());
    };
    let mut shot = platform::image::decode_image(&unbase64(data)?)?;
    shot.scale = number::<f32>(scale)?.max(0.01);
    shot.opaque = opaque == "1";
    Ok(Picture::new(shot))
}

fn item_line(a: &Annotation) -> Result<String, String> {
    let mut line = format!(
        "item {} a={} b={} color={:02x}{:02x}{:02x} width={} filled={} number={} look={}",
        tool_id(a.tool),
        pair(a.a),
        pair(a.b),
        a.color[0],
        a.color[1],
        a.color[2],
        a.width,
        u8::from(a.filled),
        a.number,
        look_id(a.look),
    );
    if let Some(bend) = a.bend {
        line.push_str(&format!(" bend={}", pair(bend)));
    }
    if !a.points.is_empty() {
        let points: Vec<String> = a.points.iter().map(|p| pair(*p)).collect();
        line.push_str(&format!(" points={}", points.join(";")));
    }
    if let Some(picture) = &a.picture {
        line.push_str(&picture_field(picture)?);
    }
    if !a.text.is_empty() {
        line.push_str(&format!(" text={}", escape(&a.text)));
    }
    Ok(line)
}

pub fn encode(shot: &Shot, doc: &Doc) -> Result<Vec<u8>, String> {
    let png = platform::image::encode_image(shot, Format::Png)?;
    let mut head = format!("{MAGIC}\nscale {}\nopaque {}\n", shot.scale, u8::from(shot.opaque));
    if let Some([x, y, w, h]) = doc.crop {
        head.push_str(&format!("crop {x} {y} {w} {h}\n"));
    }
    if let Some(b) = doc.backdrop {
        head.push_str(&format!(
            "backdrop {} {} {} {}\n",
            b.preset,
            b.padding,
            b.radius,
            u8::from(b.shadow)
        ));
    }
    for a in &doc.items {
        head.push_str(&item_line(a)?);
        head.push('\n');
    }
    head.push_str(&format!("png {}\n", png.len()));
    let mut out = head.into_bytes();
    out.extend_from_slice(&png);
    Ok(out)
}

fn number<T: std::str::FromStr>(s: &str) -> Result<T, String> {
    s.parse().map_err(|_| format!("“{s}” is not a number"))
}

fn parse_pair(s: &str) -> Result<[f32; 2], String> {
    let (x, y) = s.split_once(',').ok_or_else(|| format!("“{s}” is not a point"))?;
    Ok([number(x)?, number(y)?])
}

fn parse_item(rest: &str) -> Result<Annotation, String> {
    let (fields, text) = match rest.split_once(" text=") {
        Some((fields, text)) => (fields, unescape(text)),
        None => (rest, String::new()),
    };
    let mut words = fields.split(' ');
    let id = words.next().unwrap_or_default();
    let tool = Tool::ALL
        .into_iter()
        .chain([Tool::Image])
        .find(|t| tool_id(*t) == id)
        .ok_or_else(|| format!("unknown mark “{id}”"))?;
    let mut ann = Annotation::new(tool, [0.0, 0.0], [0, 0, 0], 4.0);
    ann.points.clear();
    ann.text = text;
    for word in words.filter(|w| !w.is_empty()) {
        let (key, value) = word.split_once('=').ok_or_else(|| format!("“{word}” has no value"))?;
        match key {
            "a" => ann.a = parse_pair(value)?,
            "b" => ann.b = parse_pair(value)?,
            "bend" => ann.bend = Some(parse_pair(value)?),
            "width" => ann.width = number(value)?,
            "number" => ann.number = number(value)?,
            "filled" => ann.filled = value == "1",
            "look" => ann.look = Look::ALL.into_iter().find(|l| look_id(*l) == value).unwrap_or_default(),
            "color" => {
                let v = u32::from_str_radix(value, 16).map_err(|_| format!("“{value}” is not a colour"))?;
                ann.color = [(v >> 16) as u8, (v >> 8) as u8, v as u8];
            }
            "points" => {
                ann.points = value.split(';').map(parse_pair).collect::<Result<_, _>>()?;
            }
            "picture" => ann.picture = Some(parse_picture(value)?),
            _ => {}
        }
    }
    Ok(ann)
}

pub fn decode(bytes: &[u8]) -> Result<(Shot, Doc), String> {
    let mut doc = Doc::default();
    let (mut scale, mut opaque) = (1.0f32, true);
    let mut at = 0;
    let mut first = true;
    loop {
        let end = bytes[at..]
            .iter()
            .position(|b| *b == b'\n')
            .ok_or("the project ends before its image")?;
        let line = std::str::from_utf8(&bytes[at..at + end]).map_err(|_| "the project's text is damaged")?;
        at += end + 1;
        if first {
            if line != MAGIC {
                return Err("not a Glimp project, or one from a newer Glimp".into());
            }
            first = false;
            continue;
        }
        let (key, rest) = line.split_once(' ').unwrap_or((line, ""));
        let values: Vec<&str> = rest.split(' ').collect();
        match key {
            "scale" => scale = number(rest)?,
            "opaque" => opaque = rest == "1",
            "crop" if values.len() == 4 => {
                doc.crop = Some([
                    number(values[0])?,
                    number(values[1])?,
                    number(values[2])?,
                    number(values[3])?,
                ])
            }
            "backdrop" if values.len() == 4 => {
                doc.backdrop = Some(Backdrop {
                    preset: number(values[0])?,
                    padding: number(values[1])?,
                    radius: number(values[2])?,
                    shadow: values[3] == "1",
                })
            }
            "item" => doc.items.push(parse_item(rest)?),
            "png" => {
                let len: usize = number(rest)?;
                let png = bytes.get(at..at + len).ok_or("the project's image is cut short")?;
                let mut shot = platform::image::decode_image(png)?;
                shot.scale = if scale > 0.0 { scale } else { 1.0 };
                shot.opaque = opaque;
                return Ok((shot, doc));
            }
            _ => {}
        }
    }
}

pub fn is_project(bytes: &[u8]) -> bool {
    bytes.starts_with(MAGIC.as_bytes())
}

pub fn read_any(bytes: &[u8]) -> Result<(Shot, Option<Doc>), String> {
    if is_project(bytes) {
        decode(bytes).map(|(shot, doc)| (shot, Some(doc)))
    } else {
        platform::image::decode_image(bytes).map(|shot| (shot, None))
    }
}

impl Editor {
    pub fn restore_doc(&mut self, doc: Doc) {
        self.doc = doc;
        self.undo_stack.clear();
        self.redo_stack.clear();
        self.patches.clear();
        self.sync();
    }
}

fn write_project(shot: Shot, doc: Doc, path: PathBuf) {
    std::thread::spawn(move || {
        match encode(&shot, &doc).and_then(|bytes| std::fs::write(&path, bytes).map_err(|e| e.to_string())) {
            Ok(()) => hub::toast_done(format!(
                "Saved project to {}",
                path.parent().map_or_else(String::new, folder_name)
            )),
            Err(err) => hub::toast_error(format!("Couldn't save the project: {err}")),
        }
    });
}

pub fn save_project(s: &mut Editor, tx: &mut Tx) {
    s.commit_text();
    if s.shot.is_none() {
        return;
    }
    let options = rune::FileDialogOptions {
        title: "Save Project".into(),
        directory: Some(hub::prefs().save_dir.clone()),
        file_name: Some(format!("{}.{EXTENSION}", s.title)),
        filters: vec![("Glimp project".into(), vec![EXTENSION.into()])],
        ..Default::default()
    };
    tx.save_file(options, |s: &mut Editor, result, _: &mut Tx| {
        if let (Ok(Some(path)), Some((shot, doc))) = (result, s.snapshot()) {
            write_project(shot, doc, path);
        }
    });
}

pub fn open(_: &mut Editor, tx: &mut Tx) {
    let mut extensions: Vec<String> = Format::ALL.iter().map(|f| f.extension().to_string()).collect();
    extensions.extend(["jpeg".into(), "tiff".into(), "gif".into(), EXTENSION.into()]);
    let options = rune::FileDialogOptions {
        title: "Open".into(),
        directory: Some(hub::prefs().save_dir.clone()),
        filters: vec![("Images and Glimp projects".into(), extensions)],
        ..Default::default()
    };
    tx.open_file(options, |_: &mut Editor, result, _: &mut Tx| {
        if let Ok(Some(path)) = result {
            hub::open_image_at(path);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> (Shot, Doc) {
        let px: Vec<u8> = (0..8 * 6).flat_map(|i| [i as u8 * 5, 40, 200, 255]).collect();
        let mut shot = Shot::new(8, 6, px, 2.0);
        shot.opaque = true;
        let mut arrow = Annotation::new(Tool::Arrow, [0.5, 1.25], [255, 59, 48], 4.0);
        arrow.b = [3.0, 2.0];
        arrow.bend = Some([1.0, 2.5]);
        let mut pen = Annotation::new(Tool::Pen, [1.0, 1.0], [0, 122, 255], 2.0);
        pen.points = vec![[1.0, 1.0], [2.0, 2.5], [3.0, 1.0]];
        let mut note = Annotation::new(Tool::Text, [0.0, 0.0], [255, 255, 255], 7.0);
        note.text = "a = b\nback\\slash text=".into();
        note.look = Look::Card;
        let mut badge = Annotation::new(Tool::Counter, [2.0, 2.0], [0, 0, 0], 4.0);
        badge.number = 7;
        let mut shape = Annotation::new(Tool::Rect, [0.0, 0.0], [52, 199, 89], 4.0);
        shape.b = [4.0, 3.0];
        shape.filled = true;
        let doc = Doc {
            items: vec![arrow, pen, note, badge, shape],
            crop: Some([0.5, 0.5, 3.0, 2.0]),
            backdrop: Some(Backdrop {
                preset: 3,
                ..Backdrop::default()
            }),
        };
        (shot, doc)
    }

    #[test]
    fn a_project_round_trips_its_image_and_marks() {
        let (shot, doc) = sample();
        let bytes = encode(&shot, &doc).unwrap();
        assert!(is_project(&bytes));
        let (back, read) = decode(&bytes).unwrap();
        assert_eq!(read, doc);
        assert_eq!((back.width, back.height, back.scale, back.opaque), (8, 6, 2.0, true));
        assert_eq!(&back.rgba[..], &shot.rgba[..], "the image is kept losslessly");
    }

    #[test]
    fn base64_round_trips_every_length() {
        for len in 0..10 {
            let bytes: Vec<u8> = (0..len).map(|i| (i * 37 + 200) as u8).collect();
            assert_eq!(unbase64(&base64(&bytes)).unwrap(), bytes, "{len}");
        }
        assert_eq!(base64(b"Man"), "TWFu");
        assert_eq!(base64(b"Ma"), "TWE=");
    }

    #[test]
    fn an_added_picture_keeps_its_pixels() {
        let (shot, mut doc) = sample();
        let mut added = Annotation::new(Tool::Image, [1.0, 1.0], [0, 0, 0], 0.0);
        added.b = [4.0, 3.0];
        added.picture = Some(Picture::new(Shot::new(3, 2, [255, 0, 0, 255].repeat(6), 2.0)));
        doc.items.push(added);
        let (_, read) = decode(&encode(&shot, &doc).unwrap()).unwrap();
        assert_eq!(read.items[5].rect(), doc.items[5].rect());
        let (a, b) = (
            read.items[5].picture.as_ref().unwrap(),
            doc.items[5].picture.as_ref().unwrap(),
        );
        assert_eq!(
            (a.shot.width, a.shot.scale, &a.shot.rgba[..]),
            (3, 2.0, &b.shot.rgba[..])
        );
    }

    #[test]
    fn the_header_is_plain_text() {
        let (shot, doc) = sample();
        let bytes = encode(&shot, &doc).unwrap();
        let text = String::from_utf8_lossy(&bytes[..200]);
        assert!(
            text.starts_with("GLIMP 1\nscale 2\nopaque 1\ncrop 0.5 0.5 3 2\n"),
            "{text}"
        );
        assert!(
            text.contains("item arrow a=0.5,1.25 b=3,2 color=ff3b30 width=4"),
            "{text}"
        );
    }

    #[test]
    fn broken_projects_are_refused() {
        let (shot, doc) = sample();
        let bytes = encode(&shot, &doc).unwrap();
        assert!(decode(&bytes[..bytes.len() - 10]).is_err(), "cut short");
        assert!(decode(b"GLIMP 9\npng 0\n").is_err(), "a newer format");
        assert!(decode(b"GLIMP 1\nitem kite a=0,0\npng 0\n").is_err());
        assert!(read_any(b"neither").is_err());
    }

    #[test]
    fn a_reopened_project_starts_a_fresh_history() {
        let (shot, doc) = sample();
        let mut e = super::super::init();
        e.load(shot);
        e.restore_doc(doc.clone());
        assert_eq!(e.doc, doc);
        assert!(e.undo_stack.is_empty() && e.patches.len() == doc.items.len());
    }

    #[test]
    fn a_plain_image_opens_without_marks() {
        let (shot, _) = sample();
        let png = platform::image::encode_image(&shot, Format::Png).unwrap();
        let (back, doc) = read_any(&png).unwrap();
        assert_eq!((back.width, doc), (8, None));
    }
}
