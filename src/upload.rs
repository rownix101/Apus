//! Bounded, nonblocking staging for a renderer's uploads.
use std::sync::{
    Arc,
    atomic::{AtomicU8, Ordering},
};
use wgpu::*;

const READY: u8 = 0;
const BUSY: u8 = 1;
const FAILED: u8 = 2;
const LIMIT: u64 = 2 * 1024 * 1024;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum UploadMode {
    Legacy,
    Reuse,
    Ring,
}

struct Slot {
    buffer: Buffer,
    state: Arc<AtomicU8>,
}

pub(crate) struct Uploads {
    device: Device,
    queue: Queue,
    pub mode: UploadMode,
    slots: [Option<Slot>; 3],
    next: usize,
    active: Option<usize>,
    offset: u64,
    hint: u64,
}

impl Uploads {
    pub fn new(device: &Device, queue: &Queue, mode: UploadMode) -> Self {
        Self {
            device: device.clone(),
            queue: queue.clone(),
            mode,
            slots: Default::default(),
            next: 0,
            active: None,
            offset: 0,
            hint: 0,
        }
    }

    pub fn begin(&mut self, glyph_bytes: usize) {
        self.hint = glyph_bytes as u64;
        self.offset = 0;
    }

    fn acquire(&mut self, size: u64) -> Option<usize> {
        if let Some(i) = self.active {
            return Some(i);
        }
        if size > LIMIT {
            return None;
        }
        for n in 0..self.slots.len() {
            let i = (self.next + n) % self.slots.len();
            let slot = &mut self.slots[i];
            if let Some(s) = slot {
                match s.state.load(Ordering::Acquire) {
                    BUSY => continue,
                    FAILED => *slot = None,
                    _ => {}
                }
            }
            // Leave room for the grid after the two glyph arrays.
            let needed = size.max(self.hint.saturating_add(4096)).min(LIMIT);
            if slot.as_ref().is_none_or(|s| s.buffer.size() < needed) {
                *slot = Some(Slot {
                    buffer: self.device.create_buffer(&BufferDescriptor {
                        label: Some("frame upload slot"),
                        size: needed.next_power_of_two(),
                        usage: BufferUsages::MAP_WRITE | BufferUsages::COPY_SRC,
                        mapped_at_creation: true,
                    }),
                    state: Arc::new(AtomicU8::new(READY)),
                });
            }
            self.next = (i + 1) % self.slots.len();
            self.active = Some(i);
            return Some(i);
        }
        None
    }

    pub fn write(&mut self, encoder: &mut CommandEncoder, target: &Buffer, dst: u64, bytes: &[u8]) {
        if bytes.is_empty() {
            return;
        }
        let size = bytes.len() as u64;
        if self.mode == UploadMode::Ring
            && let Some(i) = self.acquire(size)
        {
            let buffer = &self.slots[i].as_ref().unwrap().buffer;
            let end = self.offset + size;
            if end <= buffer.size() {
                buffer
                    .get_mapped_range_mut(self.offset..end)
                    .copy_from_slice(bytes);
                encoder.copy_buffer_to_buffer(buffer, self.offset, target, dst, size);
                self.offset = end.next_multiple_of(MAP_ALIGNMENT);
                return;
            }
        }
        // Uploads within a frame have disjoint destinations. Queue writes can
        // run before encoded copies even when only part of a batch fits.
        self.queue.write_buffer(target, dst, bytes);
    }

    pub fn finish(&mut self, encoder: &mut CommandEncoder) -> u64 {
        let Some(i) = self.active.take() else {
            return 0;
        };
        let slot = self.slots[i].as_ref().unwrap();
        slot.buffer.unmap();
        let state = slot.state.clone();
        state.store(BUSY, Ordering::Release);
        encoder.map_buffer_on_submit(&slot.buffer, MapMode::Write, .., move |result| {
            state.store(
                if result.is_ok() { READY } else { FAILED },
                Ordering::Release,
            );
        });
        self.offset
    }
}

#[test]
#[ignore = "requires Vulkan"]
fn saturated_ring_falls_back_and_reuses_completed_slots() {
    let adapter =
        pollster::block_on(Instance::default().request_adapter(&Default::default())).unwrap();
    let (device, queue) = pollster::block_on(adapter.request_device(&Default::default())).unwrap();
    let mut ring = Uploads::new(&device, &queue, UploadMode::Ring);
    let read = device.create_buffer(&BufferDescriptor {
        label: None,
        size: 32,
        usage: BufferUsages::MAP_READ | BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let mut commands = Vec::new();
    // Hold submissions back to make saturation deterministic, even on a fast GPU.
    for i in 0..4u64 {
        let mut cmd = device.create_command_encoder(&Default::default());
        ring.begin(0);
        ring.write(&mut cmd, &read, i * 8, &[i as u8; 4]);
        ring.write(&mut cmd, &read, i * 8 + 4, &[i as u8 + 1; 4]);
        assert_eq!(ring.finish(&mut cmd), if i < 3 { 16 } else { 0 });
        commands.push(cmd.finish());
    }
    let first = ring.slots[0].as_ref().unwrap().buffer.clone();
    queue.submit(commands);
    read.slice(..).map_async(MapMode::Read, |r| r.unwrap());
    device.poll(PollType::wait_indefinitely()).unwrap();
    {
        let view = read.slice(..).get_mapped_range();
        for (i, bytes) in view.as_chunks::<8>().0.iter().enumerate() {
            assert_eq!(&bytes[..4], &[i as u8; 4]);
            assert_eq!(&bytes[4..], &[i as u8 + 1; 4]);
        }
    }
    read.unmap();
    let mut cmd = device.create_command_encoder(&Default::default());
    ring.begin(0);
    ring.write(&mut cmd, &read, 0, &[7; 8]);
    assert_eq!(ring.active, Some(0));
    assert_eq!(first, ring.slots[0].as_ref().unwrap().buffer);
    assert_eq!(ring.finish(&mut cmd), 8);
    queue.submit([cmd.finish()]);
    device.poll(PollType::wait_indefinitely()).unwrap();
}
