use super::*;

type Palette = [[u8; 4]; 256];
fn initial_palette() -> Palette {
    let mut colors = [[0, 0, 0, 255]; 256];
    for (i, rgb) in [
        0x000000u32,
        0x3333cc,
        0xcc2121,
        0x33cc33,
        0xcc33cc,
        0x33cccc,
        0xcccc33,
        0xcccccc,
        0x424242,
        0x5454ff,
        0xff5454,
        0x54ff54,
        0xff54ff,
        0x54ffff,
        0xffff54,
        0xffffff,
    ]
    .into_iter()
    .enumerate()
    {
        let [_, r, g, b] = rgb.to_be_bytes();
        colors[i] = [r, g, b, 255];
    }
    colors
}

fn number(data: &mut &[u8]) -> Option<u32> {
    let mut n = 0u32;
    while let Some(&digit @ b'0'..=b'9') = data.first() {
        n = n.checked_mul(10)?.checked_add(u32::from(digit - b'0'))?;
        *data = &data[1..];
    }
    Some(n)
}

fn color(space: u32, a: u32, b: u32, c: u32) -> Option<[u8; 4]> {
    match space {
        2 => {
            let scale = |v: u32| ((v.min(100) * 255 + 50) / 100) as u8;
            Some([scale(a), scale(b), scale(c), 255])
        }
        1 => {
            // DEC HLS starts at blue, 120 degrees before standard HSL red.
            let h = ((a % 360 + 240) % 360) as f32 / 60.;
            let l = b.min(100) as f32 / 100.;
            let s = c.min(100) as f32 / 100.;
            let chroma = (1. - (2. * l - 1.).abs()) * s;
            let x = chroma * (1. - (h % 2. - 1.).abs());
            let rgb = match h as u8 {
                0 => [chroma, x, 0.],
                1 => [x, chroma, 0.],
                2 => [0., chroma, x],
                3 => [0., x, chroma],
                4 => [x, 0., chroma],
                _ => [chroma, 0., x],
            };
            let [r, g, b] = rgb.map(|v| ((v + l - chroma / 2.) * 255.).round() as u8);
            Some([r, g, b, 255])
        }
        _ => None,
    }
}

// First measure the raster, then paint into a single allocation. Bound the
// amount of repeat expansion even for many overprinted color planes.
fn parse(
    mut data: &[u8],
    mut scale: u32,
    palette: &mut Palette,
    mut output: Option<&mut Raster>,
) -> Option<(u32, u32)> {
    let (mut x, mut y, mut width, mut height, mut ink) = (0u32, 0u32, 0u32, 0u32, 0usize);
    let mut budget = 32 * 1024 * 1024u32;
    let mut declared = 0;
    while let Some((&first, rest)) = data.split_first() {
        data = rest;
        let mut byte = first;
        let mut count = 1;
        match byte {
            b'#' | b'"' => {
                let mut args = [0; 5];
                let mut n = 0;
                loop {
                    *args.get_mut(n)? = number(&mut data)?;
                    n += 1;
                    if data.first() != Some(&b';') {
                        break;
                    }
                    data = &data[1..];
                }
                if byte == b'#' {
                    ink = args[0] as usize;
                    let entry = palette.get_mut(ink)?;
                    if n == 5 {
                        *entry = color(args[1], args[2], args[3], args[4])?;
                    }
                } else {
                    let den = args[1].max(1);
                    scale = ((u64::from(args[0]) + u64::from(den / 2)) / u64::from(den))
                        .clamp(1, 10) as u32;
                    width = width.max(args[2]);
                    declared = args[3];
                    if width > SIDE || declared > SIDE {
                        return None;
                    }
                }
                continue;
            }
            b'$' => {
                x = 0;
                continue;
            }
            b'-' => {
                x = 0;
                y += 6 * scale;
                if y > SIDE + 60 {
                    return None;
                }
                continue;
            }
            b'!' => {
                count = number(&mut data)?.max(1);
                byte = *data.first()?;
                data = &data[1..];
            }
            0..=32 => continue,
            _ => {}
        }
        if !(63..=126).contains(&byte) || count > SIDE - x || y >= SIDE {
            return None;
        }
        budget = budget.checked_sub(count * scale)?;
        let bits = byte - 63;
        let end = x + count;
        width = width.max(end);
        let used = if declared == 0 {
            6
        } else {
            8 - bits.leading_zeros()
        };
        height = height.max(y + used * scale).max(declared);
        if height > SIDE {
            return None;
        }
        if let Some(raster) = output.as_deref_mut() {
            for bit in 0..6 {
                if bits & (1 << bit) == 0 {
                    continue;
                }
                for row in y + bit * scale..y + (bit + 1) * scale {
                    let start = ((row * raster.width + x) * 4) as usize;
                    let stop = start + (count * 4) as usize;
                    for pixel in raster.rgba.get_mut(start..stop)?.chunks_exact_mut(4) {
                        pixel.copy_from_slice(&palette[ink]);
                    }
                }
            }
        }
        x = end;
    }
    (width > 0 && height > 0).then_some((width, height))
}

impl<T: EventListener> Term<T> {
    pub(crate) fn process_sixel(&mut self, aspect: u16, transparent: bool, data: &[u8]) {
        let scale = match aspect {
            2 => 5,
            3 | 4 => 3,
            7..=9 => 1,
            _ => 2,
        };
        let palette = self
            .graphics
            .palette
            .get_or_insert_with(|| Box::new(initial_palette()));
        let initial = if self.graphics.private_palette {
            initial_palette()
        } else {
            **palette
        };
        let mut colors = initial;
        let Some((width, height)) = parse(data, scale, &mut colors, None) else {
            return;
        };
        let bytes = (width * height * 4) as usize;
        if !self.graphics.fits(0, bytes) {
            return;
        }
        let mut image = Raster {
            order: 0,
            width,
            height,
            rgba: vec![0; bytes],
        };
        if !transparent {
            let [_, r, g, b] = self.graphics_bg.to_be_bytes();
            for pixel in image.rgba.chunks_exact_mut(4) {
                pixel.copy_from_slice(&[r, g, b, 255]);
            }
        }
        colors = initial;
        if parse(data, scale, &mut colors, Some(&mut image)).is_none() {
            return;
        }
        if !self.graphics.private_palette {
            self.graphics.palette = Some(Box::new(colors));
        }
        let fixed = self.graphics.display_mode;
        let image = self.graphics.store_raster(image);
        self.place_image(
            Placement {
                image,
                line: 0,
                column: 0,
                offset: [0, 0],
                size: [width, height],
                source: [0, 0, width, height],
                cell: self.graphics_cell,
                requested: [0, 0],
                id: 0,
                placement: 0,
                z: 0,
                sixel: true,
                fixed,
            },
            fixed,
        );
    }
}
