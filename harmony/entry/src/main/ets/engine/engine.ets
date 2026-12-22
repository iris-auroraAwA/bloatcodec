// ---------------------------------------------------------------------------
// BC-1 引擎（鸿蒙 ArkTS 版，纯 TS 算法）
// gzip：数据成员(stored deflate) + N 个 FEXTRA 空成员（ChaCha20 确定性填充）
// zip ：前缀膨胀区 + 标准 zip 归档（stored deflate，≥4GiB 自动 ZIP64）
// 解码：多成员 gzip / 带前缀 zip，逐成员 CRC32 + ISIZE 校验。
// ---------------------------------------------------------------------------

import { ByteSource, ByteSink, CompressResult, DecompressResult, ProgressCallback } from './types';
import { Sha256, sha256Hex, seedFromShaHex, fillChaCha, crc32Update, bytesToHex, utf8Encode, utf8Decode } from './crypto';
import { deflateStored, inflateMem, writeU16, writeU32, ArraySink } from './deflate';

const GZ_MAGIC: number = 0x8b1f;
const EMPTY_DEFLATE: number = 0x0003;  // 小端 03 00
const MAX_XLEN: number = 0xffff;
const MEMBER_OVERHEAD: number = 22;    // 10 头 + 2 XLEN + 2 空块 + 4 CRC + 4 ISIZE
const MAX_MEMBER: number = MEMBER_OVERHEAD + MAX_XLEN;  // 65557
const ZIP64_THRESHOLD: number = 0xff000000;

// zip 签名（小端读取用）
const ZIP_LOCAL_SIG: number = 0x04034b50;
const ZIP_CENTRAL_SIG: number = 0x02014b50;
const ZIP_EOCD_SIG: number = 0x06054b50;
const ZIP64_EOCD_SIG: number = 0x06064b50;
const ZIP64_LOCATOR_SIG: number = 0x07064b50;

/** 计算 32 位无符号 CRC（小端字节）。 */
function readU32(data: Uint8Array, off: number): number {
  return (data[off] | (data[off + 1] << 8) | (data[off + 2] << 16) | (data[off + 3] << 24)) >>> 0;
}
function readU16(data: Uint8Array, off: number): number {
  return (data[off] | (data[off + 1] << 8)) >>> 0;
}
function readU64(data: Uint8Array, off: number): number {
  const lo = readU32(data, off);
  const hi = readU32(data, off + 4);
  return lo + hi * 0x100000000;
}

/** 带哈希/CRC 统计的流式 source 包装（单遍算 sha + crc + size）。 */
class HashSource implements ByteSource {
  private src: ByteSource;
  private sha: Sha256 = new Sha256();
  private crc: number = 0;
  size: number = 0;
  constructor(src: ByteSource) { this.src = src; }
  read(buf: Uint8Array, offset: number, length: number): number {
    const n = this.src.read(buf, offset, length);
    if (n > 0) {
      this.sha.update(buf, offset, n);
      this.crc = crc32Update(this.crc, buf, offset, n);
      this.size += n;
    }
    return n;
  }
  close(): void { this.src.close(); }
  crc32(): number { return this.crc; }
  shaHex(): string { return this.sha.finalizeHex(); }
}

/** 可回退的 source（zip 需要两遍读源）。 */
class SeekableHashSource implements ByteSource {
  private src: ByteSource;
  private tee: HashSource | null = null;
  constructor(src: ByteSource) { this.src = src; }
  /** 第一遍：统计 sha / crc / size。 */
  scan(): void {
    const hs = new HashSource(this.src);
    const buf = new Uint8Array(1 << 20);
    while (hs.read(buf, 0, buf.length) > 0) { /* 全部读取 */ }
    this.tee = hs;
  }
  get shaHex(): string { return this.tee!.shaHex(); }
  get crc32(): number { return this.tee!.crc32(); }
  get size(): number { return this.tee!.size; }
  rewind(): void { /* 由上层重新打开 source 实现 */ }
  read(buf: Uint8Array, offset: number, length: number): number { return this.src.read(buf, offset, length); }
  close(): void { this.src.close(); }
}

