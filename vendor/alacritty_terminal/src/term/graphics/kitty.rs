use super::*;
use flate2::read::ZlibDecoder;
use std::io::{Cursor, Read};

type Result<T> = std::result::Result<T, &'static str>;
const INVALID: &str = "EINVAL:invalid image";
const LIMIT: &str = "E2BIG:image limit";
const UNSUPPORTED: &str = "ENOTSUP:unsupported graphics operation";

#[derive(Default)]
struct Params(HashMap<u8, i64>);
impl Params {
    fn parse(header: &[u8]) -> Option<Self> {
        let mut opts = Self::default();
        if header.len() > 2048 {
            return None;
        }
        for item in header.split(|b| *b == b',').filter(|s| !s.is_empty()) {
            let [key, b'=', value @ ..] = item else {
                return None;
            };
            let n = match *key {
                b'a' | b'd' | b't' | b'o' | b'e' if value.len() == 1 => i64::from(value[0]),
                _ => std::str::from_utf8(value).ok()?.parse().ok()?,
            };
            if !(if *key == b'z' {
                i32::MIN as i64..=i32::MAX as i64
            } else {
                0..=u32::MAX as i64
            })
            .contains(&n)
            {
                return None;
            }
            opts.0.insert(*key, n);
        }
        Some(opts)
    }
    fn n(&self, key: u8) -> u32 {
        self.0.get(&key).copied().unwrap_or(0) as u32
    }
    fn action(&self) -> u8 {
        self.0.get(&b'a').copied().unwrap_or(b't' as i64) as u8
    }
}

pub(super) struct Transfer {
    params: Params,
    data: Payload,
}

// A complete unpadded group of four can be decoded independently. Stream
// aligned chunks directly into the destination while the PTY is still busy.
// Once a packet splits a group, keep the rest encoded for the final decoder.
#[derive(Default)]
struct Payload {
    bytes: Vec<u8>,
    decoded: usize,
}

impl Payload {
    fn encoded_len(&self) -> usize {
        self.bytes.len() + self.decoded / 3
    }

    fn push(&mut self, chunk: &[u8]) {
        if self.bytes.len() == self.decoded && chunk.len() % 4 == 0 {
            // decode_append uses reserve_exact. Retain geometric growth.
            self.bytes.reserve(chunk.len() / 4 * 3);
            if base64_simd::STANDARD_NO_PAD
                .decode_append(chunk, &mut self.bytes)
                .is_ok()
            {
                self.decoded = self.bytes.len();
                return;
            }
            // Defer errors to the final command, respecting quiet mode.
            self.bytes.truncate(self.decoded);
        }
        self.bytes.extend_from_slice(chunk);
    }

    fn finish(mut self) -> Result<Vec<u8>> {
        // icat omits trailing padding, including for PNG transmissions.
        let tail = &mut self.bytes[self.decoded..];
        let base64 = if tail.len() % 4 == 0 {
            base64_simd::STANDARD
        } else {
            base64_simd::STANDARD_NO_PAD
        };
        let n = base64.decode_inplace(tail).map_err(|_| INVALID)?.len();
        self.bytes.truncate(self.decoded + n);
        Ok(self.bytes)
    }
}

