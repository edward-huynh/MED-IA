/// An 8-bit RGBA image, straight (non-premultiplied) alpha.
#[derive(Clone)]
pub(crate) struct Raster {
    pub w: u32,
    pub h: u32,
    pub rgba: Vec<u8>,
}

impl Raster {
    pub fn has_alpha(&self) -> bool {
        self.rgba.chunks_exact(4).any(|p| p[3] != 255)
    }

    /// Rec. 601 luma, one byte per pixel.
    pub fn luma(&self) -> Vec<u8> {
        self.rgba
            .chunks_exact(4)
            .map(|p| {
                ((299 * u32::from(p[0]) + 587 * u32::from(p[1]) + 114 * u32::from(p[2]) + 500)
                    / 1000) as u8
            })
            .collect()
    }

    /// Rec. 601 Cb and Cr planes, offset to 0..=255.
    pub fn chroma(&self) -> (Vec<u8>, Vec<u8>) {
        let (mut cb, mut cr) = (
            Vec::with_capacity(self.rgba.len() / 4),
            Vec::with_capacity(self.rgba.len() / 4),
        );
        for p in self.rgba.chunks_exact(4) {
            let (r, g, b) = (i32::from(p[0]), i32::from(p[1]), i32::from(p[2]));
            cb.push((128 + (-169 * r - 331 * g + 500 * b) / 1000).clamp(0, 255) as u8);
            cr.push((128 + (500 * r - 419 * g - 81 * b) / 1000).clamp(0, 255) as u8);
        }
        (cb, cr)
    }

    /// Composite onto an opaque background colour.
    pub fn flatten(&self, bg: [u8; 3]) -> Raster {
        if !self.has_alpha() {
            return self.clone();
        }
        let mut out = Vec::with_capacity(self.rgba.len());
        for p in self.rgba.chunks_exact(4) {
            let a = u32::from(p[3]);
            for c in 0..3 {
                out.push(((u32::from(p[c]) * a + u32::from(bg[c]) * (255 - a) + 127) / 255) as u8);
            }
            out.push(255);
        }
        Raster {
            w: self.w,
            h: self.h,
            rgba: out,
        }
    }

    pub fn alpha(&self) -> Vec<u8> {
        self.rgba.chunks_exact(4).map(|p| p[3]).collect()
    }
}
