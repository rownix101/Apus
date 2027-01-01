//! Terminal image protocol tests, including splits in the middle of ST and base64.
use alacritty_terminal::{
    Term,
    event::{Event, EventListener},
    term::test::TermSize,
    vte::ansi::Processor,
};
use std::cell::RefCell;

#[derive(Default)]
struct Replies(RefCell<String>);
impl EventListener for &Replies {
    fn send_event(&self, event: Event) {
        if let Event::PtyWrite(s) = event {
            self.0.borrow_mut().push_str(&s);
        }
    }
}
fn parse<'a>(log: &'a Replies, data: &[u8]) -> Term<&'a Replies> {
    let mut term = Term::new(Default::default(), &TermSize::new(20, 8), log);
    let mut parser: Processor = Default::default();
    for byte in data.chunks(1) {
        parser.advance(&mut term, byte)
    }
    term
}

#[test]
fn capability_queries_do_not_display_or_replace_images() {
    let log = Replies::default();
    let t = parse(
        &log,
        b"\x1b_Gi=31,s=1,v=1,a=q,t=d,f=24;AAAA\x1b\\\x1b[c\x1b[?1;1;0S\x1b[?2;1;0S\x1b[6n",
    );
    assert!(t.graphics().is_empty());
    assert_eq!(
        log.0.into_inner(),
        "\x1b_Gi=31;OK\x1b\\\x1b[?62;4c\x1b[?1;0;256S\x1b[?2;0;4096;4096S\x1b[1;1R"
    );
}

#[test]
fn kitty_split_transfer_place_crop_and_delete() {
    let log = Replies::default();
    let mut t=parse(&log,b"\x1b_Ga=t,f=24,s=2,v=1,i=7,m=1;/wAA\x1b\\\x1b_Gm=0;AP8A\x1b\\\x1b[3;2H\x1b_Ga=p,i=7,p=3,C=1,x=1,c=2,r=1\x1b\\\x1b[6n");
    assert_eq!(
        *log.0.borrow(),
        "\x1b_Gi=7;OK\x1b\\\x1b_Gi=7,p=3;OK\x1b\\\x1b[3;2R"
    );
    let p = &t.graphics()[0];
    assert_eq!(
        (p.line, p.column, p.size, p.source),
        (2, 1, [20, 22], [1, 0, 1, 1])
    );
    assert_eq!(p.image.rgba, [255, 0, 0, 255, 0, 255, 0, 255]);
    let mut parser: Processor = Default::default();
    parser.advance(&mut t, b"\x1b_Ga=d,d=i,i=7,p=3\x1b\\");
    assert!(t.graphics().is_empty());
    parser.advance(&mut t, b"\x1b_Ga=p,i=7,q=2\x1b\\");
    assert_eq!(t.graphics().len(), 1);
    parser.advance(&mut t, b"\x1b_Ga=d,d=I,i=7\x1b\\\x1b_Ga=p,i=7\x1b\\");
    assert!(t.graphics().is_empty());
    assert!(log.0.borrow().contains("ENOENT"));
}

#[test]
fn kitty_zlib_png_rgba_and_quiet_mode() {
    let log = Replies::default();
    let t=parse(&log,concat!(
        "\x1b_Ga=T,o=z,f=24,i=5,s=2,v=1,q=1;eJz7z8DA8J8BAAf+Af8=\x1b\\",
        "\x1b_Ga=T,s=1,v=1;/wAAgA==\x1b\\",
        "\x1b_Ga=T,f=100;iVBORw0KGgoAAAANSUhEUgAAABQAAAAMCAIAAADtbgqsAAAAB3RJTUUH6wEBDAwd8yLVhQAAACVJREFUKM9j/M9APmB5ySA+QJpfMEgMRWcPUc0DFtqMDAzkJ1AAyBIMKTjYM5MAAAAASUVORK5CYII=\x1b\\"
    ).as_bytes());
    assert_eq!(t.graphics().len(), 3);
    assert_eq!(t.graphics()[0].image.rgba, [255, 0, 0, 255, 0, 255, 0, 255]);
    assert_eq!(t.graphics()[1].image.rgba, [255, 0, 0, 128]);
    assert_eq!(t.graphics()[2].size, [20, 12]);
    assert!(log.0.borrow().is_empty());
}