/** 写填充字节到 sink（按 1 MiB 分块，第 i 块用密钥流 index+i）。 */
function writeFill(seed: Uint8Array, startIndex: number, size: number, sink: ByteSink): void {
  const BLOCK = 1 << 20;
  const buf = new Uint8Array(BLOCK);
  let written = 0;
  let i = 0;
  while (written < size) {
    const n = Math.min(BLOCK, size - written);
    fillChaCha(seed, (startIndex + i) >>> 0, buf, 0, n);
    sink.write(buf, 0, n);
    written += n;
    i++;
  }
}

// ---------------------------- gzip 压缩 ------------------------------------

/**
 * 流式 BC-1 gzip 压缩。src 会被读到 EOF；target 为目标体积。
 * 返回 (总字节数, 空成员数, 源大小, 源 sha)。
 */
export function compressGz(
  src: ByteSource,
  target: number,
  sink: ByteSink,
  progress?: ProgressCallback
): CompressResult {
  const hs = new HashSource(src);
  // 1) 数据成员头：1f 8b 08 00 [mtime=0] 00 03，FLG=0（无 FEXTRA）
  const header = Uint8Array.of(0x1f, 0x8b, 0x08, 0x00, 0, 0, 0, 0, 0x00, 0x03);
  sink.write(header, 0, 10);
  let total = 10;
  // 2) stored deflate（同时算 sha/crc/size）
  const deflateBytes = deflateStored(hs, sink, progress ? (n) => progress(hs.size, target) : undefined);
  total += deflateBytes;
  const crc = hs.crc32();
  const size = hs.size;
  const sha = hs.shaHex();
  // 3) CRC32 + ISIZE
  writeU32(sink, crc);
  writeU32(sink, size >>> 0);
  total += 8;

  // 4) 空成员
  let members = 0;
  let remaining = target - total;
  if (remaining > 0) {
    const seed = seedFromShaHex(sha);
    const buf = new Uint8Array(MAX_MEMBER);
    while (remaining > 0) {
      let xlen: number;
      if (remaining >= MAX_MEMBER) xlen = MAX_XLEN;
      else if (remaining >= MEMBER_OVERHEAD) xlen = remaining - MEMBER_OVERHEAD;
      else xlen = MAX_XLEN;
      // 10 字节头：FLG=0x04 (FEXTRA)
      const h = Uint8Array.of(0x1f, 0x8b, 0x08, 0x04, 0, 0, 0, 0, 0x00, 0x03);
      sink.write(h, 0, 10);
      writeU16(sink, xlen);
      fillChaCha(seed, members >>> 0, buf, 0, xlen);
      sink.write(buf, 0, xlen);
      const empty = Uint8Array.of(0x03, 0x00, 0, 0, 0, 0, 0, 0, 0, 0); // 空块 + CRC + ISIZE
      sink.write(empty, 0, 10);
      const len = MEMBER_OVERHEAD + xlen;
      total += len;
      remaining -= len;
      members++;
      if (progress) progress(Math.min(total, target), target);
    }
  }
  sink.flush();
  return {
    outputSize: total, members, padBytes: 0, sourceSize: size,
    sha256: sha, format: 'gz'
  };
}

// ---------------------------- zip 压缩 ------------------------------------

/** stored deflate 的字节数：每个数据块 5 字节开销 + 末尾空块 5 字节。 */
function storedDeflateSize(size: number): number {
  const chunks = Math.ceil(size / 65535);
  return size + 5 * chunks + 5;
}

/**
 * BC-1 zip 压缩：前缀膨胀区 + 标准 zip 归档（stored）。
 * openSource 是工厂：每次调用返回一个全新的、位于起点的 source（用于两遍读）。
 */