impl<T: EventListener> Term<T> {
    pub(crate) fn process_kitty(&mut self, payload: Option<&[u8]>) {
        let mut pending = self.graphics.pending.take();
        let Some(packet) = payload else { return };
        let mut parts = packet.splitn(2, |b| *b == b';');
        let header = parts.next().unwrap();
        let data = parts.next().unwrap_or_default();
        if header == b"m=1"
            && let Some(t) = pending.as_mut()
            && data.len() + t.data.encoded_len() <= MAX_BYTES
        {
            t.data.push(data);
            self.graphics.pending = pending;
            return;
        }
        let Some(opts) = Params::parse(header) else {
            return;
        };
        let more = opts.n(b'm') == 1;
        let mut transfer = match pending {
            Some(mut t) if opts.0.keys().all(|k| matches!(*k, b'm' | b'q')) => {
                if let Some(q) = opts.0.get(&b'q') {
                    t.params.0.insert(b'q', *q);
                }
                t
            }
            _ => Transfer {
                params: opts,
                data: Payload::default(),
            },
        };
        let p = &transfer.params;
        let number = p.n(b'I');
        let mut id = p.n(b'i');
        let conflict = id != 0 && number != 0;
        if number != 0 && !conflict {
            id = if matches!(p.action(), b't' | b'T' | b'q') {
                (1..=MAX_IMAGES as u32 + 1)
                    .find(|k| !self.graphics.images.contains_key(k))
                    .unwrap_or(0)
            } else {
                self.graphics
                    .numbers
                    .iter()
                    .rev()
                    .find(|(n, _)| *n == number)
                    .map_or(0, |(_, id)| *id)
            };
        }
        let quiet = p.n(b'q');
        let result = if data.len() + transfer.data.encoded_len() > MAX_BYTES {
            Err(LIMIT)
        } else {
            transfer.data.push(data);
            if more {
                self.graphics.pending = Some(transfer);
                return;
            }
            if conflict {
                Err(INVALID)
            } else {
                self.kitty_command(p, id, transfer.data)
            }
        };
        if (id == 0 && number == 0)
            || quiet >= 2
            || (quiet == 1 && result.is_ok())
            || p.action() == b'd'
        {
            return;
        }
        let mut header = format!("i={id}");
        if number != 0 {
            header.push_str(&format!(",I={number}"));
        }
        if p.n(b'p') != 0 {
            header.push_str(&format!(",p={}", p.n(b'p')));
        }
        let message = match result {
            Ok(extra) => {
                header.push_str(&extra);
                "OK"
            }
            Err(error) => error,
        };
        self.event_proxy
            .send_event(Event::PtyWrite(format!("\x1b_G{header};{message}\x1b\\")));
    }

    fn kitty_command(&mut self, p: &Params, id: u32, data: Payload) -> Result<String> {
        let placement = p.n(b'p');
        let action = p.action();
        if action == b'd' {
            let which = p.n(b'd') as u8;
            let g = &mut self.graphics;
            match which {
                0 | b'a' | b'A' => {
                    g.placements.retain(|v| v.sixel);
                    if which == b'A' {
                        g.images.clear();
                        g.numbers.clear();
                    }
                }
                b'i' | b'I' | b'n' | b'N' if id != 0 => {
                    g.placements
                        .retain(|v| v.id != id || (placement != 0 && v.placement != placement));
                    if which.is_ascii_uppercase() && !g.placements.iter().any(|v| v.id == id) {
                        g.images.remove(&id);
                        g.numbers.retain(|(_, k)| *k != id);
                    }
                }
                _ => return Err(UNSUPPORTED),
            }
            return Ok(String::new());
        }
        if action == b'q' && p.n(b'e') != 0 {
            let feature = p.n(b'e') as u8;
            if !matches!(feature, b't' | b'T' | b'p' | b'd') {
                return Err(UNSUPPORTED);
            }
            let mut extra = format!(",e={}", feature as char);
            if matches!(feature, b'T' | b'p') && p.n(b'C') == 1 {
                extra.push_str(",C=1");
            }
            return Ok(extra);
        }
        if !matches!(action, b't' | b'T' | b'p' | b'q')
            || p.0.contains_key(&b't') && p.n(b't') != u32::from(b'd')
            || p.n(b'U') != 0
            || p.n(b'P') != 0
        {
            return Err(UNSUPPORTED);
        }
        let image = if action == b'p' {
            self.graphics
                .images
                .get(&id)
                .cloned()
                .ok_or("ENOENT:unknown image")?
        } else {
            let raster = decode(p, data)?;
            if action == b'q' {
                return Ok(String::new());
            }
            if !self.graphics.fits(id, raster.rgba.len()) {
                return Err(LIMIT);
            }
            self.graphics.store_raster(raster)
        };
        let place = if matches!(action, b'p' | b'T') {
            let [cw, ch] = self.graphics_cell;
            let (x, y) = (p.n(b'x'), p.n(b'y'));
            let offset = [p.n(b'X').min(cw - 1), p.n(b'Y').min(ch - 1)];
            if x >= image.width || y >= image.height {
                return Err(INVALID);
            }
            let crop = |n: u32, max: u32| if n == 0 { max } else { n.min(max) };
            let (w, h) = (
                crop(p.n(b'w'), image.width - x),
                crop(p.n(b'h'), image.height - y),
            );
            let c = p.n(b'c').checked_mul(cw).ok_or(LIMIT)?;
            let r = p.n(b'r').checked_mul(ch).ok_or(LIMIT)?;
            if c > 65536 || r > 65536 {
                return Err(LIMIT);
            }
            let c = if c == 0 { 0 } else { c - offset[0] };
            let r = if r == 0 { 0 } else { r - offset[1] };
            let size = match (c, r) {
                (0, 0) => [w, h],
                (0, _) => [(w * r / h).max(1), r],
                (_, 0) => [c, (h * c / w).max(1)],
                _ => [c, r],
            };
            if size.iter().any(|v| *v > 65536) {
                return Err(LIMIT);
            }
            Some(Placement {
                image: image.clone(),
                id,
                placement,
                z: p.n(b'z') as i32,
                line: 0,
                column: 0,
                cell: self.graphics_cell,
                requested: [p.n(b'c'), p.n(b'r')],
                offset,
                size,
                source: [x, y, w, h],
                sixel: false,
                fixed: false,
            })
        } else {
            None
        };
        if action != b'p' && id != 0 {
            self.graphics.placements.retain(|v| v.id != id);
            self.graphics.numbers.retain(|(_, key)| *key != id);
            if p.n(b'I') != 0 {
                self.graphics.numbers.push((p.n(b'I'), id));
            }
            self.graphics.images.insert(id, image);
        }
        if let Some(place) = place {
            self.place_image(place, p.n(b'C') == 1);
        }
        Ok(String::new())
    }
}

