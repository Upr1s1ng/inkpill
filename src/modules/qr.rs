//! A QR code for one short address: always version 4 (33 modules), error correction L, bytes.
//! That holds 78 characters, plenty for an address on the home network.

/// Modules per side.
pub const SIDE: usize = 33;
const DATA: usize = 80;
const ECC: usize = 20;
pub const MOST: usize = 78;

type Grid = [[bool; SIDE]; SIDE];

fn gf_mul(a: u8, b: u8) -> u8 {
    let (mut a, mut b, mut r) = (a as u16, b, 0u16);
    while b > 0 {
        if b & 1 == 1 {
            r ^= a;
        }
        a <<= 1;
        if a & 0x100 != 0 {
            a ^= 0x11D;
        }
        b >>= 1;
    }
    r as u8
}

/// Reed-Solomon remainder.
fn ecc(data: &[u8]) -> [u8; ECC] {
    // Product of (x - 2^i), highest power left out.
    let mut gen = [0u8; ECC];
    gen[ECC - 1] = 1;
    let mut root = 1u8;
    for _ in 0..ECC {
        for i in 0..ECC {
            gen[i] = gf_mul(gen[i], root) ^ gen.get(i + 1).copied().unwrap_or(0);
        }
        root = gf_mul(root, 2);
    }
    let mut rem = [0u8; ECC];
    for d in data {
        let f = d ^ rem[0];
        rem.rotate_left(1);
        rem[ECC - 1] = 0;
        for (r, g) in rem.iter_mut().zip(gen) {
            *r ^= gf_mul(g, f);
        }
    }
    rem
}

fn mask(m: usize, x: usize, y: usize) -> bool {
    match m {
        0 => (x + y).is_multiple_of(2),
        1 => y.is_multiple_of(2),
        2 => x.is_multiple_of(3),
        3 => (x + y).is_multiple_of(3),
        4 => (y / 2 + x / 3).is_multiple_of(2),
        5 => x * y % 2 + x * y % 3 == 0,
        6 => (x * y % 2 + x * y % 3).is_multiple_of(2),
        _ => ((x + y) % 2 + x * y % 3).is_multiple_of(2),
    }
}

#[allow(clippy::needless_range_loop)]
/// Finder, alignment and timing patterns. `None` = free for data, `Some` = taken.
fn frame() -> [[Option<bool>; SIDE]; SIDE] {
    let mut g = [[None; SIDE]; SIDE];
    for i in 0..SIDE {
        g[6][i] = Some(i % 2 == 0);
        g[i][6] = Some(i % 2 == 0);
    }
    for (cx, cy) in [(3i32, 3i32), (SIDE as i32 - 4, 3), (3, SIDE as i32 - 4)] {
        for y in cy - 4..=cy + 4 {
            for x in cx - 4..=cx + 4 {
                if (0..SIDE as i32).contains(&x) && (0..SIDE as i32).contains(&y) {
                    let d = (x - cx).abs().max((y - cy).abs());
                    g[y as usize][x as usize] = Some(d != 2 && d != 4);
                }
            }
        }
    }
    for y in 24..=28usize {
        for x in 24..=28usize {
            g[y][x] = Some(x.abs_diff(26).max(y.abs_diff(26)) != 1);
        }
    }
    // Room for the format bits, and the module that is always dark.
    for i in 0..9 {
        for (x, y) in [(8, i), (i, 8)] {
            g[y][x].get_or_insert(false);
        }
    }
    for i in SIDE - 8..SIDE {
        g[8][i] = Some(false);
        g[i][8] = Some(false);
    }
    g[SIDE - 8][8] = Some(true);
    g
}

#[allow(clippy::needless_range_loop)]
fn put_format(g: &mut Grid, m: usize) {
    // Level L is 01.
    let data = 0b01000 | m as u32;
    let mut rem = data;
    for _ in 0..10 {
        rem = (rem << 1) ^ ((rem >> 9) * 0x537);
    }
    let bits = (data << 10 | rem) ^ 0x5412;
    let bit = |i: usize| bits >> i & 1 == 1;
    for i in 0..6 {
        g[i][8] = bit(i);
    }
    (g[7][8], g[8][8], g[8][7]) = (bit(6), bit(7), bit(8));
    for i in 9..15 {
        g[8][14 - i] = bit(i);
    }
    for i in 0..8 {
        g[8][SIDE - 1 - i] = bit(i);
    }
    for i in 8..15 {
        g[SIDE - 15 + i][8] = bit(i);
    }
}

/// How hard a code is to read: long runs, blocks, shapes like the corners, uneven ink.
fn penalty(g: &Grid) -> usize {
    let mut p = 0;
    let mut dark = 0;
    for a in 0..SIDE {
        for line in [
            std::array::from_fn::<bool, SIDE, _>(|b| g[a][b]),
            std::array::from_fn(|b| g[b][a]),
        ] {
            let mut run = 1;
            for i in 1..=SIDE {
                if i < SIDE && line[i] == line[i - 1] {
                    run += 1;
                } else {
                    p += if run >= 5 { run - 2 } else { 0 };
                    run = 1;
                }
            }
            for w in line.windows(11) {
                let s = w.iter().fold(0u32, |v, b| v << 1 | *b as u32);
                p += if s == 0b10111010000 || s == 0b00001011101 {
                    40
                } else {
                    0
                };
            }
        }
        dark += g[a].iter().filter(|b| **b).count();
    }
    for y in 1..SIDE {
        for x in 1..SIDE {
            let c = g[y][x];
            p += if g[y - 1][x] == c && g[y][x - 1] == c && g[y - 1][x - 1] == c {
                3
            } else {
                0
            };
        }
    }
    p + (dark * 100 / (SIDE * SIDE)).abs_diff(50) / 5 * 10
}

