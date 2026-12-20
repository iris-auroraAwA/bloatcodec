//! BC-1 引擎：把文件“压缩”成远大于源文件的合法 gzip / zip。
//!
//! 原理（RFC 1952）：
//! 1. gzip 文件允许由多个“成员（member）”首尾拼接，解压器依次解压并拼接输出。
//! 2. 每个成员 = 10 字节固定头 | XLEN(2) + FEXTRA 扩展区(≤65535) | DEFLATE 数据 | CRC32(4) | ISIZE(4)。
//! 3. “空成员”：FEXTRA 塞满 65535 字节伪随机数据，DEFLATE 段只放合法空块 `0x03 0x00`，
//!    CRC32 = 0、ISIZE = 0 —— 完全合规，解压产出 0 字节，却占用 65557 字节。
//! 4. 源文件正常压成 1 个成员放在最前面，后面按目标体积接 N 个空成员：
//!    解压输出 = 源文件 + 空 + 空 + ... = 源文件，而文件体积 = 正常压缩结果 + N × 65557。
//!
//! ZIP 兼容模式：在标准 zip 前放一段“前缀膨胀区”（SFX 归档的合法用法）。
//! 源文件 ≥ 4 GiB 时自动启用 ZIP64（本地头 / 中央目录 / EOCD64），因此源文件大小没有格式上限。
//!
//! 所有写出 / 校验 / 解码路径都是流式的：内存占用与源文件大小、目标体积都无关。

use std::fs::File;
use std::io::{self, BufReader, BufWriter, Cursor, Read, Seek, SeekFrom, Write};
use std::path::Path;

use flate2::read::{DeflateDecoder, MultiGzDecoder};
use flate2::write::{DeflateEncoder, GzEncoder};
use flate2::{Compression, GzBuilder};
use sha2::{Digest, Sha256};

pub const VERSION: &str = "BC-1";

pub const GZ_MAGIC: [u8; 2] = [0x1f, 0x8b];
/// 合法空 DEFLATE 流：BFINAL=1, BTYPE=01(fixed)，立即 EOB。
pub const EMPTY_DEFLATE: [u8; 2] = [0x03, 0x00];
pub const MAX_XLEN: u64 = 0xFFFF;
/// 10 字节头 + 2 字节 XLEN + 2 字节空块 + 4 字节 CRC32 + 4 字节 ISIZE。
pub const MEMBER_OVERHEAD: u64 = 22;
/// 单个空成员最大 65557 字节。
pub const MAX_MEMBER: u64 = MEMBER_OVERHEAD + MAX_XLEN;
pub const DEFAULT_RATIO: f64 = 1000.0;
pub const DEMO_SIZE: u64 = 8 * 1024 * 1024;

/// 源文件达到该体积就启用 ZIP64（4 GiB 减去 16 MiB 余量，足以覆盖 deflate 最坏情况的膨胀）。
pub const ZIP64_THRESHOLD: u64 = 0xFF00_0000;

const ZIP_LOCAL_SIG: u32 = 0x0403_4b50;
const ZIP_CENTRAL_SIG: u32 = 0x0201_4b50;
const ZIP_EOCD_SIG: u32 = 0x0605_4b50;
const ZIP64_EOCD_SIG: u32 = 0x0606_4b50;
const ZIP64_LOCATOR_SIG: u32 = 0x0706_4b50;
const ZIP64_EXTRA_ID: u16 = 0x0001;

// --------------------------------------------------------------------------
// 哈希与确定性填充
// --------------------------------------------------------------------------

pub fn sha256_hex(data: &[u8]) -> String {
    hex(&Sha256::digest(data))
}

pub fn hex(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut s = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        s.push(HEX[(b >> 4) as usize] as char);
        s.push(HEX[(b & 0x0f) as usize] as char);
    }
    s
}

/// 由源文件的 SHA-256（十六进制字符串）派生填充种子。
pub fn seed_from_sha256_hex(source_sha_hex: &str) -> [u8; 32] {
    let mut h = Sha256::new();
    h.update(b"BloatCodec/");
    h.update(VERSION.as_bytes());
    h.update(source_sha_hex.as_bytes());
    h.finalize().into()
}

/// 由源文件内容派生的种子：同样的输入永远生成同样的膨胀字节。
pub fn seed(data: &[u8]) -> [u8; 32] {
    seed_from_sha256_hex(&sha256_hex(data))
}

/// 以读写方式创建 / 截断文件（ZIP 前缀搬移需要回读已经写出的归档）。
pub fn create_rw(path: &Path) -> io::Result<File> {
    std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(true)
        .open(path)
}

/// 流式计算文件的 SHA-256 与字节数（不把文件读进内存）。
pub fn hash_file(path: &Path) -> io::Result<(String, u64)> {
    let file = File::open(path)?;
    let mut reader = BufReader::with_capacity(1 << 20, file);
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 1 << 20];
    let mut total = 0u64;
    loop {
        let n = reader.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
        total += n as u64;
    }
    Ok((hex(&hasher.finalize()), total))
}

#[inline(always)]
fn quarter_round(s: &mut [u32; 16], a: usize, b: usize, c: usize, d: usize) {
    s[a] = s[a].wrapping_add(s[b]);
    s[d] ^= s[a];
    s[d] = s[d].rotate_left(16);
    s[c] = s[c].wrapping_add(s[d]);
    s[b] ^= s[c];
    s[b] = s[b].rotate_left(12);
    s[a] = s[a].wrapping_add(s[b]);
    s[d] ^= s[a];
    s[d] = s[d].rotate_left(8);
    s[c] = s[c].wrapping_add(s[d]);
    s[b] ^= s[c];
    s[b] = s[b].rotate_left(7);
}

/// ChaCha20 分组函数：key = 32 字节种子，nonce = (stream_index, 0)，64 位块计数器。
fn chacha_block(key: &[u32; 8], counter: u64, stream: u32, out: &mut [u8; 64]) {
    let init: [u32; 16] = [
        0x6170_7865,
        0x3320_646e,
        0x7962_2d32,
        0x6b20_6574,
        key[0],
        key[1],
        key[2],
        key[3],
        key[4],
        key[5],
        key[6],
        key[7],
        counter as u32,
        (counter >> 32) as u32,
        stream,
        0,
    ];
    let mut s = init;
    for _ in 0..10 {
        quarter_round(&mut s, 0, 4, 8, 12);
        quarter_round(&mut s, 1, 5, 9, 13);
        quarter_round(&mut s, 2, 6, 10, 14);
        quarter_round(&mut s, 3, 7, 11, 15);
        quarter_round(&mut s, 0, 5, 10, 15);
        quarter_round(&mut s, 1, 6, 11, 12);
        quarter_round(&mut s, 2, 7, 8, 13);
        quarter_round(&mut s, 3, 4, 9, 14);
    }
    for i in 0..16 {
        let w = s[i].wrapping_add(init[i]);
        out[i * 4..i * 4 + 4].copy_from_slice(&w.to_le_bytes());
    }
}