#[test]
fn sixel_palette_repeat_planes_aspect_and_c1() {
    let log = Replies::default();
    let t = parse(
        &log,
        b"\x1bP0;1q\"1;1;4;7#2;2;100;0;0!4@$#3;1;0;50;100A-#2@\x1b\\\x90;1q\"2;1;1;2#3@\x9c",
    );
    assert_eq!(t.graphics().len(), 2);
    let first = &t.graphics()[0].image;
    assert_eq!((first.width, first.height), (4, 7));
    assert_eq!(
        &first.rgba[12..24],
        &[255, 0, 0, 255, 0, 0, 255, 255, 0, 0, 0, 0]
    );
    assert_eq!(&first.rgba[96..100], &[255, 0, 0, 255]);
    assert_eq!(t.graphics()[1].image.rgba, [0, 0, 255, 255, 0, 0, 255, 255]);
}

#[test]
fn graphics_follow_scroll_screen_switch_and_reset() {
    let log = Replies::default();
    let mut t = parse(&log, b"\x1b_Ga=T,i=8,s=1,v=1,C=1;/wAA/w==\x1b\\\x1b[8;1H\n");
    assert_eq!(t.graphics()[0].line, -1);
    let mut parser: Processor = Default::default();
    parser.advance(&mut t, b"\x1b[?1049h");
    assert!(t.graphics().is_empty());
    parser.advance(&mut t, b"\x1b[H\x1bP7q!5~\x1b\\");
    assert_eq!(t.graphics().len(), 1);
    parser.advance(&mut t, b"\x1b[2J");
    assert!(t.graphics().is_empty());
    parser.advance(&mut t, b"\x1b[?1049l");
    assert_eq!(t.graphics()[0].line, -1);
    parser.advance(&mut t, b"\x1bc");
    assert!(t.graphics().is_empty());
}

#[test]
fn malformed_oversized_and_cancelled_graphics_recover() {
    let log = Replies::default();
    let t = parse(
        &log,
        concat!(
            "\x1b_Ga=T,f=24,i=1,s=4294967295,v=2;AAAA\x1b\\",
            "\x1b_Ga=T,f=100,i=2;bm90LXBuZw==\x1b\\",
            "\x1b_Ga=T,f=24,i=3,t=f;AAAA\x1b\\",
            "\x1b_Ga=T,f=24,s=1,v=1;AAAA\x18",
            "\x1bPq!4294967295~\x1b\\\x1bPq!2~\x18",
            "\x1bP$qm\x1b\\\x1b_Ga=T,q=2,i=4;???\x1b\\OK\x1b[6n"
        )
        .as_bytes(),
    );
    assert!(t.graphics().is_empty());
    let replies = log.0.borrow();
    assert!(replies.contains("i=1;EINVAL"));
    assert!(replies.contains("i=2;EINVAL"));
    assert!(replies.contains("i=3;ENOTSUP"));
    assert!(!replies.contains("i=4;"));
    assert!(replies.ends_with("\x1b[1;3R"));
}

#[test]
fn image_numbers_resolve_to_the_latest_transmission() {
    let log = Replies::default();
    let t = parse(
        &log,
        concat!(
            "\x1b_Ga=t,I=8,f=24,s=1,v=1;/wAA\x1b\\",
            "\x1b_Ga=t,I=8,f=24,s=1,v=1;AP8A\x1b\\",
            "\x1b_Ga=p,I=8,p=9\x1b\\",
            "\x1b_Ga=T,i=12,I=8,f=24,s=1,v=1;AAAA\x1b\\"
        )
        .as_bytes(),
    );
    assert_eq!(t.graphics().len(), 1);
    assert_eq!(t.graphics()[0].image.rgba, [0, 255, 0, 255]);
    let reply = log.0.borrow();
    assert!(reply.contains("i=1,I=8;OK"));
    assert!(reply.contains("i=2,I=8,p=9;OK"));
    assert!(reply.contains("i=12,I=8;EINVAL"));
}

#[test]
fn sixel_modes_control_origin_cursor_and_palette() {
    let log = Replies::default();
    let t = parse(
        &log,
        concat!(
            "\x1b[3;5H\x1b[?80h\x1b[?80$p\x1bP7q#1;2;100;0;0!11~\x1b\\\x1b[6n",
            "\x1b[?80l\x1b[?1070h\x1b[?8452h\x1bP7q#1;2;0;100;0!11~\x1b\\\x1b[6n",
            "\x1b[?1070l\x1bP7q#1~\x1b\\"
        )
        .as_bytes(),
    );
    assert_eq!(*log.0.borrow(), "\x1b[?80;1$y\x1b[3;5R\x1b[3;7R");
    let p = t.graphics();
    assert_eq!((p[0].line, p[0].column, p[0].fixed), (0, 0, true));
    assert_eq!((p[1].line, p[1].column, p[1].fixed), (2, 4, false));
    assert_eq!(&p[1].image.rgba[..4], &[0, 255, 0, 255]);
    assert_eq!(&p[2].image.rgba[..4], &[255, 0, 0, 255]);
}

