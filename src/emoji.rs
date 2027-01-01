//! Embedded PNG strikes, kept separate from the monochrome outline atlas.
use std::io::Cursor;
use ttf_parser::{RasterGlyphImage, RasterImageFormat};

pub fn decode(strike: RasterGlyphImage<'_>, width: u32, height: u32) -> Option<Vec<u32>> {
    if strike.format != RasterImageFormat::PNG || strike.data.len() > 1024 * 1024 {
        return None;
    }
    let mut decoder = png::Decoder::new(Cursor::new(strike.data));
    decoder.set_limits(png::Limits {
        bytes: 4 * 1024 * 1024,
    });
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = decoder.read_info().ok()?;
    let (w, h) = reader.info().size();
    if !(1..=512).contains(&w) || !(1..=512).contains(&h) {
        return None;
    }
    let mut data = vec![0; reader.output_buffer_size()?];
    let info = reader.next_frame(&mut data).ok()?;
    if info.color_type != png::ColorType::Rgba || (info.width, info.height) != (w, h) {
        return None;
    }
    if info.buffer_size() != data.len() || data.len() != (w * h * 4) as usize {
        return None;
    }
    Some(fit_cell(&data, (w, h), width, height))
}

// Preserve the strike's aspect ratio while keeping the full tile stride
// expected by the shader. Leave unused rows or columns transparent.
fn fit_cell(source: &[u8], (w, h): (u32, u32), width: u32, height: u32) -> Vec<u32> {
    let scale = (width as f32 / w as f32).min(height as f32 / h as f32);
    let fitted_w = ((w as f32 * scale).round() as u32).max(1);
    let fitted_h = ((h as f32 * scale).round() as u32).max(1);
    let pixels = resample(source, (w, h), fitted_w, fitted_h);
    if (fitted_w, fitted_h) == (width, height) {
        return pixels;
    }
    let left = ((width - fitted_w) / 2) as usize;
    let top = ((height - fitted_h) / 2) as usize;
    let mut tile = vec![0; (width * height) as usize];
    for (dst, src) in tile
        .chunks_exact_mut(width as usize)
        .skip(top)
        .zip(pixels.chunks_exact(fitted_w as usize))
    {
        dst[left..left + src.len()].copy_from_slice(src);
    }
    tile
}

fn resample(source: &[u8], (w, h): (u32, u32), width: u32, height: u32) -> Vec<u32> {
    // All glyphs in a bitmap strike normally share dimensions. Keep one
    // filter plan per worker; font or zoom changes replace it.
    thread_local! {
        static PLAN: std::cell::RefCell<Option<Plan>> = const { std::cell::RefCell::new(None) };
    }
    PLAN.with_borrow_mut(|slot| {
        let size = [w, h, width, height];
        if slot.as_ref().is_none_or(|plan| plan.size != size) {
            *slot = Some(Plan {
                size,
                x: weights(w, width),
                y: weights(h, height),
                row: vec![[0.; 4]; w as usize],
            });
        }
        slot.as_mut().unwrap().apply(source)
    })
}

struct Plan {
    size: [u32; 4],
    x: Vec<Filter>,
    y: Vec<Filter>,
    row: Vec<[f32; 4]>,
}

struct Filter {
    start: usize,
    taps: Vec<f32>,
}

// Match image's Lanczos3 sample centres, edge normalization and f32 order.
fn weights(input: u32, output: u32) -> Vec<Filter> {
    fn sinc(x: f32) -> f32 {
        let a = x * std::f32::consts::PI;
        if x == 0. { 1. } else { a.sin() / a }
    }
    let ratio = input as f32 / output as f32;
    let scale = ratio.max(1.);
    (0..output)
        .map(|i| {
            let center = (i as f32 + 0.5) * ratio;
            let start = (center - 3. * scale).floor() as usize;
            let end = ((center + 3. * scale).ceil() as usize).min(input as usize);
            let mut taps: Vec<_> = (start..end)
                .map(|j| {
                    let x = (j as f32 - (center - 0.5)) / scale;
                    if x.abs() < 3. {
                        sinc(x) * sinc(x / 3.)
                    } else {
                        0.
                    }
                })
                .collect();
            let sum = taps.iter().sum::<f32>();
            for k in &mut taps {
                *k /= sum;
            }
            Filter { start, taps }
        })
        .collect()
}