fn key_words(seed: &[u8; 32]) -> [u32; 8] {
    let mut key = [0u32; 8];
    for (i, slot) in key.iter_mut().enumerate() {
        *slot = u32::from_le_bytes([seed[i * 4], seed[i * 4 + 1], seed[i * 4 + 2], seed[i * 4 + 3]]);
    }
    key
}

/// 用第 `index` 条密钥流把 `out` 填满伪随机字节（每条密钥流独立，块计数器从 0 开始）。
pub fn fill_into(seed: &[u8; 32], index: u32, out: &mut [u8]) {
    let key = key_words(seed);
    let mut block = [0u8; 64];
    let mut counter: u64 = 0;
    let mut pos = 0usize;
    while pos < out.len() {
        chacha_block(&key, counter, index, &mut block);
        let n = (out.len() - pos).min(64);
        out[pos..pos + n].copy_from_slice(&block[..n]);
        pos += n;
        counter = counter.wrapping_add(1);
    }
}

/// 返回 `size` 字节确定性伪随机填充（单个空成员的 FEXTRA 用）。
pub fn filler(seed: &[u8; 32], index: u32, size: usize) -> Vec<u8> {
    let mut out = vec![0u8; size];
    fill_into(seed, index, &mut out);
    out
}

/// 按 1 MiB 分块写出 `size` 字节伪随机填充；第 i 块使用密钥流 `start_index + i`。
/// 返回写出的字节数（= size）。
fn write_filler_chunks<W: Write>(
    seed: &[u8; 32],
    start_index: u32,
    size: u64,
    fh: &mut W,
) -> io::Result<u64> {
    const BLOCK: usize = 1 << 20;
    let mut buf = vec![0u8; BLOCK];
    let mut written = 0u64;
    let mut i: u32 = 0;
    while written < size {
        let n = ((size - written) as usize).min(BLOCK);
        fill_into(seed, start_index.wrapping_add(i), &mut buf[..n]);
        fh.write_all(&buf[..n])?;
        written += n as u64;
        i = i.wrapping_add(1);
    }
    Ok(written)
}

/// 统计写出的字节数（用于流式计算压缩后大小，不缓存数据）。
struct CountingWriter<W: Write> {
    inner: W,
    count: u64,
}

impl<W: Write> Write for CountingWriter<W> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let n = self.inner.write(buf)?;
        self.count += n as u64;
        Ok(n)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.inner.flush()
    }
}

// --------------------------------------------------------------------------
// 编码（膨胀）—— gzip
// --------------------------------------------------------------------------

/// 流式 BC-1 gzip 编码：从 `reader` 读源数据，把膨胀后的 gzip 写入 `fh`。
/// 返回 (总字节数, 空成员个数, 源字节数, 源 SHA-256)。
///
/// `known_sha` 已知源文件哈希时传入可省去一遍哈希计算（仍会统计源字节数）。
/// 内存占用与源文件大小、目标体积都无关。
pub fn write_gz_stream<R: Read, W: Write>(
    reader: &mut R,
    target_size: u64,
    fh: &mut W,
    known_sha: Option<&str>,
) -> io::Result<(u64, u64, u64, String)> {
    let mut hasher = if known_sha.is_none() {
        Some(Sha256::new())
    } else {
        None
    };
    let mut source_size = 0u64;
    let mut cw = CountingWriter {
        inner: fh,
        count: 0,
    };

    // 源文件正常压成 1 个 gzip 成员（mtime=0，OS=Unix，输出确定），直接流式写到输出
    {
        let mut enc: GzEncoder<&mut CountingWriter<&mut W>> = GzBuilder::new()
            .mtime(0)
            .operating_system(3)
            .write(&mut cw, Compression::best());
        let mut buf = vec![0u8; 1 << 20];
        loop {
            let n = reader.read(&mut buf)?;
            if n == 0 {
                break;
            }
            enc.write_all(&buf[..n])?;
            if let Some(h) = hasher.as_mut() {
                h.update(&buf[..n]);
            }
            source_size += n as u64;
        }
        enc.finish()?;
    }

    let sha = match (known_sha, hasher) {
        (Some(s), _) => s.to_string(),
        (None, Some(h)) => hex(&h.finalize()),
        (None, None) => unreachable!(),
    };

    let mut total = cw.count;
    let mut members: u64 = 0;
    if target_size > total {
        let seed = seed_from_sha256_hex(&sha);
        let mut remaining = target_size - total;
        let mut buf: Vec<u8> = Vec::with_capacity(MAX_MEMBER as usize);

        while remaining > 0 {
            let xlen: u64 = if remaining >= MAX_MEMBER {
                MAX_XLEN
            } else if remaining >= MEMBER_OVERHEAD {
                remaining - MEMBER_OVERHEAD // 最后一个成员按需裁短，精确对齐目标体积
            } else {
                MAX_XLEN // 差几个字节凑不齐，就多塞一个满成员
            };

            buf.clear();
            // 10 字节固定头：ID1 ID2 CM FLG | MTIME(4) | XFL | OS
            buf.extend_from_slice(&[0x1f, 0x8b, 0x08, 0x04, 0, 0, 0, 0, 0, 3]);
            buf.extend_from_slice(&(xlen as u16).to_le_bytes());
            let start = buf.len();
            buf.resize(start + xlen as usize, 0);
            fill_into(&seed, members as u32, &mut buf[start..]);
            buf.extend_from_slice(&EMPTY_DEFLATE);
            buf.extend_from_slice(&[0u8; 8]); // CRC32 = 0, ISIZE = 0

            cw.write_all(&buf)?;
            let len = MEMBER_OVERHEAD + xlen;
            total += len;
            remaining = remaining.saturating_sub(len);
            members += 1;
        }
    }
    Ok((total, members, source_size, sha))
}