#[test]
fn icat_stream_accepts_unpadded_last_chunk() {
    let log = Replies::default();
    let t = parse(
        &log,
        b"\x1b_Ga=T,q=2,f=32,s=1,v=1,m=1;/wAA\x1b\\\x1b_Gm=0;/w\x1b\\",
    );
    assert_eq!(t.graphics()[0].image.rgba, [255, 0, 0, 255]);
    assert!(log.0.borrow().is_empty());
}

#[test]
fn kitty_native_and_single_axis_placements_follow_cell_changes() {
    let log = Replies::default();
    let t = parse(
        &log,
        concat!(
            "\x1b_Ga=T,i=1,f=24,s=2,v=1,C=1;/wAAAP8A\x1b\\",
            "\x1b_Ga=p,i=1,c=2,X=3,C=1\x1b\\",
            "\x1b_Ga=p,i=1,r=1,Y=4,C=1\x1b\\",
        )
        .as_bytes(),
    );
    let p = t.graphics();
    assert_eq!(p[0].dimensions([12, 26]).1, [2., 1.]);
    assert_eq!(p[1].dimensions([10, 22]).1, [17., 8.5]);
    assert_eq!(p[1].dimensions([12, 26]).1, [21., 10.5]);
    assert_eq!(p[2].dimensions([12, 26]).1, [44., 22.]);
}

#[test]
fn kitty_bulk_apc_honors_cancel_st_and_packet_limit() {
    let log = Replies::default();
    let mut t = parse(&log, b"");
    let mut parser: Processor = Default::default();
    let mut stream = b"\x1b_Ga=T,f=24,s=1,v=1;".to_vec();
    stream.resize(1024 * 1024 + 8, b'A');
    stream.extend_from_slice(
        concat!(
            "\x1b\\\x1b_Ga=T,f=24,s=1,v=1;/wAA\x18",
            "\x1b_Ga=T,f=24,s=1,v=1;/wAA\x1a",
            "\x1b_Ga=T,f=24,s=1,v=1;AP8A"
        )
        .as_bytes(),
    );
    stream.extend_from_slice(b"\x9cOK\x1b[6n");
    parser.advance(&mut t, &stream);
    assert_eq!(t.graphics().len(), 1);
    assert_eq!(t.graphics()[0].image.rgba, [0, 255, 0, 255]);
    assert_eq!(*log.0.borrow(), "\x1b[1;4R");
}

#[test]
fn kitty_reposition_preserves_transmission_order_and_cursor_extent() {
    let log = Replies::default();
    let t = parse(
        &log,
        concat!(
            "\x1b_Ga=t,i=9,f=24,s=1,v=1;/wAA\x1b\\",
            "\x1b_Ga=T,i=2,f=24,s=1,v=1,C=1;AP8A\x1b\\",
            "\x1b_Ga=p,i=9,c=2,X=3\x1b\\\x1b[6n",
        )
        .as_bytes(),
    );
    assert_eq!(t.graphics()[0].image.rgba, [255, 0, 0, 255]);
    assert_eq!(t.graphics()[1].image.rgba, [0, 255, 0, 255]);
    assert!(log.0.borrow().ends_with("\x1b[2;3R"));
}

#[test]
fn kitty_png_expands_color_types_and_alpha_exactly() {
    use png::{BitDepth::*, ColorType::*};
    let check = |color, depth, source: &[u8], expected: [u8; 8]| {
        let mut bytes = Vec::new();
        {
            let mut encoder = png::Encoder::new(&mut bytes, 2, 1);
            encoder.set_color(color);
            encoder.set_depth(depth);
            if color == Indexed {
                encoder.set_palette([1, 2, 3, 4, 5, 6].as_slice());
                encoder.set_trns([0, 128].as_slice());
            }
            encoder
                .write_header()
                .unwrap()
                .write_image_data(source)
                .unwrap();
        }
        for encoding in [base64_simd::STANDARD, base64_simd::STANDARD_NO_PAD] {
            let data = encoding.encode_to_string(&bytes);
            let cmd = format!("\x1b_Ga=T,f=100;{data}\x1b\\");
            let log = Replies::default();
            let t = parse(&log, cmd.as_bytes());
            assert_eq!(t.graphics()[0].image.rgba, expected, "{color:?} {depth:?}");
        }
    };
    check(Grayscale, Eight, &[9, 80], [9, 9, 9, 255, 80, 80, 80, 255]);
    check(
        GrayscaleAlpha,
        Eight,
        &[9, 0, 80, 99],
        [9, 9, 9, 0, 80, 80, 80, 99],
    );
    check(Indexed, One, &[0x40], [1, 2, 3, 0, 4, 5, 6, 128]);
    check(
        Rgba,
        Eight,
        &[1, 2, 3, 0, 4, 5, 6, 128],
        [1, 2, 3, 0, 4, 5, 6, 128],
    );
    check(
        Rgb,
        Sixteen,
        &[1, 9, 2, 9, 3, 9, 4, 9, 5, 9, 6, 9],
        [1, 2, 3, 255, 4, 5, 6, 255],
    );
}

