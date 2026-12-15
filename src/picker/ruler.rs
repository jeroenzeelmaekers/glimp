pub const MARGIN: f32 = 32.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ruler {
    pub a: [f32; 2],
    pub b: [f32; 2],
    pub done: bool,
}

impl Ruler {
    pub fn new(a: [f32; 2]) -> Ruler {
        Ruler { a, b: a, done: false }
    }

    pub fn reach(&mut self, p: [f32; 2]) {
        let (dx, dy) = (p[0] - self.a[0], p[1] - self.a[1]);
        self.b = if dx.abs() >= dy.abs() {
            [p[0], self.a[1]]
        } else {
            [self.a[0], p[1]]
        };
    }

    pub fn length(&self) -> f32 {
        (self.b[0] - self.a[0]).abs() + (self.b[1] - self.a[1]).abs()
    }

    pub fn horizontal(&self) -> bool {
        self.a[1] == self.b[1]
    }

    pub fn label(&self) -> String {
        format!("{} pt", self.length().round() as i32)
    }

    pub fn span(&self) -> [f32; 4] {
        let (x0, y0) = (self.a[0].min(self.b[0]), self.a[1].min(self.b[1]));
        [x0, y0, (self.b[0] - self.a[0]).abs(), (self.b[1] - self.a[1]).abs()]
    }

    pub fn stamp_area(&self, (bw, bh): (f32, f32)) -> [f32; 4] {
        let [x, y, w, h] = self.span();
        let (x0, y0) = ((x - MARGIN).max(0.0), (y - MARGIN).max(0.0));
        let (x1, y1) = ((x + w + MARGIN).min(bw), (y + h + MARGIN).min(bh));
        [x0, y0, x1 - x0, y1 - y0]
    }

    pub fn within(&self, [x, y, ..]: [f32; 4]) -> [[f32; 2]; 2] {
        [[self.a[0] - x, self.a[1] - y], [self.b[0] - x, self.b[1] - y]]
    }
}