/// 流式编码整个文件到 `fh`，返回 (总字节数, 空成员个数, 源字节数, 源 SHA-256)。
pub fn write_gz_file<W: Write>(
    src: &Path,
    target_size: u64,
    fh: &mut W,
    known_sha: Option<&str>,
) -> io::Result<(u64, u64, u64, String)> {
    let file = File::open(src)?;
    let mut reader = BufReader::with_capacity(1 << 20, file);
    write_gz_stream(&mut reader, target_size, fh, known_sha)
}

/// 内存切片版本：返回 (总字节数, 空成员个数)。
pub fn write_gz<W: Write>(data: &[u8], target_size: u64, fh: &mut W) -> io::Result<(u64, u64)> {
    let mut cur = data;
    let (total, members, _, _) = write_gz_stream(&mut cur, target_size, fh, None)?;
    Ok((total, members))
}

/// 返回 (膨胀后的 .gz 内容, 空成员个数)。仅用于小体积测试 / 演示。
pub fn encode_gz(data: &[u8], target_size: u64) -> io::Result<(Vec<u8>, u64)> {
    let mut buf = Vec::new();
    let (_, members) = write_gz(data, target_size, &mut buf)?;
    Ok((buf, members))
}

// --------------------------------------------------------------------------
// 编码（膨胀）—— zip（流式 + ZIP64）
// --------------------------------------------------------------------------

/// 把一个 zip 归档流式写入 `fh`（从当前流位置开始，偏移量均相对归档起点）。
/// `source_size` 用于决定是否启用 ZIP64；数据仍从 `reader` 流式读取并计算 CRC32。
/// 返回归档字节数。
fn write_zip_archive_stream<R: Read, W: Write + Seek>(
    reader: &mut R,
    source_size: u64,
    name: &str,
    fh: &mut W,
    force_zip64: bool,
    force_eocd64: bool,
) -> io::Result<u64> {
    if name.len() > u16::MAX as usize {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "文件名过长"));
    }
    let zip64 = force_zip64 || source_size >= ZIP64_THRESHOLD;
    let start_pos = fh.stream_position()?;
    let name_bytes = name.as_bytes();
    let flags: u16 = if name.is_ascii() { 0 } else { 0x0800 };
    let method: u16 = 8;
    let dos_time: u16 = 0;
    let dos_date: u16 = 0x0021; // 1980-01-01
    let version_needed: u16 = if zip64 { 45 } else { 20 };
    let extralen: u16 = if zip64 { 20 } else { 0 };
    let placeholder32: u32 = if zip64 { u32::MAX } else { 0 };

    // Local file header（CRC / 大小先占位，压完后 seek 回来补写）
    let mut lh = Vec::with_capacity(30 + name_bytes.len() + extralen as usize);
    lh.extend_from_slice(&ZIP_LOCAL_SIG.to_le_bytes());
    lh.extend_from_slice(&version_needed.to_le_bytes());
    lh.extend_from_slice(&flags.to_le_bytes());
    lh.extend_from_slice(&method.to_le_bytes());
    lh.extend_from_slice(&dos_time.to_le_bytes());
    lh.extend_from_slice(&dos_date.to_le_bytes());
    lh.extend_from_slice(&0u32.to_le_bytes()); // crc32 placeholder
    lh.extend_from_slice(&placeholder32.to_le_bytes()); // csize placeholder
    lh.extend_from_slice(&placeholder32.to_le_bytes()); // usize placeholder
    lh.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
    lh.extend_from_slice(&extralen.to_le_bytes());
    lh.extend_from_slice(name_bytes);
    if zip64 {
        lh.extend_from_slice(&ZIP64_EXTRA_ID.to_le_bytes());
        lh.extend_from_slice(&16u16.to_le_bytes());
        lh.extend_from_slice(&0u64.to_le_bytes()); // usize placeholder
        lh.extend_from_slice(&0u64.to_le_bytes()); // csize placeholder
    }
    fh.write_all(&lh)?;
    let extra_data_pos = start_pos + 30 + name_bytes.len() as u64 + 4;

    // 流式 deflate 源数据，同时计算 CRC32 与压缩后大小
    let mut crc = crc32fast::Hasher::new();
    let mut usize_count = 0u64;
    let csize;
    {
        let mut cw = CountingWriter {
            inner: &mut *fh,
            count: 0,
        };
        let mut enc = DeflateEncoder::new(&mut cw, Compression::best());
        let mut buf = vec![0u8; 1 << 20];
        loop {
            let n = reader.read(&mut buf)?;
            if n == 0 {
                break;
            }
            crc.update(&buf[..n]);
            enc.write_all(&buf[..n])?;
            usize_count += n as u64;
        }
        enc.finish()?;
        csize = cw.count;
    }
    let crc32 = crc.finalize();
    let data_end = fh.stream_position()?;

    // 回填本地头
    fh.seek(SeekFrom::Start(start_pos + 14))?;
    fh.write_all(&crc32.to_le_bytes())?;
    let csize32: u32 = if zip64 { u32::MAX } else { csize as u32 };
    let usize32: u32 = if zip64 { u32::MAX } else { usize_count as u32 };
    fh.write_all(&csize32.to_le_bytes())?;
    fh.write_all(&usize32.to_le_bytes())?;
    if zip64 {
        fh.seek(SeekFrom::Start(extra_data_pos))?;
        fh.write_all(&usize_count.to_le_bytes())?;
        fh.write_all(&csize.to_le_bytes())?;
    }
    fh.seek(SeekFrom::Start(data_end))?;

    // Central directory header
    let cd_offset = data_end - start_pos;
    let mut cd = Vec::with_capacity(46 + name_bytes.len() + extralen as usize);
    cd.extend_from_slice(&ZIP_CENTRAL_SIG.to_le_bytes());
    cd.extend_from_slice(&0x031Eu16.to_le_bytes()); // version made by: Unix, 3.0
    cd.extend_from_slice(&version_needed.to_le_bytes());
    cd.extend_from_slice(&flags.to_le_bytes());
    cd.extend_from_slice(&method.to_le_bytes());
    cd.extend_from_slice(&dos_time.to_le_bytes());
    cd.extend_from_slice(&dos_date.to_le_bytes());
    cd.extend_from_slice(&crc32.to_le_bytes());
    cd.extend_from_slice(&csize32.to_le_bytes());
    cd.extend_from_slice(&usize32.to_le_bytes());
    cd.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
    cd.extend_from_slice(&extralen.to_le_bytes());
    cd.extend_from_slice(&0u16.to_le_bytes()); // comment len
    cd.extend_from_slice(&0u16.to_le_bytes()); // disk number start
    cd.extend_from_slice(&0u16.to_le_bytes()); // internal attrs
    cd.extend_from_slice(&(0o100_644u32 << 16).to_le_bytes()); // external attrs: regular file 0644
    cd.extend_from_slice(&0u32.to_le_bytes()); // local header offset (relative to zip start)
    cd.extend_from_slice(name_bytes);
    if zip64 {
        cd.extend_from_slice(&ZIP64_EXTRA_ID.to_le_bytes());
        cd.extend_from_slice(&16u16.to_le_bytes());
        cd.extend_from_slice(&usize_count.to_le_bytes());
        cd.extend_from_slice(&csize.to_le_bytes());
    }
    fh.write_all(&cd)?;
    let cd_end = fh.stream_position()?;
    let cd_size = cd_end - (start_pos + cd_offset);

    // 只有中央目录偏移/大小真正超出 32 位时才写 ZIP64 EOCD（更兼容只认普通 EOCD 的工具）；
    // 条目大小超出 32 位由本地头 / 中央目录里的 ZIP64 extra field 承载。
    let need_eocd64 = force_eocd64 || cd_offset > 0xFFFF_FFFE || cd_size > 0xFFFF_FFFE;
    if need_eocd64 {
        let eocd64_offset = cd_end - start_pos;
        let mut rec = Vec::with_capacity(56);
        rec.extend_from_slice(&ZIP64_EOCD_SIG.to_le_bytes());
        rec.extend_from_slice(&44u64.to_le_bytes());
        rec.extend_from_slice(&45u16.to_le_bytes());
        rec.extend_from_slice(&45u16.to_le_bytes());
        rec.extend_from_slice(&0u32.to_le_bytes());
        rec.extend_from_slice(&0u32.to_le_bytes());
        rec.extend_from_slice(&1u64.to_le_bytes());
        rec.extend_from_slice(&1u64.to_le_bytes());
        rec.extend_from_slice(&cd_size.to_le_bytes());
        rec.extend_from_slice(&cd_offset.to_le_bytes());
        fh.write_all(&rec)?;

        let mut loc = Vec::with_capacity(20);
        loc.extend_from_slice(&ZIP64_LOCATOR_SIG.to_le_bytes());
        loc.extend_from_slice(&0u32.to_le_bytes());
        loc.extend_from_slice(&eocd64_offset.to_le_bytes());
        loc.extend_from_slice(&1u32.to_le_bytes());
        fh.write_all(&loc)?;
    }

    let entries16: u16 = if need_eocd64 { 0xFFFF } else { 1 };
    let cd_size32: u32 = if need_eocd64 { u32::MAX } else { cd_size as u32 };
    let cd_off32: u32 = if need_eocd64 { u32::MAX } else { cd_offset as u32 };
    let mut eocd = Vec::with_capacity(22);
    eocd.extend_from_slice(&ZIP_EOCD_SIG.to_le_bytes());
    eocd.extend_from_slice(&0u16.to_le_bytes()); // this disk
    eocd.extend_from_slice(&0u16.to_le_bytes()); // cd disk
    eocd.extend_from_slice(&entries16.to_le_bytes()); // entries on this disk
    eocd.extend_from_slice(&entries16.to_le_bytes()); // total entries
    eocd.extend_from_slice(&cd_size32.to_le_bytes());
    eocd.extend_from_slice(&cd_off32.to_le_bytes());
    eocd.extend_from_slice(&0u16.to_le_bytes()); // comment len
    fh.write_all(&eocd)?;

    Ok(fh.stream_position()? - start_pos)
}

