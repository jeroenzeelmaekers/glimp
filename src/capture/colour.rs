use super::shot::Shot;

pub fn average(shot: &Shot) -> [u8; 3] {
    let (mut sum, mut weight) = ([0u64; 3], 0u64);
    for px in shot.rgba.as_chunks::<4>().0 {
        let a = px[3] as u64;
        for (total, c) in sum.iter_mut().zip(&px[..3]) {
            *total += *c as u64 * a;
        }
        weight += a;
    }
    if weight == 0 {
        return [0; 3];
    }
    sum.map(|total| ((total + weight / 2) / weight) as u8)
}

pub fn hex([r, g, b]: [u8; 3]) -> String {
    format!("#{r:02X}{g:02X}{b:02X}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_average_weighs_every_pixel_by_its_coverage() {
        let shot = Shot::new(2, 1, vec![255, 0, 0, 255, 0, 0, 255, 255], 1.0);
        assert_eq!(average(&shot), [128, 0, 128]);
        let half = Shot::new(2, 1, vec![255, 255, 255, 255, 0, 0, 0, 0], 1.0);
        assert_eq!(average(&half), [255, 255, 255], "a transparent pixel adds nothing");
        assert_eq!(average(&Shot::new(1, 1, vec![0; 4], 1.0)), [0, 0, 0]);
    }

    #[test]
    fn colours_are_written_as_hex() {
        assert_eq!(hex([30, 144, 255]), "#1E90FF");
        assert_eq!(hex([0, 0, 0]), "#000000");
    }
}