/// Rows of modules, true = dark. `None` when the text is too long.
pub fn encode(text: &str) -> Option<Vec<[bool; SIDE]>> {
    let t = text.as_bytes();
    if t.len() > MOST {
        return None;
    }
    // Mode 0100, eight bits of length, the bytes, then 0000 and padding.
    let mut words = Vec::with_capacity(DATA + ECC);
    words.push(0x40 | (t.len() as u8 >> 4));
    let mut carry = (t.len() as u8) << 4;
    for b in t {
        words.push(carry | b >> 4);
        carry = b << 4;
    }
    words.push(carry);
    for pad in [0xEC, 0x11].into_iter().cycle().take(DATA - words.len()) {
        words.push(pad);
    }
    words.extend(ecc(&words));

    let base = frame();
    let mut bits = words
        .iter()
        .flat_map(|w| (0..8).rev().map(move |i| w >> i & 1 == 1));
    let mut plain: Grid = [[false; SIDE]; SIDE];
    // Two columns at a time from the right, up and down in turn, past the timing column.
    let mut right = SIDE as i32 - 1;
    let mut up = true;
    while right > 0 {
        if right == 6 {
            right = 5;
        }
        for i in 0..SIDE {
            let y = if up { SIDE - 1 - i } else { i };
            for x in [right as usize, right as usize - 1] {
                plain[y][x] = match base[y][x] {
                    Some(b) => b,
                    None => bits.next().unwrap_or(false),
                };
            }
        }
        up = !up;
        right -= 2;
    }
    for y in 0..SIDE {
        plain[y][6] = base[y][6].unwrap_or(false);
    }
    let best = (0..8)
        .map(|m| {
            let mut g = plain;
            for y in 0..SIDE {
                for x in 0..SIDE {
                    g[y][x] ^= base[y][x].is_none() && mask(m, x, y);
                }
            }
            put_format(&mut g, m);
            g
        })
        .min_by_key(penalty)?;
    Some(best.to_vec())
}

/// The code as a picture: dark on white, with the quiet border scanners need.
pub fn picture(text: &str) -> Option<crate::modules::spotify::CoverImg> {
    const PX: usize = 6;
    const EDGE: usize = 4;
    let code = encode(text)?;
    let side = (SIDE + EDGE * 2) * PX;
    let mut bgra = vec![255u8; side * side * 4];
    for (y, row) in code.iter().enumerate() {
        for (x, _) in row.iter().enumerate().filter(|(_, b)| **b) {
            for py in 0..PX {
                let at = (((y + EDGE) * PX + py) * side + (x + EDGE) * PX) * 4;
                for px in 0..PX {
                    bgra[at + px * 4..at + px * 4 + 3].fill(0);
                }
            }
        }
    }
    Some(crate::modules::spotify::CoverImg {
        w: side as u32,
        h: side as u32,
        bgra,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn check_words_match_the_standard() {
        // Every codeword polynomial is divisible by the generator: its value at each root is 0.
        let data: Vec<u8> = (0..DATA as u8).map(|i| i.wrapping_mul(37) ^ 5).collect();
        let all: Vec<u8> = data.iter().copied().chain(ecc(&data)).collect();
        let mut root = 1u8;
        for _ in 0..ECC {
            assert_eq!(all.iter().fold(0u8, |v, w| gf_mul(v, root) ^ w), 0);
            root = gf_mul(root, 2);
        }
    }

    #[test]
    fn length_limits() {
        assert!(encode(&"a".repeat(MOST)).is_some());
        assert!(encode(&"a".repeat(MOST + 1)).is_none());
        assert!(encode("").is_some());
    }

    /// Writes a few codes as text, for a real decoder to read:
    /// `INKPILL_QR=<folder> cargo test qr_files -- --ignored`.
    #[test]
    #[ignore = "writes files"]
    fn qr_files() {
        let dir = std::path::PathBuf::from(std::env::var("INKPILL_QR").unwrap());
        for (i, t) in [
            "http://192.168.1.23:50123/abcdefghijklmnopqrstuvwxyz/",
            "http://10.0.0.7:49152/k3k3k3k3k3k3k3k3k3k3k3k3k3/",
            "http://192.168.100.200:65535/zzzzzzzzzzzzzzzzzzzzzzzzzz/",
            "A",
            &"x9".repeat(39),
        ]
        .iter()
        .enumerate()
        {
            let rows: Vec<String> = encode(t)
                .unwrap()
                .iter()
                .map(|r| r.iter().map(|b| if *b { '#' } else { '.' }).collect())
                .collect();
            std::fs::write(
                dir.join(format!("qr{i}.txt")),
                format!("{t}\n{}", rows.join("\n")),
            )
            .unwrap();
        }
    }
}