fn write_zip_stream_impl<R: Read, W: Read + Write + Seek>(
    reader: &mut R,
    source_size: u64,
    source_sha_hex: &str,
    name: &str,
    target_size: u64,
    fh: &mut W,
    force_zip64: bool,
    force_eocd64: bool,
) -> io::Result<(u64, u64)> {
    let start_pos = fh.stream_position()?;
    let archive_len =
        write_zip_archive_stream(reader, source_size, name, fh, force_zip64, force_eocd64)?;
    let pad = target_size.saturating_sub(archive_len);
    if pad == 0 {
        return Ok((archive_len, 0));
    }

    // 前缀膨胀区必须位于归档之前：把归档整体向后搬移 pad 字节（倒序原地搬移，不额外占用磁盘），
    // 再在开头写入填充。zip 内部偏移都相对归档起点，因此搬移后仍然完全有效。
    let mut remaining = archive_len;
    let mut buf = vec![0u8; 4 << 20];
    while remaining > 0 {
        let chunk = remaining.min(buf.len() as u64) as usize;
        let src_off = start_pos + remaining - chunk as u64;
        let dst_off = src_off + pad;
        fh.seek(SeekFrom::Start(src_off))?;
        fh.read_exact(&mut buf[..chunk])?;
        fh.seek(SeekFrom::Start(dst_off))?;
        fh.write_all(&buf[..chunk])?;
        remaining -= chunk as u64;
    }
    fh.seek(SeekFrom::Start(start_pos))?;
    let seed = seed_from_sha256_hex(source_sha_hex);
    write_filler_chunks(&seed, 0xFFFF_FFFF, pad, fh)?;
    fh.seek(SeekFrom::Start(start_pos + pad + archive_len))?;
    Ok((pad + archive_len, pad))
}

/// ZIP 兼容模式（流式）：标准 zip 前写一段膨胀区，返回 (总字节数, 膨胀区字节数)。
/// 源文件大小没有上限：≥ 4 GiB 时自动使用 ZIP64。
pub fn write_zip_stream<R: Read, W: Read + Write + Seek>(
    reader: &mut R,
    source_size: u64,
    source_sha_hex: &str,
    name: &str,
    target_size: u64,
    fh: &mut W,
) -> io::Result<(u64, u64)> {
    write_zip_stream_impl(
        reader,
        source_size,
        source_sha_hex,
        name,
        target_size,
        fh,
        false,
        false,
    )
}