fn decode(p: &Params, data: Payload) -> Result<Raster> {
    let format = p.n(b'f');
    let mut bytes = data.finish()?;
    match p.n(b'o') {
        0 => {}
        n if n == u32::from(b'z') => {
            let mut raw = Vec::new();
            ZlibDecoder::new(&bytes[..])
                .take(MAX_BYTES as u64 + 1)
                .read_to_end(&mut raw)
                .map_err(|_| INVALID)?;
            if raw.len() > MAX_BYTES {
                return Err(LIMIT);
            }
            bytes = raw;
        }
        _ => return Err(UNSUPPORTED),
    }
    let (width, height, channels) = match format {
        100 => {
            let mut decoder = png::Decoder::new(Cursor::new(bytes));
            decoder.set_ignore_text_chunk(true);
            decoder.set_ignore_iccp_chunk(true);
            decoder.set_limits(png::Limits { bytes: MAX_BYTES });
            decoder
                .set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
            let mut reader = decoder.read_info().map_err(|_| INVALID)?;
            let info = reader.info();
            if info.width > SIDE || info.height > SIDE {
                return Err(LIMIT);
            }
            bytes = vec![
                0;
                reader
                    .output_buffer_size()
                    .filter(|n| *n <= MAX_BYTES)
                    .ok_or(LIMIT)?
            ];
            let frame = reader.next_frame(&mut bytes).map_err(|_| INVALID)?;
            bytes.truncate(frame.buffer_size());
            (frame.width, frame.height, frame.color_type.samples())
        }
        0 | 24 | 32 => (p.n(b's'), p.n(b'v'), if format == 24 { 3 } else { 4 }),
        _ => return Err(UNSUPPORTED),
    };
    if width == 0
        || height == 0
        || width > SIDE
        || height > SIDE
        || bytes.len() != (width * height) as usize * channels
    {
        return Err(INVALID);
    }
    let rgba = if channels == 4 {
        // Stored rasters must not retain spare transfer capacity.
        bytes.shrink_to_fit();
        bytes
    } else {
        // A fixed stride lets LLVM vectorize RGB expansion and avoids a
        // capacity check for every pixel. PNG EXPAND also yields gray or GA.
        let mut rgba = vec![255; (width * height * 4) as usize];
        let pixels = rgba.chunks_exact_mut(4);
        match channels {
            3 => {
                for (dst, src) in pixels.zip(bytes.chunks_exact(3)) {
                    dst[..3].copy_from_slice(src);
                }
            }
            2 => {
                for (dst, src) in pixels.zip(bytes.chunks_exact(2)) {
                    dst.copy_from_slice(&[src[0], src[0], src[0], src[1]]);
                }
            }
            1 => {
                for (dst, g) in pixels.zip(bytes) {
                    dst[..3].fill(g);
                }
            }
            _ => return Err(INVALID),
        }
        rgba
    };
    Ok(Raster {
        order: 0,
        width,
        height,
        rgba,
    })
}
