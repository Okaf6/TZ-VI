//! RDNA2 (GFX10.3) texture placement and copies between tiled memory and
//! linear rows. Block sizes, mip tails and micro-tile bits follow AMD
//! addrlib (`ComputeSurfaceInfoMacroTiled`, `HwlComputeSurfaceInfoLinear`,
//! the RB+ 256-byte patterns). XOR modes take their address-bit masks from
//! [`crate::xor_patterns`].

use std::sync::OnceLock;

use crate::avx2_copies;
use crate::xor_patterns::{XOR_PATTERNS, XorPattern};

/// A swizzle mode, by its hardware number.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Swizzle(pub u32);

impl Swizzle {
    pub const LINEAR: Swizzle = Swizzle(0);
    pub const SW_256B_S: Swizzle = Swizzle(1);
    pub const SW_256B_D: Swizzle = Swizzle(2);
    pub const SW_4KB_S: Swizzle = Swizzle(5);
    pub const SW_4KB_D: Swizzle = Swizzle(6);
    pub const SW_64KB_S: Swizzle = Swizzle(9);
    pub const SW_64KB_D: Swizzle = Swizzle(10);
    pub const SW_64KB_S_T: Swizzle = Swizzle(17);
    pub const SW_64KB_D_T: Swizzle = Swizzle(18);
    pub const SW_4KB_S_X: Swizzle = Swizzle(21);
    pub const SW_4KB_D_X: Swizzle = Swizzle(22);
    pub const SW_4KB_R_X: Swizzle = Swizzle(23);
    pub const SW_64KB_Z_X: Swizzle = Swizzle(24);
    pub const SW_64KB_S_X: Swizzle = Swizzle(25);
    pub const SW_64KB_D_X: Swizzle = Swizzle(26);
    pub const SW_64KB_R_X: Swizzle = Swizzle(27);

    pub fn block_log2(self) -> Option<u32> {
        Some(match self.0 {
            0 => 0,
            1 | 2 => 8,
            5 | 6 | 21..=23 => 12,
            9 | 10 | 17 | 18 | 24..=27 => 16,
            _ => return None,
        })
    }

    fn standard(self) -> bool {
        matches!(self.0, 1 | 5 | 9 | 17 | 21 | 25)
    }

    fn display(self) -> bool {
        matches!(self.0, 2 | 6 | 10 | 18 | 22 | 26)
    }

    fn z_order(self) -> bool {
        self.0 == 24
    }

    pub fn xor(self) -> bool {
        self.0 >= 16
    }

