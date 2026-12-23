//! Height maps as 16-bit grey pictures, the way landscapes go from one program to another.

use crate::noise::lerp;
use mote_core::glam::DVec2;

/// Heights in metres on `wide` x `high` points that cover the whole land, the first row at its -z edge.
#[derive(Clone, Debug, PartialEq)]
pub struct HeightMap {
    pub wide: usize,
    pub high: usize,
    pub metres: Vec<f32>,
}

impl HeightMap {
    /// Read a PNG: black is `low` metres, white is `high`. Of colored pictures the red part counts.
    pub fn from_png(bytes: &[u8], low: f32, high: f32) -> Result<HeightMap, String> {
        let mut d = png::Decoder::new(std::io::Cursor::new(bytes));
        // Palettes and fewer than 8 bits become 8; 16 bits stay.
        d.set_transformations(png::Transformations::EXPAND);
        let mut r = d.read_info().map_err(|e| e.to_string())?;
        let mut data = vec![0; r.output_buffer_size().ok_or("the picture is too large")?];
        let i = r.next_frame(&mut data).map_err(|e| e.to_string())?;
        let (wide, tall) = (i.width as usize, i.height as usize);
        if wide < 2 || tall < 2 {
            return Err("a height map needs at least 2 x 2 points".into());
        }
        let bytes = if i.bit_depth == png::BitDepth::Sixteen { 2 } else { 1 };
        let step = i.color_type.samples() * bytes;
        let metres = (0..wide * tall)
            .map(|k| {
                let p = k / wide * i.line_size + k % wide * step;
                let share = if bytes == 2 { u16::from_be_bytes([data[p], data[p + 1]]) as f32 / 65535.0 } else { data[p] as f32 / 255.0 };
                lerp(low, high, share)
            })
            .collect();
        Ok(HeightMap { wide, high: tall, metres })
    }

    /// Write a 16-bit PNG, and say how many metres black and white are.
    pub fn to_png(&self) -> Result<(Vec<u8>, f32, f32), String> {
        let (low, high) = self.metres.iter().fold((f32::MAX, f32::MIN), |(a, b), h| (a.min(*h), b.max(*h)));
        let high = high.max(low + 0.01);
        let data: Vec<u8> = self.metres.iter().flat_map(|h| (((h - low) / (high - low) * 65535.0).round() as u16).to_be_bytes()).collect();
        let mut out = vec![];
        let mut e = png::Encoder::new(&mut out, self.wide as u32, self.high as u32);
        e.set_color(png::ColorType::Grayscale);
        e.set_depth(png::BitDepth::Sixteen);
        e.write_header().and_then(|mut w| w.write_image_data(&data)).map_err(|e| e.to_string())?;
        Ok((out, low, high))
    }

    /// Height at a place, 0 to 1 from edge to edge.
    pub fn at(&self, share: DVec2) -> f32 {
        let q = share.clamp(DVec2::ZERO, DVec2::ONE) * DVec2::new((self.wide - 1) as f64, (self.high - 1) as f64);
        let (x, z) = ((q.x as usize).min(self.wide - 2), (q.y as usize).min(self.high - 2));
        let (u, v) = ((q.x - x as f64) as f32, (q.y - z as f64) as f32);
        let h = |x: usize, z: usize| self.metres[x + z * self.wide];
        lerp(lerp(h(x, z), h(x + 1, z), u), lerp(h(x, z + 1), h(x + 1, z + 1), u), v)
    }
}