/// 流式编码整个文件为 ZIP 兼容模式，返回 (总字节数, 膨胀区字节数, 源字节数, 源 SHA-256)。
/// 先流式哈希一遍源文件以得到填充种子，再流式压缩写出（两遍读取，内存恒定）。
pub fn write_zip_file<W: Read + Write + Seek>(
    src: &Path,
    name: &str,
    target_size: u64,
    fh: &mut W,
) -> io::Result<(u64, u64, u64, String)> {
    let (sha, size) = hash_file(src)?;
    let file = File::open(src)?;
    let mut reader = BufReader::with_capacity(1 << 20, file);
    let (total, pad) = write_zip_stream(&mut reader, size, &sha, name, target_size, fh)?;
    Ok((total, pad, size, sha))
}

/// 内存切片版本：返回 (总字节数, 膨胀区字节数)。
pub fn write_zip<W: Read + Write + Seek>(
    data: &[u8],
    name: &str,
    target_size: u64,
    fh: &mut W,
) -> io::Result<(u64, u64)> {
    let sha = sha256_hex(data);
    let mut cur = data;
    write_zip_stream(&mut cur, data.len() as u64, &sha, name, target_size, fh)
}

/// 构造单文件标准 zip（deflate，日期固定为 1980-01-01，UTF-8 文件名带 0x0800 标志）。
pub fn build_zip(data: &[u8], name: &str) -> io::Result<Vec<u8>> {
    let mut cur = Cursor::new(Vec::new());
    let mut slice = data;
    write_zip_archive_stream(&mut slice, data.len() as u64, name, &mut cur, false, false)?;
    Ok(cur.into_inner())
}

/// 返回 (内容, 膨胀区字节数)。仅用于小体积测试 / 演示。
pub fn encode_zip(data: &[u8], name: &str, target_size: u64) -> io::Result<(Vec<u8>, u64)> {
    let mut cur = Cursor::new(Vec::new());
    let (_, pad) = write_zip(data, name, target_size, &mut cur)?;
    Ok((cur.into_inner(), pad))
}

// --------------------------------------------------------------------------
// 解码（用标准解码逻辑，等价于普通解压软件）
// --------------------------------------------------------------------------

struct ZipEntry {
    name: String,
    method: u16,
    crc: u32,
    csize: u64,
    local_offset: u64,
}

/// 解析 zip 的 EOCD / ZIP64 EOCD / 中央目录，要求恰好 1 个非目录条目；
/// 返回 (条目, 数据区在文件中的偏移)。自动兼容带任意前缀数据的 zip（SFX 式归档）与 ZIP64。
fn zip_single_entry(file: &mut File) -> Result<(ZipEntry, u64), String> {
    let file_len = file
        .metadata()
        .map_err(|e| format!("无法读取文件信息：{e}"))?
        .len();
    if file_len < 22 {
        return Err("不是有效的 zip 文件".into());
    }
    let tail_len = file_len.min(22 + 65535);
    let tail_start = file_len - tail_len;
    let mut tail = vec![0u8; tail_len as usize];
    file.seek(SeekFrom::Start(tail_start))
        .map_err(|e| e.to_string())?;
    file.read_exact(&mut tail).map_err(|e| e.to_string())?;

    // 从尾部向前找 EOCD 签名，并要求注释长度正好到文件末尾
    let mut eocd_rel: Option<usize> = None;
    let mut i = tail.len();
    while i >= 22 {
        i -= 1;
        if tail[i] == 0x50
            && tail[i + 1] == 0x4b
            && tail[i + 2] == 0x05
            && tail[i + 3] == 0x06
        {
            let comment_len = u16::from_le_bytes([tail[i + 20], tail[i + 21]]) as usize;
            if i + 22 + comment_len == tail.len() {
                eocd_rel = Some(i);
                break;
            }
        }
    }
    let eocd_rel = eocd_rel.ok_or_else(|| "不是有效的 zip 文件".to_string())?;
    let e = &tail[eocd_rel..];
    let mut entries_total = u16::from_le_bytes([e[10], e[11]]) as u64;
    let mut cd_size = u32::from_le_bytes([e[12], e[13], e[14], e[15]]) as u64;
    let mut cd_offset = u32::from_le_bytes([e[16], e[17], e[18], e[19]]) as u64;
    let eocd_file_pos = tail_start + eocd_rel as u64;
    let mut cd_end_file_pos = eocd_file_pos;

    if entries_total == 0xFFFF || cd_size == 0xFFFF_FFFF || cd_offset == 0xFFFF_FFFF {
        // ZIP64：EOCD 前面 20 字节是 locator，再前面是 ZIP64 EOCD 记录
        if eocd_rel < 20 {
            return Err("zip64 定位器损坏".into());
        }
        let loc_rel = eocd_rel - 20;
        if &tail[loc_rel..loc_rel + 4] != b"PK\x06\x07" {
            return Err("zip64 定位器损坏".into());
        }
        let mut rec_rel_opt: Option<usize> = None;
        if loc_rel >= 56 {
            let max_scan = loc_rel.min(65535);
            let min_rel = loc_rel - max_scan;
            let mut cand = loc_rel - 56;
            loop {
                if &tail[cand..cand + 4] == b"PK\x06\x06" {
                    let rec_size =
                        u64::from_le_bytes(tail[cand + 4..cand + 12].try_into().unwrap());
                    if cand as u64 + 12 + rec_size == loc_rel as u64 {
                        rec_rel_opt = Some(cand);
                        break;
                    }
                }
                if cand == min_rel {
                    break;
                }
                cand -= 1;
            }
        }
        let rec_rel = rec_rel_opt.ok_or_else(|| "zip64 目录记录损坏".to_string())?;
        let rec = &tail[rec_rel..];
        entries_total = u64::from_le_bytes(rec[32..40].try_into().unwrap());
        cd_size = u64::from_le_bytes(rec[40..48].try_into().unwrap());
        cd_offset = u64::from_le_bytes(rec[48..56].try_into().unwrap());
        cd_end_file_pos = tail_start + rec_rel as u64;
    }
    let _ = entries_total;

    let cd_file_pos = cd_end_file_pos
        .checked_sub(cd_size)
        .ok_or_else(|| "不是有效的 zip 文件".to_string())?;
    // zip 规范里中央目录偏移是相对 zip 起始位置的；前缀长度 = 实际位置 - 记录偏移
    let prefix = cd_file_pos
        .checked_sub(cd_offset)
        .ok_or_else(|| "不是有效的 zip 文件".to_string())?;
    if cd_size > 256 * 1024 * 1024 {
        return Err("zip 中央目录过大".into());
    }

    let mut cd = vec![0u8; cd_size as usize];
    file.seek(SeekFrom::Start(cd_file_pos))
        .map_err(|e| e.to_string())?;
    file.read_exact(&mut cd).map_err(|e| e.to_string())?;

    let mut entries: Vec<ZipEntry> = Vec::new();
    let mut p = 0usize;
    while p + 46 <= cd.len() && &cd[p..p + 4] == b"PK\x01\x02" {
        let method = u16::from_le_bytes([cd[p + 10], cd[p + 11]]);
        let crc = u32::from_le_bytes([cd[p + 16], cd[p + 17], cd[p + 18], cd[p + 19]]);
        let csize32 = u32::from_le_bytes([cd[p + 20], cd[p + 21], cd[p + 22], cd[p + 23]]);
        let usize32 = u32::from_le_bytes([cd[p + 24], cd[p + 25], cd[p + 26], cd[p + 27]]);
        let namelen = u16::from_le_bytes([cd[p + 28], cd[p + 29]]) as usize;
        let extralen = u16::from_le_bytes([cd[p + 30], cd[p + 31]]) as usize;
        let commentlen = u16::from_le_bytes([cd[p + 32], cd[p + 33]]) as usize;
        let offset32 = u32::from_le_bytes([cd[p + 42], cd[p + 43], cd[p + 44], cd[p + 45]]);
        if p + 46 + namelen + extralen > cd.len() {
            return Err("zip 中央目录损坏".into());
        }
        let name = String::from_utf8_lossy(&cd[p + 46..p + 46 + namelen]).to_string();

        let mut csize = csize32 as u64;
        let mut usize64 = usize32 as u64;
        let mut local_offset = offset32 as u64;
        if extralen > 0 {
            let extra = &cd[p + 46 + namelen..p + 46 + namelen + extralen];
            let mut q = 0usize;
            while q + 4 <= extra.len() {
                let id = u16::from_le_bytes([extra[q], extra[q + 1]]);
                let sz = u16::from_le_bytes([extra[q + 2], extra[q + 3]]) as usize;
                let body_start = q + 4;
                if body_start + sz > extra.len() {
                    break;
                }
                if id == ZIP64_EXTRA_ID {
                    let body = &extra[body_start..body_start + sz];
                    let mut r = 0usize;
                    if usize32 == 0xFFFF_FFFF && r + 8 <= body.len() {
                        usize64 = u64::from_le_bytes(body[r..r + 8].try_into().unwrap());
                        r += 8;
                    }
                    if csize32 == 0xFFFF_FFFF && r + 8 <= body.len() {
                        csize = u64::from_le_bytes(body[r..r + 8].try_into().unwrap());
                        r += 8;
                    }
                    if offset32 == 0xFFFF_FFFF && r + 8 <= body.len() {
                        local_offset = u64::from_le_bytes(body[r..r + 8].try_into().unwrap());
                    }
                }
                q = body_start + sz;
            }
        }
        let _ = usize64;

        if !name.ends_with('/') {
            entries.push(ZipEntry {
                name,
                method,
                crc,
                csize,
                local_offset,
            });
        }
        p += 46 + namelen + extralen + commentlen;
    }

    if entries.len() != 1 {
        return Err(format!(
            "期望归档里恰好有 1 个文件，实际有 {} 个",
            entries.len()
        ));
    }
    let entry = entries.remove(0);

    let lh_pos = prefix
        .checked_add(entry.local_offset)
        .ok_or_else(|| "zip 偏移无效".to_string())?;
    let mut lh = [0u8; 30];
    file.seek(SeekFrom::Start(lh_pos))
        .map_err(|e| e.to_string())?;
    file.read_exact(&mut lh)
        .map_err(|_| "zip 本地文件头损坏".to_string())?;
    if &lh[0..4] != b"PK\x03\x04" {
        return Err("zip 本地文件头损坏".into());
    }
    let lh_namelen = u16::from_le_bytes([lh[26], lh[27]]) as u64;
    let lh_extralen = u16::from_le_bytes([lh[28], lh[29]]) as u64;
    let data_start = lh_pos + 30 + lh_namelen + lh_extralen;
    Ok((entry, data_start))
}

