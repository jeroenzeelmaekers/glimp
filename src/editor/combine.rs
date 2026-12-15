use rune::Tx;

use crate::capture::shot::{Format, Shot};
use crate::{hub, platform};

use super::Editor;
use super::annot::{Annotation, Picture, Tool};

const ROOM: f32 = 0.6;

pub fn placement(view: [f32; 4], picture: (f32, f32)) -> [f32; 4] {
    let [vx, vy, vw, vh] = view;
    let k = (vw * ROOM / picture.0).min(vh * ROOM / picture.1).min(1.0);
    let (w, h) = (picture.0 * k, picture.1 * k);
    [vx + (vw - w) / 2.0, vy + (vh - h) / 2.0, w, h]
}

impl Editor {
    pub fn add_picture(&mut self, shot: Shot) {
        if self.shot.is_none() {
            return;
        }
        self.commit_text();
        if self.tool == Tool::Crop {
            self.set_tool(Tool::Select);
        }
        let [x, y, w, h] = placement(self.view_rect(), shot.point_size());
        let mut ann = Annotation::new(Tool::Image, [x, y], [0, 0, 0], 0.0);
        ann.b = [x + w, y + h];
        ann.picture = Some(Picture::new(shot));
        self.place(ann);
        self.selected = Some(self.doc.items.len() - 1);
    }
}

fn add_decoded(bytes: Vec<u8>) {
    std::thread::spawn(move || match platform::image::decode_image(&bytes) {
        Ok(shot) => {
            if let Some(hub) = hub::get() {
                hub.editor.update(move |e, _| e.add_picture(shot));
            }
        }
        Err(err) => hub::toast_error(format!("Couldn't add the image: {err}")),
    });
}

pub fn paste(s: &mut Editor) {
    if s.shot.is_none() {
        return;
    }
    match platform::pasted_image() {
        Some(bytes) => add_decoded(bytes),
        None => hub::toast_error("There's no image on the clipboard".into()),
    }
}

pub fn add_image(s: &mut Editor, tx: &mut Tx) {
    if s.shot.is_none() {
        return;
    }
    let mut extensions: Vec<String> = Format::ALL.iter().map(|f| f.extension().to_string()).collect();
    extensions.extend(["jpeg".into(), "tiff".into(), "gif".into()]);
    let options = rune::FileDialogOptions {
        title: "Add Image".into(),
        directory: Some(hub::prefs().save_dir.clone()),
        filters: vec![("Images".into(), extensions)],
        ..Default::default()
    };
    tx.open_file(options, |_: &mut Editor, result, _: &mut Tx| {
        if let Ok(Some(path)) = result {
            match std::fs::read(&path) {
                Ok(bytes) => add_decoded(bytes),
                Err(err) => hub::toast_error(format!("Couldn't add the image: {err}")),
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_large_picture_is_fitted_into_the_middle_of_the_view() {
        let fitted = placement([0.0, 0.0, 400.0, 300.0], (800.0, 600.0));
        assert!(
            fitted
                .iter()
                .zip([80.0, 60.0, 240.0, 180.0])
                .all(|(a, b)| (a - b).abs() < 1e-3),
            "{fitted:?}"
        );
        assert_eq!(
            placement([100.0, 50.0, 400.0, 300.0], (40.0, 20.0)),
            [280.0, 190.0, 40.0, 20.0],
            "a small one keeps its size inside a crop"
        );
    }
}