#[test]
fn kitty_png_multichunk_matches_original_rgb_and_rejects_corruption() {
    let mut source = Vec::new();
    for i in 0..(129u32 * 41) {
        source.extend_from_slice(&i.wrapping_mul(0x9e3779b9).to_le_bytes()[..3]);
    }
    let mut bytes = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut bytes, 129, 41);
        encoder.set_color(png::ColorType::Rgb);
        encoder.set_compression(png::Compression::NoCompression);
        encoder
            .write_header()
            .unwrap()
            .write_image_data(&source)
            .unwrap();
    }
    let log = Replies::default();
    let mut t = parse(&log, b"");
    let mut parser: Processor = Default::default();
    let mut encoded = base64_simd::STANDARD.encode_to_string(bytes).into_bytes();
    assert!(encoded.len() > 8192);
    for corrupt in [false, true] {
        if corrupt {
            encoded[4097] = b'!';
        }
        let mut chunks = encoded.chunks(4096);
        let mut header = "a=T,i=1,f=100,C=1,";
        while let Some(chunk) = chunks.next() {
            let more = u8::from(chunks.len() != 0);
            parser.advance(&mut t, format!("\x1b_G{header}m={more};").as_bytes());
            parser.advance(&mut t, chunk);
            parser.advance(&mut t, b"\x1b\\");
            header = "";
        }
        assert_eq!(t.graphics().len(), 1);
        let raster = &t.graphics()[0].image;
        assert_eq!(raster.rgba.len(), 129 * 41 * 4);
        for (&[r, g, b], pixel) in source
            .as_chunks::<3>()
            .0
            .iter()
            .zip(raster.rgba.as_chunks::<4>().0)
        {
            assert_eq!(*pixel, [r, g, b, 255]);
        }
    }
    assert!(log.0.borrow().contains("i=1;EINVAL"));
}

#[test]
fn streamed_rgba_accepts_every_packet_boundary_and_validates_the_tail() {
    let pixels: Vec<u8> = (0..40).map(|n| n * 5).collect();
    for base64 in [base64_simd::STANDARD, base64_simd::STANDARD_NO_PAD] {
        let encoded = base64.encode_to_string(&pixels);
        let log = Replies::default();
        let mut term = parse(&log, b"");
        let mut parser: Processor = Default::default();
        for split in 4..=encoded.len() {
            let packet = format!(
                "\x1b_Ga=T,f=32,s=10,v=1,i=4,p=1,C=1,m=1;{}\x1b\\\x1b_Gm=1;{}\x1b\\",
                &encoded[..4],
                &encoded[4..split]
            );
            parser.advance(&mut term, packet.as_bytes());
            assert!(term.receiving_image());
            assert!(log.0.borrow().is_empty());
            parser.advance(
                &mut term,
                format!("\x1b_Gm=0;{}\x1b\\", &encoded[split..]).as_bytes(),
            );
            assert!(!term.receiving_image());
            assert_eq!(log.0.take(), "\x1b_Gi=4,p=1;OK\x1b\\");
            assert_eq!(term.graphics().len(), 1);
            assert_eq!(term.graphics()[0].image.rgba, pixels);
        }
        // A padded group in the middle must not be accepted as a separate
        // valid packet. Keep the old placement intact if validation fails.
        parser.advance(&mut term, b"\x1b_Ga=T,f=32,s=1,v=1,i=4,m=1;/w==\x1b\\");
        assert!(term.receiving_image());
        assert!(log.0.borrow().is_empty());
        parser.advance(&mut term, b"\x1b_Gm=0;AP8A\x1b\\");
        assert!(!term.receiving_image());
        assert!(log.0.take().contains("EINVAL"));
        assert_eq!(term.graphics()[0].image.rgba, pixels);
    }
}
