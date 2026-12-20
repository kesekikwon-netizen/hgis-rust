//! Pure-Rust RFC 1951 DEFLATE inflate for `.xlsx` ZIP entries.
//!
//! Zero unsafe code; enforces `max_bytes` to prevent zip-bomb allocation.

const LEN_BASE: [usize; 29] = [
    3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115, 131,
    163, 195, 227, 258,
];
const LEN_EXTRA: [u32; 29] = [
    0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0,
];
const DIST_BASE: [usize; 30] = [
    1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537,
    2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577,
];
const DIST_EXTRA: [u32; 30] = [
    0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12, 13,
    13,
];
const CL_ORDER: [usize; 19] = [16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15];

struct Bits<'a> {
    data: &'a [u8],
    pos: usize,
    buf: u64,
    len: u32,
}

impl<'a> Bits<'a> {
    fn new(data: &'a [u8]) -> Self {
        Self { data, pos: 0, buf: 0, len: 0 }
    }

    fn fill(&mut self) {
        while self.len <= 56 && self.pos < self.data.len() {
            self.buf |= u64::from(self.data[self.pos]) << self.len;
            self.pos += 1;
            self.len += 8;
        }
    }

    fn read(&mut self, n: u32) -> Result<u32, &'static str> {
        if n == 0 {
            return Ok(0);
        }
        self.fill();
        if self.len < n {
            return Err("deflate unexpected eof");
        }
        let val = (self.buf & ((1_u64 << n) - 1)) as u32;
        self.buf >>= n;
        self.len -= n;
        Ok(val)
    }

    fn align_byte(&mut self) {
        let drop = self.len % 8;
        self.buf >>= drop;
        self.len -= drop;
    }

    fn read_bytes(&mut self, count: usize) -> Result<Vec<u8>, &'static str> {
        let mut out = Vec::with_capacity(count);
        for _ in 0..count {
            out.push(self.read(8)? as u8);
        }
        Ok(out)
    }
}

struct Huff {
    max_len: usize,
    counts: [u16; 16],
    first_code: [u32; 16],
    first_sym: [usize; 16],
    symbols: Vec<u16>,
}

impl Huff {
    fn build(lengths: &[u8]) -> Result<Self, &'static str> {
        let mut counts = [0_u16; 16];
        let mut max_len = 0_usize;
        for &l in lengths {
            if l > 15 {
                return Err("bad huffman code length");
            }
            if l > 0 {
                counts[l as usize] += 1;
                max_len = max_len.max(l as usize);
            }
        }
        let mut first_code = [0_u32; 16];
        let mut first_sym = [0_usize; 16];
        let mut code = 0_u32;
        let mut sym_off = 0_usize;
        for len in 1..=15 {
            code <<= 1;
            first_code[len] = code;
            first_sym[len] = sym_off;
            code = code.checked_add(u32::from(counts[len])).ok_or("huffman overflow")?;
            if code > (1_u32 << len) {
                return Err("oversubscribed huffman tree");
            }
            sym_off += usize::from(counts[len]);
        }
        let mut offsets = first_sym;
        let mut symbols = vec![0_u16; sym_off];
        for (sym, &l) in lengths.iter().enumerate() {
            if l > 0 {
                let idx = offsets[l as usize];
                symbols[idx] = u16::try_from(sym).map_err(|_| "huffman symbol overflow")?;
                offsets[l as usize] += 1;
            }
        }
        Ok(Self { max_len, counts, first_code, first_sym, symbols })
    }

    fn decode(&self, bits: &mut Bits<'_>) -> Result<u16, &'static str> {
        let mut code = 0_u32;
        for len in 1..=self.max_len {
            code = (code << 1) | bits.read(1)?;
            let count = u32::from(self.counts[len]);
            if count > 0 && code >= self.first_code[len] {
                let off = code - self.first_code[len];
                if off < count {
                    return Ok(self.symbols[self.first_sym[len] + off as usize]);
                }
            }
        }
        Err("invalid huffman code")
    }
}