impl Plan {
    fn apply(&mut self, source: &[u8]) -> Vec<u32> {
        let stride = self.row.len() * 4;
        // Convert once before the vertical pass so each tap is a contiguous
        // multiply-add. Premultiplication keeps hidden RGB out of filtered edges.
        let source: Vec<[f32; 4]> = source
            .as_chunks::<4>()
            .0
            .iter()
            .map(|&[r, g, b, a]| {
                let premul = |v: u8| ((v as u16 * a as u16 + 127) / 255) as f32;
                [premul(r), premul(g), premul(b), a as f32]
            })
            .collect();
        let source = source.as_flattened();
        let mut pixels = Vec::with_capacity(self.x.len() * self.y.len());
        for y in &self.y {
            self.row.fill([0.; 4]);
            // Scan contiguous source rows. Only one intermediate row is live.
            let rows = source[y.start * stride..].chunks_exact(stride);
            for (&weight, bytes) in y.taps.iter().zip(rows) {
                for (dst, &p) in self.row.as_flattened_mut().iter_mut().zip(bytes) {
                    *dst += p * weight;
                }
            }
            for x in &self.x {
                let mut rgba = [0.; 4];
                for (&weight, p) in x.taps.iter().zip(&self.row[x.start..]) {
                    for c in 0..4 {
                        rgba[c] += p[c] * weight;
                    }
                }
                let [r, g, b, a] = rgba.map(|v| v.round() as u8);
                pixels.push(u32::from_le_bytes([r.min(a), g.min(a), b.min(a), a]));
            }
        }
        pixels
    }
}

#[test]
fn cached_filter_matches_lanczos_at_different_zooms() {
    for (w, h, width, height) in [
        (136, 128, 20, 22),
        (136, 128, 20, 22),
        (136, 128, 48, 53),
        (63, 61, 9, 17),
        (8, 9, 20, 22),
        (16, 16, 16, 16),
    ] {
        let mut src = image::RgbaImage::from_fn(w, h, |x, y| {
            let n = x * 19 + y * 173;
            image::Rgba([n as u8, (n * 7) as u8, (n * 11) as u8, (n * 31) as u8])
        });
        let actual = resample(&src, (w, h), width, height);
        for p in src.pixels_mut() {
            let a = u16::from(p[3]);
            for v in &mut p.0[..3] {
                *v = ((*v as u16 * a + 127) / 255) as u8;
            }
        }
        let expected = image::imageops::resize(&src, width, height, image::imageops::Lanczos3);
        for (i, p) in expected.pixels().enumerate() {
            let [r, g, b, a] = p.0;
            assert_eq!(actual[i].to_le_bytes(), [r.min(a), g.min(a), b.min(a), a]);
        }
    }
}

#[test]
fn transparent_rgb_does_not_tint_edges() {
    let source = image::RgbaImage::from_fn(64, 64, |x, _| {
        if x < 32 {
            image::Rgba([255, 0, 0, 255])
        } else {
            image::Rgba([0, 255, 0, 0])
        }
    });
    let pixels = resample(&source, source.dimensions(), 11, 23);
    assert_eq!(pixels.len(), 11 * 23);
    let [r, g, b, a] = pixels[5].to_le_bytes();
    assert!((120..=135).contains(&a));
    assert_eq!([r, g, b], [a, 0, 0]);
}

#[test]
fn emoji_fit_is_centered_and_preserves_proportions() {
    for (w, h, width, height, expected_w, expected_h) in [
        (136, 128, 20, 22, 20, 19),
        (136, 128, 48, 53, 48, 45),
        (64, 64, 10, 22, 10, 10),
        (32, 64, 20, 12, 6, 12),
        (16, 16, 16, 16, 16, 16),
    ] {
        let source = image::RgbaImage::from_pixel(w, h, image::Rgba([255; 4]));
        let tile = fit_cell(&source, (w, h), width, height);
        assert_eq!(tile.len(), (width * height) as usize);
        let left = (width - expected_w) / 2;
        let top = (height - expected_h) / 2;
        for (i, pixel) in tile.into_iter().enumerate() {
            let x = i as u32 % width;
            let y = i as u32 / width;
            let inside =
                (left..left + expected_w).contains(&x) && (top..top + expected_h).contains(&y);
            assert_eq!(pixel, if inside { u32::MAX } else { 0 });
        }
    }
}