    pub fn name(self) -> &'static str {
        match self.0 {
            0 => "LINEAR",
            1 => "256B_S",
            2 => "256B_D",
            5 => "4KB_S",
            6 => "4KB_D",
            9 => "64KB_S",
            10 => "64KB_D",
            17 => "64KB_S_T",
            18 => "64KB_D_T",
            21 => "4KB_S_X",
            22 => "4KB_D_X",
            23 => "4KB_R_X",
            24 => "64KB_Z_X",
            25 => "64KB_S_X",
            26 => "64KB_D_X",
            27 => "64KB_R_X",
            _ => "?",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Dimension {
    Tex1d,
    Tex2d,
    Tex3d,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    Invalid,
    Unsupported,
    TooSmall,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Desc {
    pub dimension: Dimension,
    pub width: u32,
    pub height: u32,
    pub depth: u32,
    pub mips: u32,
    pub element_bytes: u32,
    pub block: u32,
    pub samples: u32,
    pub swizzle: Swizzle,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Tail {
    pub offset: u32,
    pub x: u32,
    pub y: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Mip {
    pub width: u32,
    pub height: u32,
    pub depth: u32,
    pub pitch: u32,
    pub rows: u32,
    pub depth_pitch: u32,
    pub offset: u64,
    pub tail: Option<Tail>,
}

type Spread = [Vec<u32>; 3];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Layout {
    pub desc: Desc,
    pub block: [u32; 3],
    pub thick: bool,
    pub slices: u32,
    pub slice_size: u64,
    pub size: u64,
    pub alignment: u64,
    pub first_tail_mip: u32,
    pub mips: Vec<Mip>,
    pattern: &'static Spread,
    xor: Option<&'static XorPattern>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PipeConfig {
    Pipes8Packers4,
    Pipes32Packers8,
}

const MAX_MIPS: u32 = 16;
const MAX_EXTENT: u32 = 1 << 14;
const BLOCK_256_2D: [[u32; 2]; 5] = [[16, 16], [16, 8], [8, 8], [8, 4], [4, 4]];
const BLOCK_256_3D: [[u32; 3]; 5] = [[8, 4, 8], [4, 4, 8], [4, 4, 4], [4, 2, 4], [2, 2, 4]];
const BLOCK_1K_3D: [[u32; 3]; 5] = [[16, 8, 8], [8, 8, 8], [8, 8, 4], [8, 4, 4], [4, 4, 4]];
const MICRO: [[&[u8; 16]; 5]; 3] = [
    [
        b"x0x1x2x3y0y1y2y3",
        b"--x0x1x2y0y1y2x3",
        b"----x0x1y0y1y2x2",
        b"------x0y0y1x1x2",
        b"--------y0y1x0x1",
    ],
    [
        b"x0x1x2y1y0y2x3y3",
        b"--x0x1x2y0y1y2x3",
        b"----x0x1y0y1x2y2",
        b"------x0y0x1x2y1",
        b"--------x0y0x1y1",
    ],
    [
        b"x0x1z0y0z1y1x2z2",
        b"--x0z0y0z1y1x1z2",
        b"----x0y0z0y1x1z1",
        b"------x0z0y0x1z1",
        b"--------z0y0x0z1",
    ],
];
static EMPTY: Spread = [const { Vec::new() }; 3];

fn dim(texels: u32, mip: u32, block: u32) -> u32 {
    (texels >> mip).max(1).div_ceil(block)
}

fn padded_dim(texels: u32, mip: u32, block: u32) -> u32 {
    texels.max(1).div_ceil(block).div_ceil(1 << mip)
}

fn pattern_bits(kind: usize, element_log2: u32, block_log2: u32) -> [Vec<u32>; 3] {
    let mut axes: [Vec<u32>; 3] = Default::default();
    let micro = MICRO[kind][element_log2 as usize];
    for bit in 0..8u32 {
        let axis_ch = micro[2 * bit as usize];
        let index_ch = micro[2 * bit as usize + 1];
        let axis = match axis_ch {
            b'x' => 0,
            b'y' => 1,
            b'z' => 2,
            _ => continue,
        };
        let index = usize::from(index_ch - b'0');
        if axes[axis].len() <= index {
            axes[axis].resize(index + 1, 0);
        }
        axes[axis][index] = bit;
    }
    let order: &[usize] = if kind == 2 { &[1, 0, 2] } else { &[1, 0] };
    for (bit, axis) in (8..block_log2).zip(order.iter().cycle()) {
        axes[*axis].push(bit);
    }
    axes
}

fn spread(bits: &[u32]) -> Vec<u32> {
    (0..1u32 << bits.len())
        .map(|coord| {
            bits.iter()
                .enumerate()
                .map(|(i, &to)| ((coord >> i) & 1) << to)
                .sum()
        })
        .collect()
}

fn shared_pattern(kind: usize, element_log2: u32, block_log2: u32) -> &'static Spread {
    static PATTERNS: [[[OnceLock<Spread>; 5]; 3]; 3] =
        [const { [const { [const { OnceLock::new() }; 5] }; 3] }; 3];
    let block_index = ((block_log2 - 8) / 4) as usize;
    PATTERNS[kind][block_index][element_log2 as usize].get_or_init(|| {
        let bits = pattern_bits(kind, element_log2, block_log2);
        [spread(&bits[0]), spread(&bits[1]), spread(&bits[2])]
    })
}

fn xor_family(swizzle: Swizzle, thick: bool) -> Option<usize> {
    Some(match (swizzle.0, thick) {
        (21, false) => 0,
        (22, false) => 1,
        (17, false) => 2,
        (18, false) => 3,
        (24, _) => 4,
        (25, false) => 5,
        (26, false) => 6,
        (27, _) => 7,
        (21, true) => 8,
        (17, true) => 9,
        (25, true) => 10,
        (26, true) => 11,
        _ => return None,
    })
}

fn xor_offset(pattern: &XorPattern, bits: u32, x: u32, y: u32, z: u32) -> u64 {
    pattern[..bits as usize]
        .iter()
        .enumerate()
        .map(|(i, &[px, py, pz])| {
            let parity = (x & u32::from(px)) ^ (y & u32::from(py)) ^ (z & u32::from(pz));
            u64::from(parity.count_ones() & 1) << i
        })
        .sum()
}

fn xor_coordinate(
    pattern: &XorPattern,
    block: [u32; 3],
    origin: [u32; 3],
    within: u32,
) -> Option<[u32; 3]> {
    let pack = |[x, y, z]: [u32; 3]| u64::from(x) | (u64::from(y) << 16) | (u64::from(z) << 32);
    let mut coordinate = pack(origin);
    let mut unknown = pack(block.map(|size| size - 1));
    while unknown != 0 {
        let before = unknown;
        for (bit, row) in pattern.iter().enumerate() {
            let mask = pack(row.map(u32::from));
            let missing = mask & unknown;
            if missing.is_power_of_two() {
                if ((within >> bit) ^ (coordinate & mask).count_ones()) & 1 != 0 {
                    coordinate |= missing;
                }
                unknown ^= missing;
            }
        }
        if unknown == before {
            return None;
        }
    }
    Some([0, 16, 32].map(|shift| ((coordinate >> shift) as u16).into()))
}

struct XorAxes {
    columns: [[u64; 16]; 3],
    x_lo: [u64; 256],
    x_hi: [u64; 256],
}

impl XorAxes {
    fn new(pattern: &XorPattern, bits: u32) -> Self {
        let mut columns = [[0u64; 16]; 3];
        for (i, entry) in pattern[..bits as usize].iter().enumerate() {
            for (axis, &mask) in entry.iter().enumerate() {
                for (k, column) in columns[axis].iter_mut().enumerate() {
                    *column |= u64::from((mask >> k) & 1) << i;
                }
            }
        }
        let byte = |shift: usize| {
            let mut table = [0u64; 256];
            for (value, out) in table.iter_mut().enumerate() {
                *out = (0..8)
                    .filter(|k| (value >> k) & 1 != 0)
                    .fold(0, |acc, k| acc ^ columns[0][shift + k]);
            }
            table
        };
        Self {
            columns,
            x_lo: byte(0),
            x_hi: byte(8),
        }
    }

    fn part(&self, axis: usize, value: u32) -> u64 {
        (0..16)
            .filter(|k| (value >> k) & 1 != 0)
            .fold(0, |acc, k| acc ^ self.columns[axis][k])
    }

    fn x(&self, x: u32) -> u64 {
        self.x_lo[(x & 255) as usize] ^ self.x_hi[((x >> 8) & 255) as usize]
    }
}

impl Layout {
    pub fn new(desc: &Desc) -> Result<Layout, Error> {
        let d = *desc;
        let block_log2 = d.swizzle.block_log2().ok_or(Error::Invalid)?;
        let valid = (1..=MAX_EXTENT).contains(&d.width)
            && (1..=MAX_EXTENT).contains(&d.height)
            && (1..=MAX_EXTENT).contains(&d.depth)
            && (1..=MAX_MIPS).contains(&d.mips)
            && d.element_bytes.is_power_of_two()
            && d.element_bytes <= 16
            && matches!(d.block, 1 | 4)
            && d.samples.is_power_of_two()
            && d.samples <= 8
            && (d.samples == 1
                || (d.block == 1
                    && d.dimension == Dimension::Tex2d
                    && d.mips == 1
                    && d.swizzle != Swizzle::LINEAR))
            && (d.dimension != Dimension::Tex1d || (d.height == 1 && d.block == 1))
            && (d.dimension != Dimension::Tex3d
                || matches!(d.swizzle.0, 0 | 5 | 9 | 17 | 21 | 24..=27));
        if !valid {
            return Err(Error::Invalid);
        }
        if block_log2 == 0 {
            Ok(Self::linear(d))
        } else {
            Ok(Self::tiled(d, block_log2))
        }
    }

    fn linear(d: Desc) -> Layout {
        let bpe = u64::from(d.element_bytes);
        let align = 256 / d.element_bytes;
        let three_d = d.dimension == Dimension::Tex3d;
        let mut mips = Vec::with_capacity(d.mips as usize);
        let mut offset = 0u64;
        for i in (0..d.mips).rev() {
            let height = padded_dim(d.height, i, d.block);
            let pitch = padded_dim(d.width, i, d.block).next_multiple_of(align);
            mips.push(Mip {
                width: dim(d.width, i, d.block),
                height: dim(d.height, i, d.block),
                depth: if three_d { dim(d.depth, i, 1) } else { 1 },
                pitch,
                rows: height,
                depth_pitch: if three_d { d.depth } else { 1 },
                offset,
                tail: None,
            });
            offset += u64::from(pitch) * u64::from(height) * bpe;
        }
        mips.reverse();
        Layout {
            desc: d,
            block: [align, 1, 1],
            thick: false,
            slices: d.depth,
            slice_size: offset,
            size: offset * u64::from(d.depth),
            alignment: 256,
            first_tail_mip: d.mips,
            mips,
            pattern: &EMPTY,
            xor: None,
        }
    }

    fn tiled(d: Desc, block_log2: u32) -> Layout {
        let element_log2 = d.element_bytes.trailing_zeros();
        let bpe = u64::from(d.element_bytes);
        let block_bytes = 1u64 << block_log2;
        let thick = d.dimension == Dimension::Tex3d && (d.swizzle.standard() || d.swizzle.display());
        let block = if thick {
            let amp = (block_log2 - 10) / 3;
            let rest = (block_log2 - 10) % 3;
            let base = BLOCK_1K_3D[element_log2 as usize];
            [
                base[0] << amp,
                base[1] << (amp + rest / 2),
                base[2] << (amp + u32::from(rest != 0)),
            ]
        } else {
            let samples_log2 = d.samples.trailing_zeros();
            let elements_log2 = block_log2 - element_log2 - samples_log2;
            let wide = samples_log2 & 1 == 0 || block_log2 & 1 != 0;
            let width_bits = (elements_log2 + u32::from(wide)) / 2;
            [1 << width_bits, 1 << (elements_log2 - width_bits), 1]
        };
        let slices = d.depth.next_multiple_of(block[2]);
        let three_d = d.dimension == Dimension::Tex3d;
        let mip_depth = |i: u32| if thick { padded_dim(d.depth, i, 1) } else { 1 };
        let depth_of = |i: u32| if three_d { dim(d.depth, i, 1) } else { 1 };
        let width = |i| dim(d.width, i, d.block);
        let height = |i| dim(d.height, i, d.block);
        let padded = |i| (padded_dim(d.width, i, d.block), padded_dim(d.height, i, d.block));
        let mut mips = Vec::with_capacity(d.mips as usize);
        let mut first_tail_mip = d.mips;
        let mut slice_size = 0u64;
        if d.mips == 1 {
            mips.push(Mip {
                width: width(0),
                height: height(0),
                depth: depth_of(0),
                pitch: width(0).next_multiple_of(block[0]),
                rows: height(0).next_multiple_of(block[1]),
                depth_pitch: if three_d { slices } else { 1 },
                offset: 0,
                tail: None,
            });
            slice_size = u64::from(mips[0].pitch)
                * u64::from(mips[0].rows)
                * bpe
                * u64::from(d.samples);
        } else {
            let mut tail_max = block;
            if thick {
                match block_log2 % 3 {
                    0 => tail_max[1] >>= 1,
                    1 => tail_max[0] >>= 1,
                    _ => tail_max[2] >>= 1,
                }
            } else {
                tail_max[0] >>= 1;
            }
            let effective = if thick {
                block_log2 - (block_log2 - 8) / 3
            } else {
                block_log2
            };
            let max_in_tail = match effective {
                8 => 0,
                9..=11 => 1 + (1 << (effective - 9)),
                _ => effective - 4,
            };
            let mut fixed = tail_max;
            if d.swizzle.z_order() && element_log2 <= 1 {
                let small = BLOCK_256_2D[element_log2 as usize];
                fixed[0] /= small[0] / BLOCK_256_2D[2][0];
                fixed[1] /= small[1] / BLOCK_256_2D[2][1];
            }
            let mut sizes = [0u64; MAX_MIPS as usize];
            for i in 0..d.mips {
                let (w, h) = padded(i);
                if w <= fixed[0] && h <= fixed[1] && d.mips - i <= max_in_tail {
                    first_tail_mip = i;
                    slice_size += block_bytes / u64::from(block[2]);
                    break;
                }
                let pitch = w.next_multiple_of(block[0]);
                let rows = h.next_multiple_of(block[1]);
                let depth = mip_depth(i).next_multiple_of(block[2]);
                let one = u64::from(pitch) * u64::from(rows) * bpe;
                slice_size += one;
                sizes[i as usize] = one * u64::from(block[2]);
                mips.push(Mip {
                    width: width(i),
                    height: height(i),
                    depth: depth_of(i),
                    pitch,
                    rows,
                    depth_pitch: if three_d { depth } else { 1 },
                    offset: 0,
                    tail: None,
                });
            }
            let mut offset = if first_tail_mip < d.mips { block_bytes } else { 0 };
            for i in (0..first_tail_mip as usize).rev() {
                mips[i].offset = offset;
                offset += sizes[i];
            }
            let micro = if thick {
                let b = BLOCK_256_3D[element_log2 as usize];
                [b[0], b[1]]
            } else {
                BLOCK_256_2D[element_log2 as usize]
            };
            let (mut pitch, mut rows) = (tail_max[0], tail_max[1]);
            for i in first_tail_mip..d.mips {
                let m = max_in_tail - 1 - (i - first_tail_mip);
                let tail_offset = if m > 6 { 16 << m } else { m << 8 };
                let bits = |from: u32| {
                    (0..6)
                        .map(|b| ((tail_offset >> (from + 2 * b)) & 1) << b)
                        .sum()
                };
                let (mut x, mut y): (u32, u32) = (bits(9), bits(8));
                if block_log2 & 1 != 0 {
                    std::mem::swap(&mut x, &mut y);
                    if element_log2 & 1 != 0 {
                        y = (y << 1) | (x & 1);
                        x >>= 1;
                    }
                }
                mips.push(Mip {
                    width: width(i),
                    height: height(i),
                    depth: depth_of(i),
                    pitch,
                    rows,
                    depth_pitch: if thick {
                        mip_depth(i).next_multiple_of(BLOCK_256_3D[element_log2 as usize][2])
                    } else {
                        1
                    },
                    offset: 0,
                    tail: Some(Tail {
                        offset: tail_offset,
                        x: x * micro[0],
                        y: y * micro[1],
                    }),
                });
                pitch = (pitch >> 1).max(micro[0]);
                rows = (rows >> 1).max(micro[1]);
            }
        }
        let slab = if thick { u64::from(block[2]) } else { 1 };
        let slice_size = slice_size * slab;
        let slices = slices / block[2];
        let addressable = !d.swizzle.xor() && d.samples == 1;
        let pattern = if addressable {
            let kind = if thick { 2 } else { usize::from(d.swizzle.display()) };
            shared_pattern(kind, element_log2, block_log2)
        } else {
            &EMPTY
        };
        Layout {
            desc: d,
            block,
            thick,
            slices,
            slice_size,
            size: slice_size * u64::from(slices),
            alignment: block_bytes,
            first_tail_mip,
            mips,
            pattern,
            xor: None,
        }
    }

    pub fn configure_xor(&mut self, config: PipeConfig) {
        let d = &self.desc;
        if !d.swizzle.xor() || d.samples != 1 {
            return;
        }
        let Some(family) = xor_family(d.swizzle, self.thick) else {
            return;
        };
        let console = match config {
            PipeConfig::Pipes8Packers4 => 0,
            PipeConfig::Pipes32Packers8 => 1,
        };
        let element_log2 = d.element_bytes.trailing_zeros() as usize;
        self.xor = Some(&XOR_PATTERNS[console][family][element_log2]);
    }

    /// Byte offsets inside one block for x, y and z. Empty on a linear layout.
    pub fn pattern_tables(&self) -> [&[u32]; 3] {
        [&self.pattern[0], &self.pattern[1], &self.pattern[2]]
    }

    pub fn addressable(&self) -> bool {
        self.desc.swizzle == Swizzle::LINEAR || !self.pattern[0].is_empty() || self.xor.is_some()
    }

    fn split(&self, z: u32) -> (u32, u32) {
        if self.thick {
            (z / self.block[2], z % self.block[2])
        } else {
            (z, 0)
        }
    }

    pub fn offset(&self, mip: u32, x: u32, y: u32, z: u32) -> Result<u64, Error> {
        let m = self.mips.get(mip as usize).ok_or(Error::Invalid)?;
        let depth = if self.desc.dimension == Dimension::Tex3d {
            m.depth
        } else {
            self.slices
        };
        let inside = x < m.width && y < m.height && z < depth;
        if !inside || !self.addressable() {
            return Err(if inside { Error::Unsupported } else { Error::Invalid });
        }
        if let Some(pattern) = self.xor {
            return Ok(self.xor_address(pattern, m, x, y, z));
        }
        let (slice, z) = self.split(z);
        let base = u64::from(slice) * self.slice_size + m.offset;
        if self.desc.swizzle == Swizzle::LINEAR {
            let row = u64::from(y) * u64::from(m.pitch) + u64::from(x);
            return Ok(base + row * u64::from(self.desc.element_bytes));
        }
        Ok(base + self.row(m, y, z) + self.column(m, x))
    }

    fn xor_address(&self, pattern: &XorPattern, m: &Mip, x: u32, y: u32, z: u32) -> u64 {
        let [bw, bh, _] = self.block;
        let log2 = self.alignment.trailing_zeros();
        let (x, y) = (x + m.tail.map_or(0, |t| t.x), y + m.tail.map_or(0, |t| t.y));
        let (slice, _) = self.split(z);
        let blocks = u64::from(y / bh) * u64::from(m.pitch / bw) + u64::from(x / bw);
        u64::from(slice) * self.slice_size + m.offset + (blocks << log2) + xor_offset(pattern, log2, x, y, z)
    }

    fn row(&self, m: &Mip, y: u32, z: u32) -> u64 {
        let [bw, bh, _] = self.block;
        let log2 = self.alignment.trailing_zeros();
        let y = y + m.tail.map_or(0, |t| t.y);
        let blocks = u64::from(y / bh) * u64::from(m.pitch / bw);
        (blocks << log2) + u64::from(self.pattern[1][(y % bh) as usize] | self.pattern[2][z as usize])
    }

    fn column(&self, m: &Mip, x: u32) -> u64 {
        let bw = self.block[0];
        let x = x + m.tail.map_or(0, |t| t.x);
        (u64::from(x / bw) << self.alignment.trailing_zeros())
            + u64::from(self.pattern[0][(x % bw) as usize])
    }

    pub fn subresource_depth(&self, mip: u32) -> u32 {
        self.mips.get(mip as usize).map_or(0, |m| m.depth)
    }

    pub fn bytes_from(&self, first: u32) -> u64 {
        let whole = first == 0
            || self.slices != 1
            || self.thick
            || self.desc.dimension == Dimension::Tex3d
            || self.desc.samples != 1
            || first >= self.desc.mips;
        if whole {
            return self.size;
        }
        self.mips[first as usize..]
            .iter()
            .map(|m| match m.tail {
                Some(_) => self.alignment,
                None => {
                    m.offset
                        + u64::from(m.pitch)
                            * u64::from(m.rows)
                            * u64::from(self.desc.element_bytes)
                }
            })
            .max()
            .unwrap_or(self.size)
            .min(self.size)
    }

    pub fn detile(
        &self,
        tiled: &[u8],
        mip: u32,
        slice: u32,
        linear: &mut [u8],
        row_pitch: usize,
        depth_pitch: usize,
    ) -> Result<(), Error> {
        self.walk::<true>(tiled, linear, mip, slice, row_pitch, depth_pitch)
    }

    pub fn tile(
        &self,
        tiled: &mut [u8],
        mip: u32,
        slice: u32,
        linear: &[u8],
        row_pitch: usize,
        depth_pitch: usize,
    ) -> Result<(), Error> {
        self.walk::<false>(linear, tiled, mip, slice, row_pitch, depth_pitch)
    }

    fn walk<const DETILE: bool>(
        &self,
        src: &[u8],
        dst: &mut [u8],
        mip: u32,
        slice: u32,
        row_pitch: usize,
        depth_pitch: usize,
    ) -> Result<(), Error> {
        let m = self.mips.get(mip as usize).ok_or(Error::Invalid)?;
        let depth = m.depth;
        let first = if self.desc.dimension == Dimension::Tex3d {
            if slice != 0 {
                return Err(Error::Invalid);
            }
            0
        } else {
            slice
        };
        if first >= self.slices {
            return Err(Error::Invalid);
        }
        if !self.addressable() {
            return Err(Error::Unsupported);
        }
        let n = self.desc.element_bytes as usize;
        let bytes = m.width as usize * n;
        let slice_bytes = (m.height as usize - 1)
            .checked_mul(row_pitch)
            .and_then(|offset| offset.checked_add(bytes))
            .ok_or(Error::TooSmall)?;
        if depth > 1 && depth_pitch < slice_bytes {
            return Err(Error::TooSmall);
        }
        let need = (depth as usize - 1)
            .checked_mul(depth_pitch)
            .and_then(|offset| offset.checked_add(slice_bytes))
            .ok_or(Error::TooSmall)?;
        let (tiled_len, linear_len) = if DETILE {
            (src.len(), dst.len())
        } else {
            (dst.len(), src.len())
        };
        let tiled_need = if DETILE { self.bytes_from(mip) } else { self.size };
        if tiled_len < tiled_need as usize || linear_len < need || row_pitch < bytes {
            return Err(Error::TooSmall);
        }
        let wide = avx2_copies();
        if let Some(pattern) = self.xor {
            self.walk_xor::<DETILE>(pattern, src, dst, m, first, row_pitch, depth_pitch, wide);
            return Ok(());
        }
        let linear = self.desc.swizzle == Swizzle::LINEAR;
        let mut runs = Vec::new();
        if !linear {
            let mut first_linear = 0usize;
            let mut first_tiled = self.column(m, 0) as usize;
            for x in 1..m.width {
                let offset = self.column(m, x) as usize;
                let at = x as usize * n;
                if offset != first_tiled + (at - first_linear) {
                    runs.push((first_tiled, first_linear, at - first_linear));
                    first_tiled = offset;
                    first_linear = at;
                }
            }
            runs.push((first_tiled, first_linear, bytes - first_linear));
        }
        let (body, last) = runs.split_at(runs.len().saturating_sub(1));
        let chunk = body.first().map(|run| run.2).filter(|&size| {
            body.iter()
                .all(|&(offset, _, len)| len == size && offset.is_multiple_of(size))
        });
        // 64KB_D with 4-byte elements runs in 16-byte pieces. The pair path
        // is off unless TZVI_FORMATS_PAIR=1.
        let pair = chunk == Some(16) && pair_16();
        for z in 0..depth {
            let (s, inner) = self.split(first + z);
            let base = u64::from(s) * self.slice_size + m.offset;
            for y in 0..m.height {
                let linear_row = z as usize * depth_pitch + y as usize * row_pitch;
                if linear {
                    let tiled_row = base + u64::from(y) * u64::from(m.pitch) * n as u64;
                    copy_bytes::<DETILE>(src, dst, tiled_row as usize, linear_row, bytes, wide);
                } else {
                    let tiled_row = (base + self.row(m, y, inner)) as usize;
                    match chunk {
                        Some(8) if tiled_row.is_multiple_of(8) => {
                            copy_fixed_runs::<8, DETILE>(src, dst, body, tiled_row, linear_row)
                        }
                        Some(16) if tiled_row.is_multiple_of(16) => {
                            if pair {
                                copy_pairs::<DETILE>(src, dst, body, tiled_row, linear_row);
                            } else {
                                copy_fixed_runs::<16, DETILE>(src, dst, body, tiled_row, linear_row);
                            }
                        }
                        Some(32) if tiled_row.is_multiple_of(32) => {
                            copy_fixed_runs::<32, DETILE>(src, dst, body, tiled_row, linear_row)
                        }
                        _ => copy_listed::<DETILE>(src, dst, body, tiled_row, linear_row, wide),
                    }
                    copy_listed::<DETILE>(src, dst, last, tiled_row, linear_row, wide);
                }
            }
        }
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn walk_xor<const DETILE: bool>(
        &self,
        pattern: &XorPattern,
        src: &[u8],
        dst: &mut [u8],
        m: &Mip,
        first: u32,
        row_pitch: usize,
        depth_pitch: usize,
        wide: bool,
    ) {
        let n = self.desc.element_bytes as usize;
        let element_log2 = n.trailing_zeros();
        let bits = self.alignment.trailing_zeros() as usize;
        let plain = |i: u32| {
            let at = (element_log2 + i) as usize;
            at < bits
                && pattern[..bits].iter().enumerate().all(|(b, &[px, py, pz])| {
                    let mine = (px >> i) & 1 != 0;
                    if b == at {
                        mine && px == 1 << i && py == 0 && pz == 0
                    } else {
                        !mine
                    }
                })
        };
        let run = 1u32 << (0..16).take_while(|&i| plain(i)).count();
        let (tail_x, tail_y) = m.tail.map_or((0, 0), |t| (t.x, t.y));
        let axis = XorAxes::new(pattern, bits as u32);
        let [bw, bh, _] = self.block;
        let log2 = bits as u32;
        let columns = u64::from(m.pitch / bw);
        let bw_log2 = bw.trailing_zeros();
        for z in 0..m.depth {
            let (slice, _) = self.split(first + z);
            let slice_base = u64::from(slice) * self.slice_size + m.offset;
            let oz = axis.part(2, first + z);
            for y in 0..m.height {
                let linear_row = z as usize * depth_pitch + y as usize * row_pitch;
                let ty = y + tail_y;
                let row_base = slice_base + ((u64::from(ty / bh) * columns) << log2);
                let oyz = axis.part(1, ty) ^ oz;
                let mut x = 0u32;
                while x < m.width {
                    let len = if (x + tail_x) & (run - 1) == 0 && x + run <= m.width {
                        run
                    } else {
                        1
                    };
                    let tx = x + tail_x;
                    let tiled = row_base + (u64::from(tx >> bw_log2) << log2) + (axis.x(tx) ^ oyz);
                    let at = linear_row + x as usize * n;
                    copy_bytes::<DETILE>(src, dst, tiled as usize, at, len as usize * n, wide);
                    x += len;
                }
            }
        }
    }

    /// What a shader needs to detile one subresource the way `detile` does.
    pub fn detile_params(&self, mip: u32, slice: u32) -> Option<DetileParams> {
        let m = self.mips.get(mip as usize)?;
        let first = if self.desc.dimension == Dimension::Tex3d {
            if slice != 0 {
                return None;
            }
            0
        } else {
            slice
        };
        if first >= self.slices || !self.addressable() || self.size > u64::from(u32::MAX >> 1) {
            return None;
        }
        Some(DetileParams {
            linear: self.desc.swizzle == Swizzle::LINEAR,
            element_bytes: self.desc.element_bytes,
            width: m.width,
            height: m.height,
            depth: m.depth,
            first,
            slab: if self.thick { self.block[2] } else { 1 },
            slice_size: self.slice_size as u32,
            mip_offset: m.offset as u32,
            pitch: m.pitch,
            block_w: self.block[0],
            block_h: self.block[1],
            block_log2: self.alignment.trailing_zeros(),
            tail_x: m.tail.map_or(0, |t| t.x),
            tail_y: m.tail.map_or(0, |t| t.y),
        })
    }

    pub fn coordinate(&self, offset: u64) -> Option<(u32, u32, u32, u32)> {
        if offset >= self.size || !self.addressable() {
            return None;
        }
        let bpe = u64::from(self.desc.element_bytes);
        let (slice, r) = ((offset / self.slice_size) as u32, offset % self.slice_size);
        let holds = |mip: u32, x: u32, y: u32, z: u32| {
            let at = self.offset(mip, x, y, z).ok()?;
            (at <= offset && offset < at + bpe).then_some((mip, x, y, z))
        };
        let [bw, bh, bd] = self.block;
        let z_of = |z_in: u32| if self.thick { slice * bd + z_in } else { slice };
        for (i, m) in self.mips.iter().enumerate() {
            if m.tail.is_some() {
                continue;
            }
            let i = i as u32;
            if self.desc.swizzle == Swizzle::LINEAR {
                let row = u64::from(m.pitch) * bpe;
                let bytes = row * u64::from(m.rows);
                if (m.offset..m.offset + bytes).contains(&r) {
                    let at = r - m.offset;
                    return holds(i, ((at % row) / bpe) as u32, (at / row) as u32, slice);
                }
                continue;
            }
            let per_row = u64::from(m.pitch / bw);
            let bytes = per_row * u64::from(m.rows / bh) * self.alignment;
            if !(m.offset..m.offset + bytes).contains(&r) {
                continue;
            }
            let at = r - m.offset;
            let block = at >> self.alignment.trailing_zeros();
            let within = (at & (self.alignment - 1)) as u32 & !(self.desc.element_bytes - 1);
            let x_base = (block % per_row) as u32 * bw;
            let y_base = (block / per_row) as u32 * bh;
            if let Some(pattern) = self.xor {
                let [x, y, z] = xor_coordinate(pattern, self.block, [x_base, y_base, z_of(0)], within)?;
                return holds(i, x, y, z);
            }
            let part = |axis: usize| -> Option<u32> {
                let mask = self.pattern[axis].iter().fold(0, |m, &v| m | v);
                let bits = within & mask;
                self.pattern[axis].iter().position(|&v| v == bits).map(|p| p as u32)
            };
            let (xi, yi, zi) = (part(0)?, part(1)?, part(2).unwrap_or(0));
            return holds(i, x_base + xi, y_base + yi, z_of(zi));
        }
        if r >= self.alignment {
            return None;
        }
        let depth = if self.thick { bd } else { 1 };
        for i in self.first_tail_mip..self.mips.len() as u32 {
            let m = &self.mips[i as usize];
            for z_in in 0..depth.min(m.depth.max(1)) {
                for y in 0..m.height {
                    for x in 0..m.width {
                        if let Some(found) = holds(i, x, y, z_of(z_in)) {
                            return Some(found);
                        }
                    }
                }
            }
        }
        None
    }
}

fn copy_bytes<const DETILE: bool>(
    src: &[u8],
    dst: &mut [u8],
    tiled: usize,
    linear: usize,
    len: usize,
    wide: bool,
) {
    let (from, to) = if DETILE { (tiled, linear) } else { (linear, tiled) };
    if wide && len == 32 {
        unsafe { avx2_move(src.as_ptr().add(from), dst.as_mut_ptr().add(to)) };
        return;
    }
    dst[to..][..len].copy_from_slice(&src[from..][..len]);
}

fn copy_listed<const DETILE: bool>(
    src: &[u8],
    dst: &mut [u8],
    runs: &[(usize, usize, usize)],
    tiled_row: usize,
    linear_row: usize,
    wide: bool,
) {
    for &(tiled, linear, len) in runs {
        copy_bytes::<DETILE>(src, dst, tiled_row + tiled, linear_row + linear, len, wide);
    }
}

/// Two 16-byte tiled runs stored as one 32-byte linear move.
///
/// `TZVI_FORMATS_PAIR=1` turns this on. The default stays the scalar copy:
/// the two tiled addresses are not adjacent, so this is two loads plus an
/// insert, and that has not beaten one 16-byte load and one 16-byte store.
fn pair_16() -> bool {
    !crate::scalar_forced()
        && std::is_x86_feature_detected!("avx2")
        && matches!(std::env::var("TZVI_FORMATS_PAIR").as_deref(), Ok("1"))
}

/// One bounds check for the whole row, then fixed-size moves.
///
/// A 64KB_D display tile of 4-byte elements uses `----x0x1y0y1x2y2`. Address
/// bits 2 and 3 are x0 and x1, so four texels are 16 contiguous bytes. The
/// next x bit sits after a y bit, 64 bytes further on, so the next run is
/// not the next 16 bytes. Each 16 bytes of output is one aligned load and
/// one aligned store. There is no gather and no per-texel loop. A 32-byte
/// AVX2 load would include texels from the next row of the microtile.
fn copy_fixed_runs<const N: usize, const DETILE: bool>(
    src: &[u8],
    dst: &mut [u8],
    runs: &[(usize, usize, usize)],
    tiled_row: usize,
    linear_row: usize,
) {
    if DETILE {
        let tiled = src.as_chunks::<N>().0;
        let linear = dst[linear_row..][..runs.len() * N].as_chunks_mut::<N>().0;
        for (out, &(offset, ..)) in linear.iter_mut().zip(runs) {
            *out = tiled[(tiled_row + offset) / N];
        }
    } else {
        let tiled = dst.as_chunks_mut::<N>().0;
        let linear = src[linear_row..][..runs.len() * N].as_chunks::<N>().0;
        for (input, &(offset, ..)) in linear.iter().zip(runs) {
            tiled[(tiled_row + offset) / N] = *input;
        }
    }
}

fn copy_pairs<const DETILE: bool>(
    src: &[u8],
    dst: &mut [u8],
    runs: &[(usize, usize, usize)],
    tiled_row: usize,
    linear_row: usize,
) {
    let bytes = runs.len() * 16;
    let furthest = runs.iter().map(|run| run.0).max().unwrap_or(0);
    if DETILE {
        let _ = &src[tiled_row + furthest..][..16];
        let _ = &mut dst[linear_row..][..bytes];
        unsafe { copy_pairs_detile(src.as_ptr(), dst.as_mut_ptr().add(linear_row), runs, tiled_row) };
    } else {
        let _ = &src[linear_row..][..bytes];
        let _ = &mut dst[tiled_row + furthest..][..16];
        unsafe { copy_pairs_tile(src.as_ptr().add(linear_row), dst.as_mut_ptr(), runs, tiled_row) };
    }
}

#[target_feature(enable = "avx2")]
unsafe fn copy_pairs_detile(
    src: *const u8,
    dst: *mut u8,
    runs: &[(usize, usize, usize)],
    tiled_row: usize,
) {
    use std::arch::x86_64::{
        __m128i, __m256i, _mm256_castsi128_si256, _mm256_inserti128_si256, _mm256_storeu_si256,
        _mm_loadu_si128, _mm_storeu_si128,
    };
    unsafe {
        let mut i = 0;
        while i + 1 < runs.len() {
            let lo = _mm_loadu_si128(src.add(tiled_row + runs[i].0) as *const __m128i);
            let hi = _mm_loadu_si128(src.add(tiled_row + runs[i + 1].0) as *const __m128i);
            let wide = _mm256_inserti128_si256(_mm256_castsi128_si256(lo), hi, 1);
            _mm256_storeu_si256(dst.add(i * 16) as *mut __m256i, wide);
            i += 2;
        }
        if i < runs.len() {
            let value = _mm_loadu_si128(src.add(tiled_row + runs[i].0) as *const __m128i);
            _mm_storeu_si128(dst.add(i * 16) as *mut __m128i, value);
        }
    }
}

#[target_feature(enable = "avx2")]
unsafe fn copy_pairs_tile(
    src: *const u8,
    dst: *mut u8,
    runs: &[(usize, usize, usize)],
    tiled_row: usize,
) {
    use std::arch::x86_64::{
        __m128i, __m256i, _mm256_castsi256_si128, _mm256_extracti128_si256, _mm256_loadu_si256,
        _mm_loadu_si128, _mm_storeu_si128,
    };
    unsafe {
        let mut i = 0;
        while i + 1 < runs.len() {
            let wide = _mm256_loadu_si256(src.add(i * 16) as *const __m256i);
            _mm_storeu_si128(
                dst.add(tiled_row + runs[i].0) as *mut __m128i,
                _mm256_castsi256_si128(wide),
            );
            _mm_storeu_si128(
                dst.add(tiled_row + runs[i + 1].0) as *mut __m128i,
                _mm256_extracti128_si256(wide, 1),
            );
            i += 2;
        }
        if i < runs.len() {
            let value = _mm_loadu_si128(src.add(i * 16) as *const __m128i);
            _mm_storeu_si128(dst.add(tiled_row + runs[i].0) as *mut __m128i, value);
        }
    }
}

#[target_feature(enable = "avx2")]
unsafe fn avx2_move(src: *const u8, dst: *mut u8) {
    use std::arch::x86_64::{__m256i, _mm256_loadu_si256, _mm256_storeu_si256};
    unsafe {
        let value = _mm256_loadu_si256(src as *const __m256i);
        _mm256_storeu_si256(dst as *mut __m256i, value);
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Format {
    pub bytes: u32,
    pub block: u32,
    pub stencil: bool,
}

pub fn format(dxgi: u32) -> Option<Format> {
    let (bytes, block, stencil) = match dxgi {
        1..=4 => (16, 1, false),
        9..=18 => (8, 1, false),
        19..=22 | 44..=47 => (4, 1, true),
        23..=43 | 67 | 87..=93 | 116 | 117 | 189 | 191 => (4, 1, false),
        48..=59 | 85 | 86 | 115 => (2, 1, false),
        118..=120 => (2, 1, true),
        60..=65 | 190 => (1, 1, false),
        70..=72 | 79..=81 => (8, 4, false),
        73..=78 | 82..=84 | 94..=99 => (16, 4, false),
        _ => return None,
    };
    Some(Format { bytes, block, stencil })
}

pub const ALLOW_RENDER_TARGET: u32 = 1;
pub const ALLOW_DEPTH_STENCIL: u32 = 2;
pub const LAYOUT_64KB_UNDEFINED: u32 = 2;
pub const LAYOUT_64KB_STANDARD: u32 = 3;

pub fn layout_swizzle(dimension: Dimension, layout: u32, flags: u32) -> Option<Swizzle> {
    Some(match layout {
        0 if dimension == Dimension::Tex1d => Swizzle::LINEAR,
        0 if flags & ALLOW_DEPTH_STENCIL != 0 => Swizzle::SW_64KB_Z_X,
        0 if flags & ALLOW_RENDER_TARGET != 0 => Swizzle::SW_64KB_R_X,
        0 => Swizzle::SW_4KB_S,
        1 => Swizzle::LINEAR,
        LAYOUT_64KB_UNDEFINED | LAYOUT_64KB_STANDARD
            if dimension != Dimension::Tex1d && flags & ALLOW_DEPTH_STENCIL == 0 =>
        {
            Swizzle::SW_64KB_S
        }
        value if value & !0xff == 0x100 => Swizzle(value & 0xff),
        _ => return None,
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DetileParams {
    pub linear: bool,
    pub element_bytes: u32,
    pub width: u32,
    pub height: u32,
    pub depth: u32,
    pub first: u32,
    pub slab: u32,
    pub slice_size: u32,
    pub mip_offset: u32,
    pub pitch: u32,
    pub block_w: u32,
    pub block_h: u32,
    pub block_log2: u32,
    pub tail_x: u32,
    pub tail_y: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TextureDesc {
    pub dimension: Dimension,
    pub width: u32,
    pub height: u32,
    pub depth_or_array: u32,
    pub mips: u32,
    pub format: u32,
    pub samples: u32,
    pub swizzle: Swizzle,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Plane {
    pub offset: u64,
    pub stencil: bool,
    pub layout: Layout,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Texture {
    pub planes: Vec<Plane>,
    pub size: u64,
    pub alignment: u64,
}

impl Texture {
    pub fn new(desc: &TextureDesc) -> Result<Texture, Error> {
        let f = format(desc.format).ok_or(Error::Invalid)?;
        let depth3d = if desc.dimension == Dimension::Tex3d {
            desc.depth_or_array
        } else {
            1
        };
        let mips = match desc.mips {
            0 => 32 - desc.width.max(desc.height).max(depth3d).max(1).leading_zeros(),
            n => n,
        };
        let plane = |bytes| Desc {
            dimension: desc.dimension,
            width: desc.width,
            height: desc.height,
            depth: desc.depth_or_array,
            mips,
            element_bytes: bytes,
            block: f.block,
            samples: desc.samples.max(1),
            swizzle: desc.swizzle,
        };
        let mut planes = vec![Plane {
            offset: 0,
            stencil: false,
            layout: Layout::new(&plane(f.bytes))?,
        }];
        if f.stencil {
            let layout = Layout::new(&plane(1))?;
            let offset = planes[0].layout.size.next_multiple_of(layout.alignment);
            planes.push(Plane { offset, stencil: true, layout });
        }
        let size = planes.last().map(|p| p.offset + p.layout.size).unwrap_or(0);
        let alignment = planes.iter().map(|p| p.layout.alignment).max().unwrap_or(1);
        Ok(Texture { planes, size, alignment })
    }
}