/// 流式解压到文件。返回 (格式 "gzip"|"zip", 输出字节数, 内部文件名, SHA-256)。
pub fn decode_file(src: &Path, dst: &Path) -> Result<(String, u64, String, String), String> {
    let mut f = File::open(src).map_err(|e| format!("无法打开文件：{e}"))?;
    let mut magic = [0u8; 2];
    let n = f.read(&mut magic).map_err(|e| e.to_string())?;
    let is_gz = n == 2 && magic == GZ_MAGIC;
    drop(f);

    let result = if is_gz {
        decode_gzip(src, dst).map(|(size, sha)| ("gzip".to_string(), size, String::new(), sha))
    } else {
        decode_zip(src, dst)
            .map(|(size, inner, sha)| ("zip".to_string(), size, inner, sha))
    };
    if result.is_err() {
        let _ = std::fs::remove_file(dst);
    }
    result
}

fn decode_gzip(src: &Path, dst: &Path) -> Result<(u64, String), String> {
    let file = File::open(src).map_err(|e| e.to_string())?;
    let mut dec = MultiGzDecoder::new(BufReader::with_capacity(1 << 20, file));
    let mut out = BufWriter::with_capacity(1 << 20, File::create(dst).map_err(|e| e.to_string())?);
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 1 << 20];
    let mut total = 0u64;
    loop {
        let n = dec
            .read(&mut buf)
            .map_err(|e| format!("gzip 解码失败：{e}"))?;
        if n == 0 {
            break;
        }
        out.write_all(&buf[..n]).map_err(|e| e.to_string())?;
        hasher.update(&buf[..n]);
        total += n as u64;
    }
    out.flush().map_err(|e| e.to_string())?;
    Ok((total, hex(&hasher.finalize())))
}