export function compressZip(
  openSource: () => ByteSource,
  sourceSize: number,
  target: number,
  name: string,
  sink: ByteSink,
  progress?: ProgressCallback
): CompressResult {
  // 第一遍：算 sha + crc（流式，不占大内存）
  const scanSrc = openSource();
  const hs = new HashSource(scanSrc);
  const sbuf = new Uint8Array(1 << 20);
  while (hs.read(sbuf, 0, sbuf.length) > 0) { /* scan */ }
  scanSrc.close();
  const sha = hs.shaHex();
  const crc = hs.crc32();
  const size = hs.size;
  const seed = seedFromShaHex(sha);

  const nameBytes = utf8Encode(name);
  const zip64: boolean = size >= ZIP64_THRESHOLD;
  const flags: number = isAscii(name) ? 0 : 0x0800;
  const method = 8; // deflate（数据用 stored DEFLATE 块，仍是合法 method=8）
  const versionNeeded: number = zip64 ? 45 : 20;
  const extraLen: number = zip64 ? 20 : 0;
  const csize = storedDeflateSize(size);
  const u32max: number = 0xffffffff;

  const localHeaderSize = 30 + nameBytes.length + extraLen;
  const centralSize = 46 + nameBytes.length + extraLen;
  const eocdSize = 22;
  const archiveSize = localHeaderSize + csize + centralSize + eocdSize;
  const pad = Math.max(0, target - archiveSize);

  // 1) 前缀膨胀区
  writeFill(seed, 0, pad, sink);
  if (progress) progress(0, target);

  // 2) local file header（CRC / 大小已知，直接写正确值）
  const lh = new ArraySink();
  writeU32(lh, ZIP_LOCAL_SIG);
  writeU16(lh, versionNeeded);
  writeU16(lh, flags);
  writeU16(lh, method);
  writeU16(lh, 0);       // dos time
  writeU16(lh, 0x0021);  // dos date 1980-01-01
  writeU32(lh, crc);
  writeU32(lh, zip64 ? u32max : csize);
  writeU32(lh, zip64 ? u32max : (size >>> 0));
  writeU16(lh, nameBytes.length);
  writeU16(lh, extraLen);
  sink.write(lh.toBytes(), 0, lh.written);
  sink.write(nameBytes, 0, nameBytes.length);
  if (zip64) {
    const z64 = new ArraySink();
    writeU16(z64, 0x0001); writeU16(z64, 16);
    writeU64To(z64, size); writeU64To(z64, csize);
    sink.write(z64.toBytes(), 0, z64.written);
  }

  // 3) 第二遍：stored deflate 数据
  const dataSrc = openSource();
  deflateStored(dataSrc, sink, progress ? (n) => progress(pad + n, target) : undefined);
  dataSrc.close();

  // 4) central directory
  const cd = new ArraySink();
  writeU32(cd, ZIP_CENTRAL_SIG);
  writeU16(cd, 0x031e);       // version made by (Unix)
  writeU16(cd, versionNeeded);
  writeU16(cd, flags);
  writeU16(cd, method);
  writeU16(cd, 0);
  writeU16(cd, 0x0021);
  writeU32(cd, crc);
  writeU32(cd, zip64 ? u32max : csize);
  writeU32(cd, zip64 ? u32max : (size >>> 0));
  writeU16(cd, nameBytes.length);
  writeU16(cd, extraLen);
  writeU16(cd, 0);            // file comment
  writeU16(cd, 0);            // disk number
  writeU16(cd, 0);            // internal attrs
  writeU32(cd, 0o100644 << 16); // external attrs
  writeU32(cd, 0);            // local header offset (相对归档起点)
  sink.write(cd.toBytes(), 0, cd.written);
  sink.write(nameBytes, 0, nameBytes.length);
  if (zip64) {
    const z64 = new ArraySink();
    writeU16(z64, 0x0001); writeU16(z64, 16);
    writeU64To(z64, size); writeU64To(z64, csize);
    sink.write(z64.toBytes(), 0, z64.written);
  }

  // 5) EOCD
  const eocd = new ArraySink();
  writeU32(eocd, ZIP_EOCD_SIG);
  writeU16(eocd, 0);
  writeU16(eocd, 0);
  writeU16(eocd, 1);
  writeU16(eocd, 1);
  writeU32(eocd, centralSize);
  writeU32(eocd, localHeaderSize + csize);
  writeU16(eocd, 0);
  sink.write(eocd.toBytes(), 0, eocd.written);
  sink.flush();

  const total = pad + archiveSize;
  return {
    outputSize: total, members: 0, padBytes: pad, sourceSize: size,
    sha256: sha, format: 'zip'
  };
}