fn fixed_tables() -> Result<(Huff, Huff), &'static str> {
    let mut ll = [0_u8; 288];
    ll[..144].fill(8);
    ll[144..256].fill(9);
    ll[256..280].fill(7);
    ll[280..288].fill(8);
    Ok((Huff::build(&ll)?, Huff::build(&[5_u8; 32])?))
}

fn dynamic_tables(bits: &mut Bits<'_>) -> Result<(Huff, Huff), &'static str> {
    let hlit = bits.read(5)? as usize + 257;
    let hdist = bits.read(5)? as usize + 1;
    let hclen = bits.read(4)? as usize + 4;
    let mut cl_lens = [0_u8; 19];
    for &idx in &CL_ORDER[..hclen] {
        cl_lens[idx] = bits.read(3)? as u8;
    }
    let cl_huff = Huff::build(&cl_lens)?;
    let total = hlit + hdist;
    let mut lens = Vec::with_capacity(total);
    while lens.len() < total {
        let sym = cl_huff.decode(bits)?;
        match sym {
            0..=15 => lens.push(sym as u8),
            16 => {
                let prev = *lens.last().ok_or("bad rle code 16")?;
                let repeat = bits.read(2)? as usize + 3;
                if lens.len() + repeat > total {
                    return Err("huffman rle overflow");
                }
                lens.resize(lens.len() + repeat, prev);
            }
            17 => {
                let repeat = bits.read(3)? as usize + 3;
                if lens.len() + repeat > total {
                    return Err("huffman rle overflow");
                }
                lens.resize(lens.len() + repeat, 0);
            }
            18 => {
                let repeat = bits.read(7)? as usize + 11;
                if lens.len() + repeat > total {
                    return Err("huffman rle overflow");
                }
                lens.resize(lens.len() + repeat, 0);
            }
            _ => return Err("invalid cl symbol"),
        }
    }
    Ok((Huff::build(&lens[..hlit])?, Huff::build(&lens[hlit..])?))
}

/// Decompresses a raw DEFLATE (RFC 1951) stream up to `max_bytes`.
pub(super) fn inflate(data: &[u8], max_bytes: usize) -> Result<Vec<u8>, &'static str> {
    let mut bits = Bits::new(data);
    let mut out = Vec::new();
    loop {
        let bfinal = bits.read(1)?;
        let btype = bits.read(2)?;
        match btype {
            0 => {
                bits.align_byte();
                let len = bits.read(16)?;
                let nlen = bits.read(16)?;
                if len ^ nlen != 0xffff {
                    return Err("bad stored block");
                }
                let len = len as usize;
                if out.len().saturating_add(len) > max_bytes {
                    return Err("zip entry too large");
                }
                out.extend_from_slice(&bits.read_bytes(len)?);
            }
            1 | 2 => {
                let (ll, dist) = if btype == 1 { fixed_tables()? } else { dynamic_tables(&mut bits)? };
                loop {
                    let sym = ll.decode(&mut bits)? as usize;
                    if sym < 256 {
                        if out.len() >= max_bytes {
                            return Err("zip entry too large");
                        }
                        out.push(sym as u8);
                    } else if sym == 256 {
                        break;
                    } else if sym <= 285 {
                        let li = sym - 257;
                        let length = LEN_BASE[li] + bits.read(LEN_EXTRA[li])? as usize;
                        let di = dist.decode(&mut bits)? as usize;
                        if di >= 30 {
                            return Err("invalid distance code");
                        }
                        let distance = DIST_BASE[di] + bits.read(DIST_EXTRA[di])? as usize;
                        if distance == 0 || distance > out.len() || out.len().saturating_add(length) > max_bytes {
                            return Err("invalid deflate backreference");
                        }
                        for _ in 0..length {
                            let byte = out[out.len() - distance];
                            out.push(byte);
                        }
                    } else {
                        return Err("invalid literal/length code");
                    }
                }
            }
            _ => return Err("invalid deflate block"),
        }
        if bfinal != 0 {
            break;
        }
    }
    Ok(out)
}
