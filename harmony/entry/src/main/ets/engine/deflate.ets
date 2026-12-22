// ---------------------------------------------------------------------------
// DEFLATE（RFC 1951）纯 TS 实现：
//  - 压缩：stored（无压缩）块，100% 合法、字节确定、实现简单；BC-1 的膨胀效果
//    由 gzip 空成员 / ZIP 前缀贡献，数据块本身不 Huffman 压缩不影响目标。
//  - 解压：完整支持 stored / fixed / dynamic Huffman（puff.c 算法），基于数组索引
//    精确跟踪位置，能解开任意标准 gzip / zip 流，用于「解压验证」。
// ---------------------------------------------------------------------------

import { ByteSource, ByteSink } from './types';

export function writeU16(sink: ByteSink, v: number): void {
  const b = new Uint8Array(2);
  b[0] = v & 0xff;
  b[1] = (v >>> 8) & 0xff;
  sink.write(b, 0, 2);
}

export function writeU32(sink: ByteSink, v: number): void {
  const b = new Uint8Array(4);
  b[0] = v & 0xff;
  b[1] = (v >>> 8) & 0xff;
  b[2] = (v >>> 16) & 0xff;
  b[3] = (v >>> 24) & 0xff;
  sink.write(b, 0, 4);
}

// ---------------------------- 流式 stored 压缩 -----------------------------

class BitWriter {
  private sink: ByteSink;
  private cur: number = 0;
  private nbits: number = 0;
  written: number = 0;
  private one: Uint8Array = new Uint8Array(1);
  constructor(sink: ByteSink) { this.sink = sink; }
  putBits(value: number, count: number): void {
    for (let i = 0; i < count; i++) {
      this.cur |= ((value >>> i) & 1) << this.nbits;
      this.nbits++;
      if (this.nbits === 8) {
        this.one[0] = this.cur & 0xff;
        this.sink.write(this.one, 0, 1);
        this.written++;
        this.cur = 0;
        this.nbits = 0;
      }
    }
  }
  align(): void {
    if (this.nbits > 0) {
      this.one[0] = this.cur & 0xff;
      this.sink.write(this.one, 0, 1);
      this.written++;
      this.cur = 0;
      this.nbits = 0;
    }
  }
}

/** 把 source 剩余字节以 stored DEFLATE 块写到 sink，返回写出的 deflate 字节数。 */
export function deflateStored(source: ByteSource, sink: ByteSink, progress?: (n: number) => void): number {
  const bw = new BitWriter(sink);
  const CHUNK = 65535;
  const buf = new Uint8Array(CHUNK);
  while (true) {
    const n = source.read(buf, 0, CHUNK);
    if (n === 0) break;
    if (progress) progress(n);
    bw.putBits(0, 1); // BFINAL = 0
    bw.putBits(0, 2); // BTYPE = 00 stored
    bw.align();      // 写 1 字节（块头对齐）
    writeU16(sink, n);
    writeU16(sink, (~n) & 0xffff);
    bw.written += 4; // LEN + NLEN
    sink.write(buf, 0, n);
    bw.written += n;
  }
  bw.putBits(1, 1); // 空末块 BFINAL=1
  bw.putBits(0, 2); // BTYPE = 00 stored
  bw.align();      // 写 1 字节
  writeU16(sink, 0);
  writeU16(sink, 0xffff);
  bw.written += 4; // LEN + NLEN（末块共 1+4=5 字节）
  return bw.written;
}

// ---------------------------- 内存 Source / Sink ---------------------------

export class ArraySource implements ByteSource {
  private data: Uint8Array;
  private pos: number = 0;
  constructor(data: Uint8Array) { this.data = data; }
  read(buf: Uint8Array, offset: number, length: number): number {
    if (this.pos >= this.data.length) return 0;
    const n = Math.min(length, this.data.length - this.pos);
    for (let i = 0; i < n; i++) buf[offset + i] = this.data[this.pos + i];
    this.pos += n;
    return n;
  }
  close(): void {}
}

export class ArraySink implements ByteSink {
  private chunks: Uint8Array[] = [];
  written: number = 0;
  write(buf: Uint8Array, offset: number, length: number): void {
    const c = new Uint8Array(length);
    for (let i = 0; i < length; i++) c[i] = buf[offset + i];
    this.chunks.push(c);
    this.written += length;
  }
  flush(): void {}
  close(): void {}
  toBytes(): Uint8Array {
    const out = new Uint8Array(this.written);
    let p = 0;
    for (const c of this.chunks) {
      for (let i = 0; i < c.length; i++) out[p++] = c[i];
    }
    return out;
  }
}

// ---------------------------- 位游标（数组索引，精确位置） -----------------

class BitCursor {
  data: Uint8Array;
  pos: number;
  private bitBuf: number = 0;
  private bitCount: number = 0;
  constructor(data: Uint8Array, start: number) { this.data = data; this.pos = start; }
  readBits(count: number): number {
    while (this.bitCount < count) {
      const b = this.pos < this.data.length ? this.data[this.pos++] : 0;
      this.bitBuf |= b << this.bitCount;
      this.bitCount += 8;
    }
    const r = this.bitBuf & ((1 << count) - 1);
    this.bitBuf >>>= count;
    this.bitCount -= count;
    return r;
  }
  align(): void { this.bitBuf = 0; this.bitCount = 0; }
  readBytes(out: Uint8Array, offset: number, length: number): number {
    let n = 0;
    while (n < length && this.pos < this.data.length) {
      out[offset + n] = this.data[this.pos++];
      n++;
    }
    return n;
  }
}

// ---------------------------- Huffman 解码（puff.c） -----------------------