function writeU64To(sink: ByteSink, v: number): void {
  const lo = v >>> 0;
  const hi = Math.floor(v / 0x100000000) >>> 0;
  writeU32(sink, lo);
  writeU32(sink, hi);
}

function isAscii(s: string): boolean {
  for (let i = 0; i < s.length; i++) if (s.charCodeAt(i) > 127) return false;
  return true;
}

// ---------------------------- gzip 解压 ------------------------------------

/** 多成员 gzip 解压：逐成员 FEXTRA 跳过 + deflate 解压 + CRC/ISIZE 校验。 */
export function decompressGz(data: Uint8Array, out: ByteSink): DecompressResult {
  let pos = 0;
  let totalOut = 0;
  const sha = new Sha256();
  const emit = (bytes: Uint8Array): void => {
    out.write(bytes, 0, bytes.length);
    sha.update(bytes, 0, bytes.length);
    totalOut += bytes.length;
  };

  while (pos + 18 <= data.length) {
    if (readU16(data, pos) !== GZ_MAGIC) throw new Error('不是有效的 gzip 文件');
    if (data[pos + 2] !== 8) throw new Error('不支持的 gzip 压缩方法');
    const flg = data[pos + 3];
    let p = pos + 10;
    // FEXTRA
    if ((flg & 0x04) !== 0) {
      if (p + 2 > data.length) throw new Error('gzip FEXTRA 截断');
      const xlen = readU16(data, p);
      p += 2 + xlen;
    }
    // FNAME
    if ((flg & 0x08) !== 0) { while (p < data.length && data[p] !== 0) p++; p++; }
    // FCOMMENT
    if ((flg & 0x10) !== 0) { while (p < data.length && data[p] !== 0) p++; p++; }
    // FHCRC
    if ((flg & 0x02) !== 0) p += 2;

    const res = inflateMem(data, p);
    emit(res.bytes);
    // CRC32 / ISIZE
    const crcOff = res.endPos;
    if (crcOff + 8 > data.length) throw new Error('gzip 尾部截断');
    const wantCrc = readU32(data, crcOff);
    const wantSize = readU32(data, crcOff + 4);
    const gotCrc = crc32Update(0, res.bytes, 0, res.bytes.length);
    if (wantCrc !== gotCrc || wantSize !== (res.bytes.length >>> 0)) {
      throw new Error('gzip 校验失败（CRC32 / ISIZE 不符）');
    }
    pos = crcOff + 8;
  }
  out.flush();
  const digest = bytesToHex(sha.finalize());
  const preview = utf8Decode(data.subarray(0, Math.min(256, data.length)), 0, Math.min(256, data.length));
  // preview 应是解压内容，此处调用方用输出文件重算；这里给空，UI 层覆盖
  return {
    outputSize: totalOut, format: 'gzip', innerName: '', sha256: digest, preview: ''
  };
}

// ---------------------------- zip 解压 ------------------------------------

