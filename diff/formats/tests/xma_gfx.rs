//! XMA and Scaleform against the reference, on the public functions.

use tzvi_formats::gfx::{self as tgfx};
use tzvi_formats::xma::{self as txma};
use vi_ref_formats::gfx::{self as rgfx};
use vi_ref_formats::xma::{self as rxma};

fn tag(code: u16, body: &[u8]) -> Vec<u8> {
    let mut bytes = ((code << 6) | u16::try_from(body.len()).unwrap())
        .to_le_bytes()
        .to_vec();
    bytes.extend(body);
    bytes
}

fn movie(tags: &[Vec<u8>]) -> Vec<u8> {
    let mut bytes = b"GFX\x0b\0\0\0\0".to_vec();
    bytes.extend([11 << 3, 0, 0, 0, 0, 0, 0]);
    bytes.extend([0, 30, 1, 0]);
    bytes.extend(tags.concat());
    let len = u32::try_from(bytes.len()).unwrap().to_le_bytes();
    bytes[4..8].copy_from_slice(&len);
    bytes
}

#[test]
fn scaleform_movies_and_shapes_match() {
    let empty = movie(&[]);
    let header: [u8; 8] = empty[..8].try_into().unwrap();
    assert_eq!(
        rgfx::names_movie(&header, empty.len()),
        tgfx::names_movie(&header, empty.len())
    );

    let own = [
        tag(26, &[0b110, 1, 0, 2, 1, 0]),
        tag(26, &[0b011, 1, 0, 3, 0]),
        tag(26, &[0x46, 2, 0, 9, 0]),
        tag(1, &[]),
        tag(26, &[0b101, 1, 0, 0]),
        tag(28, &[1, 0]),
        tag(70, &[0, 0, 4, 0]),
        tag(0, &[]),
    ]
    .concat();
    let sprite = [&[5, 0, 2, 0][..], &own].concat();
    let bytes = movie(&[
        tag(39, &sprite),
        tag(32, &[3, 0, 0xAA]),
        tag(76, &[&[1, 0, 3, 0][..], b"hud\0"].concat()),
        tag(0, &[]),
    ]);
    let left = rgfx::Movie::parse(&bytes).unwrap();
    let right = tgfx::Movie::parse(&bytes).unwrap();
    assert_eq!(left.shape_counts(), right.shape_counts());
    assert_eq!(left.defines_buttons(), right.defines_buttons());
    assert_eq!(format!("{:?}", left.timeline()), format!("{:?}", right.timeline()));
    assert_eq!(format!("{:?}", left.sprites()), format!("{:?}", right.sprites()));
    assert_eq!(format!("{:?}", left.classes()), format!("{:?}", right.classes()));

    let contour = rgfx::Contour {
        start: rgfx::Point { x: 0, y: 0 },
        edges: vec![
            rgfx::Edge::Line(rgfx::Point { x: 40, y: 0 }),
            rgfx::Edge::Curve {
                control: rgfx::Point { x: 20, y: 30 },
                to: rgfx::Point { x: 0, y: 40 },
            },
            rgfx::Edge::Line(rgfx::Point { x: 0, y: 0 }),
        ],
    };
    let same = tgfx::Contour {
        start: tgfx::Point { x: 0, y: 0 },
        edges: vec![
            tgfx::Edge::Line(tgfx::Point { x: 40, y: 0 }),
            tgfx::Edge::Curve {
                control: tgfx::Point { x: 20, y: 30 },
                to: tgfx::Point { x: 0, y: 40 },
            },
            tgfx::Edge::Line(tgfx::Point { x: 0, y: 0 }),
        ],
    };
    let body_r = rgfx::shape(3, [9, 8, 7, 255], &[contour]).unwrap();
    let body_t = tgfx::shape(3, [9, 8, 7, 255], &[same]).unwrap();
    let replaced_r = left.replace_shapes(&[body_r]).unwrap();
    let replaced_t = right.replace_shapes(&[body_t]).unwrap();
    assert_eq!(replaced_r, replaced_t);
}

fn put_be(data: &mut [u8], at: usize, value: u32) {
    data[at..at + 4].copy_from_slice(&value.to_be_bytes());
}

/// One packet whose first frame is 32 bits, length field included.
fn one_frame_packet() -> Vec<u8> {
    let mut data = vec![0u8; rxma::PACKET_BYTES];
    put_be(&mut data, 0, 1 << 26);
    // 15-bit length 32, MSB first, starting at bit 32.
    data[4] = 0b0000_0001;
    data[5] = 0b0000_0000;
    data
}

#[test]
fn xma_packets_frames_and_a_fresh_decoder_match() {
    let data = one_frame_packet();
    let left = rxma::packet(&data, 0).unwrap();
    let right = txma::packet(&data, 0).unwrap();
    assert_eq!(
        (left.frames, left.first_frame_bit, left.skip),
        (right.frames, right.first_frame_bit, right.skip)
    );
    assert!(rxma::packet(&data, 1).is_none() && txma::packet(&data, 1).is_none());

    let start = 32;
    let lf = rxma::read_frame(&data, start).unwrap();
    let rf = txma::read_frame(&data, start).unwrap();
    assert_eq!((lf.bits, lf.start, lf.next, &lf.data), (rf.bits, rf.start, rf.next, &rf.data));

    let mut ld = rxma::Decoder::new(2, 48_000);
    let mut rd = txma::Decoder::new(2, 48_000);
    let mut ls = Vec::new();
    let mut rs = Vec::new();
    let le = ld.decode(&lf.data, lf.bits, &mut ls);
    let re = rd.decode(&rf.data, rf.bits, &mut rs);
    assert_eq!(ls, rs);
    assert_eq!(le.map_err(|e| e.0), re.map_err(|e| e.0));

    let lc = ld.carry();
    let rc = rd.carry();
    assert_eq!(lc.block_len, rc.block_len);
    assert_eq!(lc.samples, rc.samples);
    assert!(ld.resume(&lc) && rd.resume(&rc));
    ld.flush(&mut ls);
    rd.flush(&mut rs);
    assert_eq!(ls, rs);

    assert_eq!(
        rxma::Decoder::new(1, 48_000).channels(),
        txma::Decoder::new(1, 48_000).channels()
    );
}
