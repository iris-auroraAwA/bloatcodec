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
//!
//! 所有写出 / 校验 / 解码路径都是流式的，内存占用与目标体积无关。

use std::fs::File;
use std::io::{self, BufReader, BufWriter, Read, Seek, SeekFrom, Write};
use std::path::Path;

use flate2::read::{DeflateDecoder, MultiGzDecoder};
use flate2::write::DeflateEncoder;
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

// --------------------------------------------------------------------------
// 哈希与确定性填充
// --------------------------------------------------------------------------

pub fn sha256_hex(data: &[u8]) -> String {
    hex(&Sha256::digest(data))
}

fn hex(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut s = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        s.push(HEX[(b >> 4) as usize] as char);
        s.push(HEX[(b & 0x0f) as usize] as char);
    }
    s
}

/// 由源文件内容派生的种子：同样的输入永远生成同样的膨胀字节。
pub fn seed(data: &[u8]) -> [u8; 32] {
    let mut h = Sha256::new();
    h.update(b"BloatCodec/");
    h.update(VERSION.as_bytes());
    h.update(sha256_hex(data).as_bytes());
    h.finalize().into()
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

// --------------------------------------------------------------------------
// 编码（膨胀）
// --------------------------------------------------------------------------

/// BC-1 主算法（流式）：把膨胀后的 gzip 写入 `fh`，返回 (总字节数, 空成员个数)。
///
/// 逐成员生成、逐成员写出，内存占用与目标体积无关。
pub fn write_gz<W: Write>(data: &[u8], target_size: u64, fh: &mut W) -> io::Result<(u64, u64)> {
    // 源文件正常压成 1 个 gzip 成员（mtime=0，OS=Unix，输出确定）
    let mut enc = GzBuilder::new()
        .mtime(0)
        .operating_system(3)
        .write(Vec::new(), Compression::best());
    enc.write_all(data)?;
    let payload = enc.finish()?;
    fh.write_all(&payload)?;
    let mut total = payload.len() as u64;
    if target_size <= total {
        return Ok((total, 0));
    }

    let seed = seed(data);
    let mut remaining = target_size - total;
    let mut members: u64 = 0;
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

        fh.write_all(&buf)?;
        let len = MEMBER_OVERHEAD + xlen;
        total += len;
        remaining = remaining.saturating_sub(len);
        members += 1;
    }
    Ok((total, members))
}

/// 返回 (膨胀后的 .gz 内容, 空成员个数)。仅用于小体积测试 / 演示。
pub fn encode_gz(data: &[u8], target_size: u64) -> io::Result<(Vec<u8>, u64)> {
    let mut buf = Vec::new();
    let (_, members) = write_gz(data, target_size, &mut buf)?;
    Ok((buf, members))
}

/// 构造单文件标准 zip（deflate，日期固定为 1980-01-01，UTF-8 文件名带 0x0800 标志）。
pub fn build_zip(data: &[u8], name: &str) -> io::Result<Vec<u8>> {
    if data.len() > u32::MAX as usize || name.len() > u16::MAX as usize {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "zip 单文件超过 4 GiB 上限",
        ));
    }
    let mut enc = DeflateEncoder::new(Vec::new(), Compression::best());
    enc.write_all(data)?;
    let compressed = enc.finish()?;

    let crc = crc32fast::hash(data);
    let csize = compressed.len() as u32;
    let usize32 = data.len() as u32;
    let name_bytes = name.as_bytes();
    let flags: u16 = if name.is_ascii() { 0 } else { 0x0800 };
    let method: u16 = 8;
    let dos_time: u16 = 0;
    let dos_date: u16 = 0x0021; // 1980-01-01

    let mut out = Vec::with_capacity(30 + name_bytes.len() + compressed.len() + 46 + name_bytes.len() + 22);

    // Local file header
    out.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
    out.extend_from_slice(&20u16.to_le_bytes()); // version needed
    out.extend_from_slice(&flags.to_le_bytes());
    out.extend_from_slice(&method.to_le_bytes());
    out.extend_from_slice(&dos_time.to_le_bytes());
    out.extend_from_slice(&dos_date.to_le_bytes());
    out.extend_from_slice(&crc.to_le_bytes());
    out.extend_from_slice(&csize.to_le_bytes());
    out.extend_from_slice(&usize32.to_le_bytes());
    out.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes()); // extra len
    out.extend_from_slice(name_bytes);
    out.extend_from_slice(&compressed);

    let cd_offset = out.len() as u32;

    // Central directory header
    out.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
    out.extend_from_slice(&0x031Eu16.to_le_bytes()); // version made by: Unix, 3.0
    out.extend_from_slice(&20u16.to_le_bytes());
    out.extend_from_slice(&flags.to_le_bytes());
    out.extend_from_slice(&method.to_le_bytes());
    out.extend_from_slice(&dos_time.to_le_bytes());
    out.extend_from_slice(&dos_date.to_le_bytes());
    out.extend_from_slice(&crc.to_le_bytes());
    out.extend_from_slice(&csize.to_le_bytes());
    out.extend_from_slice(&usize32.to_le_bytes());
    out.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes()); // extra len
    out.extend_from_slice(&0u16.to_le_bytes()); // comment len
    out.extend_from_slice(&0u16.to_le_bytes()); // disk number start
    out.extend_from_slice(&0u16.to_le_bytes()); // internal attrs
    out.extend_from_slice(&(0o100_644u32 << 16).to_le_bytes()); // external attrs: regular file 0644
    out.extend_from_slice(&0u32.to_le_bytes()); // local header offset (relative to zip start)
    out.extend_from_slice(name_bytes);

    let cd_size = out.len() as u32 - cd_offset;

    // End of central directory
    out.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes()); // this disk
    out.extend_from_slice(&0u16.to_le_bytes()); // cd disk
    out.extend_from_slice(&1u16.to_le_bytes()); // entries on this disk
    out.extend_from_slice(&1u16.to_le_bytes()); // total entries
    out.extend_from_slice(&cd_size.to_le_bytes());
    out.extend_from_slice(&cd_offset.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes()); // comment len
    Ok(out)
}