/** 解压 zip（支持任意前缀、stored / deflate、ZIP64）。返回输出与内部文件名。 */
export function decompressZip(data: Uint8Array, out: ByteSink): DecompressResult {
  // 找 EOCD（从尾部向前搜）
  let eocd = -1;
  for (let i = data.length - 22; i >= 0 && i >= data.length - 66000; i--) {
    if (readU32(data, i) === ZIP_EOCD_SIG) { eocd = i; break; }
  }
  if (eocd < 0) throw new Error('找不到 zip EOCD');
  let entries = readU16(data, eocd + 10);
  let cdSize = readU32(data, eocd + 12);
  let cdOff = readU32(data, eocd + 16);
  // ZIP64 locator
  if (cdOff === 0xffffffff || cdSize === 0xffffffff) {
    const loc = eocd - 20;
    if (loc >= 0 && readU32(data, loc) === ZIP64_LOCATOR_SIG) {
      const z64off = readU64(data, loc + 8);
      if (z64off + 56 <= data.length && readU32(data, z64off) === ZIP64_EOCD_SIG) {
        entries = readU32(data, z64off + 32);
        cdSize = readU64(data, z64off + 40);
        cdOff = readU64(data, z64off + 48);
      }
    }
  }
  if (entries !== 1) throw new Error('仅支持单个文件的 zip（当前 ' + entries + ' 个）');

  // 归档可能有前缀膨胀区（SFX 用法）：EOCD 中的 cdOff 是相对归档起点的偏移。
  // archiveBase = eocd - cdSize - cdOff 即为归档实际起点（无前缀时为 0）。
  const archiveBase = eocd - cdSize - cdOff;
  let p = archiveBase + cdOff;
  if (readU32(data, p) !== ZIP_CENTRAL_SIG) throw new Error('中央目录损坏');
  const method = readU16(data, p + 10);
  const compSize32 = readU32(data, p + 20);
  const uncompSize32 = readU32(data, p + 24);
  const nameLen = readU16(data, p + 28);
  const extraLen = readU16(data, p + 30);
  const commentLen = readU16(data, p + 32);
  const localOff = readU32(data, p + 42);
  const name = utf8Decode(data, p + 46, nameLen);
  let compSize = compSize32;
  let uncompSize = uncompSize32;
  if (compSize32 === 0xffffffff || uncompSize32 === 0xffffffff) {
    let ep = p + 46 + nameLen;
    const end = ep + extraLen;
    while (ep + 4 <= end) {
      const id = readU16(data, ep);
      const sz = readU16(data, ep + 2);
      if (id === 0x0001) {
        let q = ep + 4;
        if (uncompSize32 === 0xffffffff) { uncompSize = readU64(data, q); q += 8; }
        if (compSize32 === 0xffffffff) { compSize = readU64(data, q); q += 8; }
      }
      ep += 4 + sz;
    }
  }
  // cdSize / commentLen 已解析，此处不额外使用

  // local header（localOff 同样相对归档起点，需加前缀基址）
  const localAbs = archiveBase + localOff;
  if (readU32(data, localAbs) !== ZIP_LOCAL_SIG) throw new Error('本地头损坏');
  const lNameLen = readU16(data, localAbs + 26);
  const lExtraLen = readU16(data, localAbs + 28);
  const dataStart = localAbs + 30 + lNameLen + lExtraLen;

  let plain: Uint8Array;
  if (method === 0) {
    plain = data.subarray(dataStart, dataStart + compSize);
  } else if (method === 8) {
    plain = inflateMem(data, dataStart).bytes;
  } else {
    throw new Error('不支持的 zip 压缩方法 ' + method);
  }
  out.write(plain, 0, plain.length);
  out.flush();
  const sha = new Sha256();
  sha.update(plain, 0, plain.length);
  const digest = bytesToHex(sha.finalize());
  if (plain.length !== uncompSize) throw new Error('zip 还原大小不符');
  return {
    outputSize: plain.length, format: 'zip', innerName: name,
    sha256: digest, preview: utf8Decode(plain, 0, Math.min(256, plain.length))
  };
}

/** 判断是否为 gzip / zip 归档。 */
export function detectFormat(data: Uint8Array): 'gz' | 'zip' | 'unknown' {
  if (data.length >= 2 && data[0] === 0x1f && data[1] === 0x8b) return 'gz';
  if (data.length >= 4 && readU32(data, 0) === ZIP_LOCAL_SIG) return 'zip';
  // 带前缀的 zip：搜索 EOCD
  for (let i = data.length - 22; i >= 0 && i >= data.length - 66000; i--) {
    if (readU32(data, i) === ZIP_EOCD_SIG) return 'zip';
  }
  return 'unknown';
}