fn decode_zip(src: &Path, dst: &Path) -> Result<(u64, String, String), String> {
    let mut file = File::open(src).map_err(|e| e.to_string())?;
    let (entry, data_start) = zip_single_entry(&mut file)?;
    file.seek(SeekFrom::Start(data_start))
        .map_err(|e| e.to_string())?;

    let mut out = BufWriter::with_capacity(1 << 20, File::create(dst).map_err(|e| e.to_string())?);
    let mut hasher = Sha256::new();
    let mut crc_hasher = crc32fast::Hasher::new();
    let mut buf = vec![0u8; 1 << 20];
    let mut total = 0u64;

    let mut sink = |chunk: &[u8]| -> Result<(), String> {
        out.write_all(chunk).map_err(|e| e.to_string())?;
        hasher.update(chunk);
        crc_hasher.update(chunk);
        total += chunk.len() as u64;
        Ok(())
    };

    match entry.method {
        0 => {
            let mut limited = (&mut file).take(entry.csize);
            loop {
                let n = limited.read(&mut buf).map_err(|e| e.to_string())?;
                if n == 0 {
                    break;
                }
                sink(&buf[..n])?;
            }
        }
        8 => {
            let limited = (&mut file).take(entry.csize);
            let mut dec = DeflateDecoder::new(limited);
            loop {
                let n = dec
                    .read(&mut buf)
                    .map_err(|e| format!("zip 解码失败：{e}"))?;
                if n == 0 {
                    break;
                }
                sink(&buf[..n])?;
            }
        }
        m => return Err(format!("不支持的 zip 压缩方式（method {m}）")),
    }
    out.flush().map_err(|e| e.to_string())?;
    if crc_hasher.finalize() != entry.crc {
        return Err("zip CRC32 校验失败".into());
    }
    Ok((total, entry.name, hex(&hasher.finalize())))
}