class Huffman {
  count: number[] = new Array(16).fill(0);
  symbol: number[] = [];
  constructor(lengths: number[]) {
    for (let i = 0; i < lengths.length; i++) {
      let l = lengths[i];
      if (l > 15) l = 15;
      this.count[l]++;
    }
    this.count[0] = 0;
    let left = 1;
    for (let len = 1; len <= 15; len++) {
      left <<= 1;
      left -= this.count[len];
      if (left < 0) throw new Error('bad huffman left=' + left + ' counts=' + this.count.join(','));
    }
    // symbol 按 canonical code 顺序排列：offs[len] 是该长度首个符号在 symbol 中的序号
    const offs: number[] = new Array(16).fill(0);
    for (let len = 1; len < 15; len++) offs[len + 1] = offs[len] + this.count[len];
    for (let sym = 0; sym < lengths.length; sym++) {
      let l = lengths[sym];
      if (l > 15) l = 15;
      if (l > 0) this.symbol[offs[l]++] = sym;
    }
  }
  decode(br: BitCursor): number {
    let code = 0, first = 0, index = 0;
    for (let len = 1; len <= 15; len++) {
      code |= br.readBits(1);
      const count = this.count[len];
      if (code - count < first) return this.symbol[index + (code - first)];
      index += count;
      first = (first + count) << 1;
      code <<= 1;
    }
    throw new Error('bad huffman code');
  }
}

const LEN_BASE: number[] = [3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115, 131, 163, 195, 227, 258];
const LEN_EXTRA: number[] = [0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0];
const DIST_BASE: number[] = [1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537, 2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577];
const DIST_EXTRA: number[] = [0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12, 13, 13];
const CL_ORDER: number[] = [16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15];
const FIXED_LEN: number[] = [];
for (let i = 0; i < 288; i++) {
  if (i <= 143) FIXED_LEN.push(8);
  else if (i <= 255) FIXED_LEN.push(9);
  else if (i <= 279) FIXED_LEN.push(7);
  else FIXED_LEN.push(8);
}
const FIXED_DIST: number[] = new Array(32).fill(5);

export interface InflateResult {
  bytes: Uint8Array;
  endPos: number;   // deflate 流结束后的字节位置（CRC/ISIZE 起点）
}

/** 从 data[start] 解压一个 raw DEFLATE 流，返回输出与结束位置。 */
export function inflateMem(data: Uint8Array, start: number): InflateResult {
  const br = new BitCursor(data, start);
  const out = new ArraySink();
  const window = new Uint8Array(32768);
  let wpos = 0;
  let total = 0;
  const emit = (b: number): void => {
    window[wpos] = b & 0xff;
    wpos = (wpos + 1) & 0x7fff;
    total++;
    out.write(Uint8Array.of(b & 0xff), 0, 1);
  };
  let last = 0;
  do {
    last = br.readBits(1);
    const type = br.readBits(2);
    if (type === 0) {
      br.align();
      const len = br.readBits(16);
      const nlen = br.readBits(16);
      if (((len ^ 0xffff) & 0xffff) !== (nlen & 0xffff)) throw new Error('stored len mismatch');
      const buf = new Uint8Array(len);
      if (br.readBytes(buf, 0, len) !== len) throw new Error('stored eof');
      for (let i = 0; i < len; i++) emit(buf[i]);
    } else if (type === 1 || type === 2) {
      let litLen: Huffman;
      let distLen: Huffman;
      if (type === 1) {
        litLen = new Huffman(FIXED_LEN);
        distLen = new Huffman(FIXED_DIST);
      } else {
        const hlit = br.readBits(5) + 257;
        const hdist = br.readBits(5) + 1;
        const hclen = br.readBits(4) + 4;
        const cl = new Array<number>(19).fill(0);
        for (let i = 0; i < hclen; i++) cl[CL_ORDER[i]] = br.readBits(3);
        const codeLen = new Huffman(cl);
        const lengths: number[] = [];
        while (lengths.length < hlit + hdist) {
          const sym = codeLen.decode(br);
          if (sym <= 15) lengths.push(sym);
          else if (sym === 16) {
            if (lengths.length === 0) throw new Error('bad repeat');
            const prev = lengths[lengths.length - 1];
            const rep = br.readBits(2) + 3;
            for (let i = 0; i < rep; i++) lengths.push(prev);
          } else if (sym === 17) {
            const rep = br.readBits(3) + 3;
            for (let i = 0; i < rep; i++) lengths.push(0);
          } else if (sym === 18) {
            const rep = br.readBits(7) + 11;
            for (let i = 0; i < rep; i++) lengths.push(0);
          }
        }
        litLen = new Huffman(lengths.slice(0, hlit));
        distLen = new Huffman(lengths.slice(hlit, hlit + hdist));
      }
      while (true) {
        const sym = litLen.decode(br);
        if (sym < 256) emit(sym);
        else if (sym === 256) break;
        else {
          const li = sym - 257;
          if (li >= LEN_BASE.length) throw new Error('bad length');
          const len = LEN_BASE[li] + br.readBits(LEN_EXTRA[li]);
          const dsym = distLen.decode(br);
          if (dsym >= DIST_BASE.length) throw new Error('bad dist');
          const dist = DIST_BASE[dsym] + br.readBits(DIST_EXTRA[dsym]);
          if (dist > total) throw new Error('dist too far');
          for (let i = 0; i < len; i++) emit(window[(wpos - dist) & 0x7fff]);
        }
      }
    } else {
      throw new Error('invalid block type');
    }
  } while (last === 0);
  br.align();
  return { bytes: out.toBytes(), endPos: br.pos };
}

export function inflateRawBytes(data: Uint8Array): Uint8Array {
  return inflateMem(data, 0).bytes;
}
