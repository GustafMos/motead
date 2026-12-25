//! How long the parts of a picture take on the graphics card. Its clock is written down between the parts and read some
//! pictures later, so that nobody waits for it.

use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::Arc;

/// Milliseconds of the last pictures, while [`crate::Renderer::clock`] is set.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Timing {
    /// The processor stood still until the window took the picture: the screen or the graphics card was not ready.
    pub wait: f64,
    /// `None` where the graphics card does not tell.
    pub card: Option<CardTime>,
}

/// Milliseconds on the graphics card.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct CardTime {
    pub shadows: f64,
    pub world: f64,
    /// Light, colors and effects over the finished 3D picture.
    pub effects: f64,
    /// Everything flat: 2D and interfaces.
    pub flat: f64,
}

impl CardTime {
    pub fn sum(&self) -> f64 {
        self.shadows + self.world + self.effects + self.flat
    }
}

/// Moments of a picture, in this order.
#[derive(Clone, Copy)]
pub enum Moment {
    Start,
    Shadows,
    World,
    Effects,
    End,
}

const MOMENTS: u32 = 5;
const BYTES: u64 = MOMENTS as u64 * 8;
pub const FEATURES: wgpu::Features = wgpu::Features::TIMESTAMP_QUERY.union(wgpu::Features::TIMESTAMP_QUERY_INSIDE_ENCODERS);

const FREE: u8 = 0;
const ASKED: u8 = 1;
const THERE: u8 = 2;

/// The clock of the graphics card, and pictures whose times are on the way.
pub struct Stamps {
    set: wgpu::QuerySet,
    resolved: wgpu::Buffer,
    back: Vec<(wgpu::Buffer, Arc<AtomicU8>)>,
    /// Where the times of the picture go that is drawn now.
    now: Option<usize>,
    period: f64,
}

impl Stamps {
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue) -> Option<Stamps> {
        device.features().contains(FEATURES).then(|| {
            let buffer = |usage| device.create_buffer(&wgpu::BufferDescriptor { label: Some("times"), size: BYTES, usage, mapped_at_creation: false });
            Stamps {
                set: device.create_query_set(&wgpu::QuerySetDescriptor { label: Some("times"), ty: wgpu::QueryType::Timestamp, count: MOMENTS }),
                resolved: buffer(wgpu::BufferUsages::QUERY_RESOLVE | wgpu::BufferUsages::COPY_SRC),
                back: (0..4).map(|_| (buffer(wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ), Arc::default())).collect(),
                now: None,
                period: queue.get_timestamp_period() as f64,
            }
        })
    }

    /// Before a picture. Gives the times of an earlier one if they have come.
    pub fn begin(&mut self) -> Option<CardTime> {
        let mut out = None;
        for (b, state) in self.back.iter().filter(|b| b.1.load(Ordering::Acquire) == THERE) {
            if let Ok(data) = b.get_mapped_range(..) {
                let t: Vec<u64> = data.chunks_exact(8).map(|b| u64::from_le_bytes(b.try_into().expect("8 bytes"))).collect();
                // Some drivers give a moment as earlier than the one before.
                let ms = |i: usize| t[i + 1].saturating_sub(t[i]) as f64 * self.period / 1e6;
                out = Some(CardTime { shadows: ms(0), world: ms(1), effects: ms(2), flat: ms(3) }).filter(|c| c.sum() < 10_000.0);
            }
            b.unmap();
            state.store(FREE, Ordering::Release);
        }
        self.now = self.back.iter().position(|b| b.1.load(Ordering::Acquire) == FREE);
        out
    }

    pub fn stamp(&self, e: &mut wgpu::CommandEncoder, m: Moment) {
        if let Some(i) = self.now {
            e.write_timestamp(&self.set, m as u32);
            if let Moment::End = m {
                e.resolve_query_set(&self.set, 0..MOMENTS, &self.resolved, 0);
                e.copy_buffer_to_buffer(&self.resolved, 0, &self.back[i].0, 0, BYTES);
            }
        }
    }

    /// After the picture was handed to the graphics card.
    pub fn ask(&mut self) {
        let Some((b, state)) = self.now.take().map(|i| &self.back[i]) else { return };
        state.store(ASKED, Ordering::Release);
        let state = state.clone();
        b.map_async(wgpu::MapMode::Read, .., move |r| state.store(if r.is_ok() { THERE } else { FREE }, Ordering::Release));
    }
}