/// ZIP 兼容模式（流式）：标准 zip 前写一段膨胀区。返回 (总字节数, 膨胀区字节数)。
pub fn write_zip<W: Write>(
    data: &[u8],
    name: &str,
    target_size: u64,
    fh: &mut W,
) -> io::Result<(u64, u64)> {
    let archive = build_zip(data, name)?;
    let pad = target_size.saturating_sub(archive.len() as u64);
    let mut total = 0u64;
    if pad > 0 {
        let seed = seed(data);
        total += write_filler_chunks(&seed, 0xFFFF_FFFF, pad, fh)?;
    }
    fh.write_all(&archive)?;
    total += archive.len() as u64;
    Ok((total, pad))
}

/// 返回 (内容, 膨胀区字节数)。仅用于小体积测试 / 演示。
pub fn encode_zip(data: &[u8], name: &str, target_size: u64) -> io::Result<(Vec<u8>, u64)> {
    let mut buf = Vec::new();
    let (_, pad) = write_zip(data, name, target_size, &mut buf)?;
    Ok((buf, pad))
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

/// 解析 zip 的 EOCD / 中央目录，要求恰好 1 个非目录条目；返回 (条目, 数据区在文件中的偏移)。
/// 自动兼容带任意前缀数据的 zip（SFX 式归档）。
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
    let entries_total = u16::from_le_bytes([e[10], e[11]]);
    let cd_size = u32::from_le_bytes([e[12], e[13], e[14], e[15]]) as u64;
    let cd_offset = u32::from_le_bytes([e[16], e[17], e[18], e[19]]) as u64;
    if entries_total == 0xFFFF || cd_size == 0xFFFF_FFFF || cd_offset == 0xFFFF_FFFF {
        return Err("暂不支持 zip64 归档".into());
    }

    let eocd_file_pos = tail_start + eocd_rel as u64;
    let cd_file_pos = eocd_file_pos
        .checked_sub(cd_size)
        .ok_or_else(|| "不是有效的 zip 文件".to_string())?;
    // zip 规范里中央目录偏移是相对 zip 起始位置的；前缀长度 = 实际位置 - 记录偏移
    let prefix = cd_file_pos
        .checked_sub(cd_offset)
        .ok_or_else(|| "不是有效的 zip 文件".to_string())?;

    let mut cd = vec![0u8; cd_size as usize];
    file.seek(SeekFrom::Start(cd_file_pos))
        .map_err(|e| e.to_string())?;
    file.read_exact(&mut cd).map_err(|e| e.to_string())?;

    let mut entries: Vec<ZipEntry> = Vec::new();
    let mut p = 0usize;
    while p + 46 <= cd.len() && &cd[p..p + 4] == b"PK\x01\x02" {
        let method = u16::from_le_bytes([cd[p + 10], cd[p + 11]]);
        let crc = u32::from_le_bytes([cd[p + 16], cd[p + 17], cd[p + 18], cd[p + 19]]);
        let csize = u32::from_le_bytes([cd[p + 20], cd[p + 21], cd[p + 22], cd[p + 23]]) as u64;
        let namelen = u16::from_le_bytes([cd[p + 28], cd[p + 29]]) as usize;
        let extralen = u16::from_le_bytes([cd[p + 30], cd[p + 31]]) as usize;
        let commentlen = u16::from_le_bytes([cd[p + 32], cd[p + 33]]) as usize;
        let local_offset =
            u32::from_le_bytes([cd[p + 42], cd[p + 43], cd[p + 44], cd[p + 45]]) as u64;
        if p + 46 + namelen > cd.len() {
            return Err("zip 中央目录损坏".into());
        }
        let name = String::from_utf8_lossy(&cd[p + 46..p + 46 + namelen]).to_string();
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
        let dir = std::env::temp_dir().join(format!("bloatcodec-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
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
}