/// 用标准解码器流式读完整份文件并校验 SHA-256。`fmt` 取 "gz" / "gzip" / "zip"。
pub fn verify_file(path: &Path, fmt: &str, expected_sha: &str) -> bool {
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 1 << 20];
    let ok = (|| -> Result<(), String> {
        if fmt == "gz" || fmt == "gzip" {
            let f = File::open(path).map_err(|e| e.to_string())?;
            let mut dec = MultiGzDecoder::new(BufReader::with_capacity(1 << 20, f));
            loop {
                let n = dec.read(&mut buf).map_err(|e| e.to_string())?;
                if n == 0 {
                    break;
                }
                hasher.update(&buf[..n]);
            }
        } else {
            let mut f = File::open(path).map_err(|e| e.to_string())?;
            let (entry, data_start) = zip_single_entry(&mut f)?;
            f.seek(SeekFrom::Start(data_start))
                .map_err(|e| e.to_string())?;
            match entry.method {
                0 => {
                    let mut limited = (&mut f).take(entry.csize);
                    loop {
                        let n = limited.read(&mut buf).map_err(|e| e.to_string())?;
                        if n == 0 {
                            break;
                        }
                        hasher.update(&buf[..n]);
                    }
                }
                8 => {
                    let limited = (&mut f).take(entry.csize);
                    let mut dec = DeflateDecoder::new(limited);
                    loop {
                        let n = dec.read(&mut buf).map_err(|e| e.to_string())?;
                        if n == 0 {
                            break;
                        }
                        hasher.update(&buf[..n]);
                    }
                }
                m => return Err(format!("不支持的 zip 压缩方式（method {m}）")),
            }
        }
        Ok(())
    })();
    ok.is_ok() && hex(&hasher.finalize()) == expected_sha
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    fn temp_dir(tag: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "bloatcodec-test-{}-{}",
            tag,
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn empty_member_layout() {
        let data = b"hello bloat";
        let seed = seed(data);
        let (base, base_members) = encode_gz(data, 0).unwrap();
        assert_eq!(base_members, 0);
        let payload_len = base.len() as u64;
        // 目标 = 数据成员 + 一个满成员(65557) + 一个裁短成员(凑到 100 字节)
        let target = payload_len + 65557 + 100;
        let (blob, members) = encode_gz(data, target).unwrap();
        assert_eq!(members, 2);
        assert_eq!(blob.len() as u64, target);
        let mut dec = MultiGzDecoder::new(Cursor::new(&blob));
        let mut out = Vec::new();
        dec.read_to_end(&mut out).unwrap();
        assert_eq!(out, data);

        let first = payload_len as usize;
        assert_eq!(&blob[first..first + 4], &[0x1f, 0x8b, 0x08, 0x04]);
        assert_eq!(
            u16::from_le_bytes([blob[first + 10], blob[first + 11]]),
            0xFFFF
        );
        let filler_bytes = filler(&seed, 0, 65535);
        assert_eq!(&blob[first + 12..first + 12 + 65535], &filler_bytes[..]);
        // 末尾是 2 字节空 DEFLATE + CRC32(0) + ISIZE(0)
        let end = first + 65557;
        assert_eq!(&blob[end - 10..end], &[0x03, 0x00, 0, 0, 0, 0, 0, 0, 0, 0]);

        // 裁短成员
        let last = first + 65557;
        assert_eq!(&blob[last..last + 4], &[0x1f, 0x8b, 0x08, 0x04]);
        assert_eq!(
            u16::from_le_bytes([blob[last + 10], blob[last + 11]]) as u64,
            100 - 22
        );
    }

    #[test]
    fn tiny_target_overshoots_by_one_member() {
        // 目标只比数据成员大几个字节（< 22），应多塞一个满成员
        let data = b"x";
        let (blob, members) = encode_gz(data, 0).unwrap();
        let payload_len = blob.len() as u64;
        let (blob2, members2) = encode_gz(data, payload_len + 5).unwrap();
        assert_eq!(members, 0);
        assert_eq!(members2, 1);
        assert_eq!(blob2.len() as u64, payload_len + 65557);
        let mut out = Vec::new();
        MultiGzDecoder::new(Cursor::new(&blob2))
            .read_to_end(&mut out)
            .unwrap();
        assert_eq!(out, data);
    }

    #[test]
    fn empty_source_is_infinite() {
        let (blob, members) = encode_gz(b"", 1 << 20).unwrap();
        assert!(members > 0);
        let mut out = Vec::new();
        MultiGzDecoder::new(Cursor::new(&blob))
            .read_to_end(&mut out)
            .unwrap();
        assert!(out.is_empty());
        assert_eq!(blob.len(), 1 << 20);
    }

    #[test]
    fn zip_roundtrip_with_prefix_and_unicode_name() {
        let data = "越压越大，一个字节都不少。".repeat(100).into_bytes();
        let (blob, pad) = encode_zip(&data, "演示 文件.txt", 300_000).unwrap();
        assert!(pad > 0);
        assert_eq!(blob.len(), 300_000);
        assert_eq!(pad, 300_000 - (blob.len() as u64 - pad));
        let dir = temp_dir("zip");
        let src = dir.join("a.zip");
        let dst = dir.join("a.out");
        std::fs::write(&src, &blob).unwrap();
        let (fmt, size, inner, sha) = decode_file(&src, &dst).unwrap();
        assert_eq!(fmt, "zip");
        assert_eq!(size, data.len() as u64);
        assert_eq!(inner, "演示 文件.txt");
        assert_eq!(sha, sha256_hex(&data));
        assert_eq!(std::fs::read(&dst).unwrap(), data);
        assert!(verify_file(&src, "zip", &sha256_hex(&data)));
        assert!(!verify_file(&src, "zip", "deadbeef"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn zip_without_padding_when_target_smaller() {
        let data = vec![7u8; 4096];
        let (blob, pad) = encode_zip(&data, "a.bin", 10).unwrap();
        assert_eq!(pad, 0);
        assert!(blob.starts_with(b"PK\x03\x04"));
    }

    #[test]
    fn deterministic_output() {
        let data = b"deterministic";
        let (a, _) = encode_gz(data, 200_000).unwrap();
        let (b, _) = encode_gz(data, 200_000).unwrap();
        assert_eq!(a, b);
        let (c, _) = encode_zip(data, "d.bin", 200_000).unwrap();
        let (d, _) = encode_zip(data, "d.bin", 200_000).unwrap();
        assert_eq!(c, d);
    }

    #[test]
    fn streaming_gz_from_file_matches_in_memory() {
        let dir = temp_dir("gzfile");
        let src = dir.join("src.bin");
        let out_mem = dir.join("mem.gz");
        let out_file = dir.join("file.gz");
        let data: Vec<u8> = (0..300_000u32).map(|i| (i % 251) as u8).collect();
        std::fs::write(&src, &data).unwrap();
        let target = 2 * 1024 * 1024u64;

        let (mem_blob, _) = encode_gz(&data, target).unwrap();
        std::fs::write(&out_mem, &mem_blob).unwrap();

        let mut fh = BufWriter::new(File::create(&out_file).unwrap());
        let (total, members, size, sha) = write_gz_file(&src, target, &mut fh, None).unwrap();
        fh.flush().unwrap();
        drop(fh);

        assert_eq!(total, target);
        assert_eq!(size, data.len() as u64);
        assert_eq!(sha, sha256_hex(&data));
        assert_eq!(std::fs::read(&out_file).unwrap(), mem_blob);
        assert!(members > 0);
        let dst = dir.join("restored.bin");
        let (fmt, out_size, _, out_sha) = decode_file(&out_file, &dst).unwrap();
        assert_eq!(fmt, "gzip");
        assert_eq!(out_size, data.len() as u64);
        assert_eq!(out_sha, sha);
        assert_eq!(std::fs::read(&dst).unwrap(), data);
        assert!(verify_file(&out_file, "gz", &sha));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn streaming_zip_from_file_matches_in_memory() {
        let dir = temp_dir("zipfile");
        let src = dir.join("src.bin");
        let data: Vec<u8> = (0..200_000u32).map(|i| (i % 239) as u8).collect();
        std::fs::write(&src, &data).unwrap();
        let target = 3 * 1024 * 1024u64;
        let name = "源 文件.bin";

        let (mem_blob, _) = encode_zip(&data, name, target).unwrap();

        let mut fh = create_rw(&dir.join("file.zip")).unwrap();
        let (total, pad, size, sha) = write_zip_file(&src, name, target, &mut fh).unwrap();
        fh.flush().unwrap();
        drop(fh);

        assert_eq!(total, target);
        assert!(pad > 0 && pad < target);
        assert_eq!(mem_blob.len() as u64, target);
        assert_eq!(size, data.len() as u64);
        assert_eq!(sha, sha256_hex(&data));
        assert_eq!(std::fs::read(dir.join("file.zip")).unwrap(), mem_blob);

        let dst = dir.join("restored.bin");
        let (fmt, out_size, inner, out_sha) = decode_file(&dir.join("file.zip"), &dst).unwrap();
        assert_eq!(fmt, "zip");
        assert_eq!(inner, name);
        assert_eq!(out_size, data.len() as u64);
        assert_eq!(out_sha, sha);
        assert_eq!(std::fs::read(&dst).unwrap(), data);
        assert!(verify_file(&dir.join("file.zip"), "zip", &sha));
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn roundtrip_forced_zip64(force_eocd64: bool, expect_eocd64: bool) {
        // 强制走 ZIP64 写入路径，并用小数据验证读写闭环
        let dir = temp_dir(if force_eocd64 { "zip64eocd" } else { "zip64" });
        let data: Vec<u8> = b"zip64 forced test payload ".repeat(500);
        let name = "zip64 测试.txt";
        let sha = sha256_hex(&data);
        let target = 400_000u64;

        let mut cur = Cursor::new(Vec::new());
        let mut slice = &data[..];
        let (total, pad) = write_zip_stream_impl(
            &mut slice,
            data.len() as u64,
            &sha,
            name,
            target,
            &mut cur,
            true,
            force_eocd64,
        )
        .unwrap();
        assert_eq!(total, target);
        assert!(pad > 0);
        let blob = cur.into_inner();
        assert_eq!(
            blob.windows(4).any(|w| w == b"PK\x06\x06"),
            expect_eocd64,
            "ZIP64 EOCD presence"
        );
        assert_eq!(
            blob.windows(4).any(|w| w == b"PK\x06\x07"),
            expect_eocd64,
            "ZIP64 locator presence"
        );
        // 条目尺寸走 ZIP64 extra field（0x0001, 16 字节）
        assert!(blob.windows(4).any(|w| w == b"\x01\x00\x10\x00"));
        assert_eq!(blob.len() as u64, target);

        let src = dir.join("z64.zip");
        let dst = dir.join("z64.out");
        std::fs::write(&src, &blob).unwrap();
        let (fmt, size, inner, out_sha) = decode_file(&src, &dst).unwrap();
        assert_eq!(fmt, "zip");
        assert_eq!(size, data.len() as u64);
        assert_eq!(inner, name);
        assert_eq!(out_sha, sha);
        assert_eq!(std::fs::read(&dst).unwrap(), data);
        assert!(verify_file(&src, "zip", &sha));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn zip64_extra_only_roundtrip_with_prefix() {
        roundtrip_forced_zip64(false, false);
    }

    #[test]
    fn zip64_eocd_roundtrip_with_prefix() {
        roundtrip_forced_zip64(true, true);
    }
}
