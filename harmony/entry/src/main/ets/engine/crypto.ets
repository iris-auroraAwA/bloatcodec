// ---------------------------------------------------------------------------
// 加密原语（纯 TS，无鸿蒙依赖）：SHA-256 / ChaCha20 / CRC32 / hex / UTF-8
// 与 Rust 版（sha2 + 自实现 ChaCha20）字节级一致，保证填充确定性跨端相同。
// ---------------------------------------------------------------------------

const HEX_CHARS: string = '0123456789abcdef';

export function bytesToHex(bytes: Uint8Array): string {
  let s: string = '';
  for (let i = 0; i < bytes.length; i++) {
    const b = bytes[i];
    s += HEX_CHARS.charAt((b >> 4) & 0x0f);
    s += HEX_CHARS.charAt(b & 0x0f);
  }
  return s;
}

/** UTF-8 编码（不依赖 TextEncoder，纯 TS）。 */
export function utf8Encode(text: string): Uint8Array {
  const out: number[] = [];
  for (let i = 0; i < text.length; i++) {
    let c = text.charCodeAt(i);
    if (c < 0x80) {
      out.push(c);
    } else if (c < 0x800) {
      out.push(0xc0 | (c >> 6), 0x80 | (c & 0x3f));
    } else if (c >= 0xd800 && c <= 0xdbff && i + 1 < text.length) {
      const c2 = text.charCodeAt(i + 1);
      if (c2 >= 0xdc00 && c2 <= 0xdfff) {
        const cp = 0x10000 + ((c - 0xd800) << 10) + (c2 - 0xdc00);
        out.push(0xf0 | (cp >> 18), 0x80 | ((cp >> 12) & 0x3f), 0x80 | ((cp >> 6) & 0x3f), 0x80 | (cp & 0x3f));
        i++;
      } else {
        out.push(0xef, 0xbf, 0xbd);
      }
    } else if (c >= 0xd800 && c <= 0xdfff) {
      out.push(0xef, 0xbf, 0xbd);
    } else {
      out.push(0xe0 | (c >> 12), 0x80 | ((c >> 6) & 0x3f), 0x80 | (c & 0x3f));
    }
  }
  return Uint8Array.from(out);
}

/** UTF-8 解码（带替换字符，纯 TS）。 */
export function utf8Decode(bytes: Uint8Array, offset: number, length: number): string {
  let s: string = '';
  let i = offset;
  const end = offset + length;
  while (i < end) {
    const b0 = bytes[i++];
    if (b0 < 0x80) {
      s += String.fromCharCode(b0);
    } else if ((b0 & 0xe0) === 0xc0 && i < end) {
      const b1 = bytes[i++];
      s += String.fromCharCode(((b0 & 0x1f) << 6) | (b1 & 0x3f));
    } else if ((b0 & 0xf0) === 0xe0 && i + 1 < end) {
      const b1 = bytes[i++];
      const b2 = bytes[i++];
      s += String.fromCharCode(((b0 & 0x0f) << 12) | ((b1 & 0x3f) << 6) | (b2 & 0x3f));
    } else if ((b0 & 0xf8) === 0xf0 && i + 2 < end) {
      const b1 = bytes[i++];
      const b2 = bytes[i++];
      const b3 = bytes[i++];
      const cp = ((b0 & 0x07) << 18) | ((b1 & 0x3f) << 12) | ((b2 & 0x3f) << 6) | (b3 & 0x3f);
      const v = cp - 0x10000;
      s += String.fromCharCode(0xd800 + (v >> 10), 0xdc00 + (v & 0x3ff));
    } else {
      s += '\ufffd';
    }
  }
  return s;
}

// ---------------------------- SHA-256 --------------------------------------

const SHA_K: number[] = [
  0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
  0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
  0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
  0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
  0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
  0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
  0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
  0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2
];

/** 增量 SHA-256。 */
export class Sha256 {
  private h: number[] = [0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19];
  private buf: Uint8Array = new Uint8Array(64);
  private bufLen: number = 0;
  private total: number = 0;
  private w: number[] = new Array<number>(64).fill(0);

  update(data: Uint8Array, offset: number, length: number): void {
    this.total += length;
    let pos = offset;
    let remaining = length;
    while (remaining > 0) {
      const space = 64 - this.bufLen;
      const n = Math.min(space, remaining);
      for (let i = 0; i < n; i++) {
        this.buf[this.bufLen + i] = data[pos + i];
      }
      this.bufLen += n;
      pos += n;
      remaining -= n;
      if (this.bufLen === 64) {
        this.compress(this.buf, 0);
        this.bufLen = 0;
      }
    }
  }

  private compress(block: Uint8Array, off: number): void {
    const w = this.w;
    for (let i = 0; i < 16; i++) {
      const j = off + i * 4;
      w[i] = ((block[j] << 24) | (block[j + 1] << 16) | (block[j + 2] << 8) | block[j + 3]) >>> 0;
    }
    for (let i = 16; i < 64; i++) {
      const s0 = rotr(w[i - 15], 7) ^ rotr(w[i - 15], 18) ^ (w[i - 15] >>> 3);
      const s1 = rotr(w[i - 2], 17) ^ rotr(w[i - 2], 19) ^ (w[i - 2] >>> 10);
      w[i] = (w[i - 16] + s0 + w[i - 7] + s1) >>> 0;
    }
    let a = this.h[0], b = this.h[1], c = this.h[2], d = this.h[3];
    let e = this.h[4], f = this.h[5], g = this.h[6], h = this.h[7];
    for (let i = 0; i < 64; i++) {
      const S1 = rotr(e, 6) ^ rotr(e, 11) ^ rotr(e, 25);
      const ch = (e & f) ^ ((~e) & g);
      const t1 = (h + S1 + ch + SHA_K[i] + w[i]) >>> 0;
      const S0 = rotr(a, 2) ^ rotr(a, 13) ^ rotr(a, 22);
      const maj = (a & b) ^ (a & c) ^ (b & c);
      const t2 = (S0 + maj) >>> 0;
      h = g; g = f; f = e;
      e = (d + t1) >>> 0;
      d = c; c = b; b = a;
      a = (t1 + t2) >>> 0;
    }
    this.h[0] = (this.h[0] + a) >>> 0;
    this.h[1] = (this.h[1] + b) >>> 0;
    this.h[2] = (this.h[2] + c) >>> 0;
    this.h[3] = (this.h[3] + d) >>> 0;
    this.h[4] = (this.h[4] + e) >>> 0;
    this.h[5] = (this.h[5] + f) >>> 0;
    this.h[6] = (this.h[6] + g) >>> 0;
    this.h[7] = (this.h[7] + h) >>> 0;
  }

  finalize(): Uint8Array {
    const bitLen = this.total * 8;
    this.buf[this.bufLen++] = 0x80;
    if (this.bufLen > 56) {
      while (this.bufLen < 64) this.buf[this.bufLen++] = 0;
      this.compress(this.buf, 0);
      this.bufLen = 0;
    }
    while (this.bufLen < 56) this.buf[this.bufLen++] = 0;
    const hi = Math.floor(bitLen / 0x100000000) >>> 0;
    const lo = bitLen >>> 0;
    this.buf[56] = (hi >>> 24) & 0xff;
    this.buf[57] = (hi >>> 16) & 0xff;
    this.buf[58] = (hi >>> 8) & 0xff;
    this.buf[59] = hi & 0xff;
    this.buf[60] = (lo >>> 24) & 0xff;
    this.buf[61] = (lo >>> 16) & 0xff;
    this.buf[62] = (lo >>> 8) & 0xff;
    this.buf[63] = lo & 0xff;
    this.compress(this.buf, 0);
    const out = new Uint8Array(32);
    for (let i = 0; i < 8; i++) {
      out[i * 4] = (this.h[i] >>> 24) & 0xff;
      out[i * 4 + 1] = (this.h[i] >>> 16) & 0xff;
      out[i * 4 + 2] = (this.h[i] >>> 8) & 0xff;
      out[i * 4 + 3] = this.h[i] & 0xff;
    }
    return out;
  }

  finalizeHex(): string {
    return bytesToHex(this.finalize());
  }
}

function rotr(x: number, n: number): number {
  return ((x >>> n) | (x << (32 - n))) >>> 0;
}

export function sha256Hex(data: Uint8Array): string {
  const h = new Sha256();
  h.update(data, 0, data.length);
  return h.finalizeHex();
}

/** 由源文件 SHA-256 十六进制串派生填充种子：SHA256("BloatCodec/" + "BC-1" + sha)。 */
export function seedFromShaHex(sourceShaHex: string): Uint8Array {
  const s = sha256Hex(utf8Encode('BloatCodec/BC-1' + sourceShaHex));
  const out = new Uint8Array(32);
  for (let i = 0; i < 32; i++) {
    out[i] = parseInt(s.substring(i * 2, i * 2 + 2), 16);
  }
  return out;
}

// ---------------------------- ChaCha20 -------------------------------------

function qr(s: number[], a: number, b: number, c: number, d: number): void {
  s[a] = (s[a] + s[b]) >>> 0; s[d] = (s[d] ^ s[a]) >>> 0; s[d] = rotl(s[d], 16);
  s[c] = (s[c] + s[d]) >>> 0; s[b] = (s[b] ^ s[c]) >>> 0; s[b] = rotl(s[b], 12);
  s[a] = (s[a] + s[b]) >>> 0; s[d] = (s[d] ^ s[a]) >>> 0; s[d] = rotl(s[d], 8);
  s[c] = (s[c] + s[d]) >>> 0; s[b] = (s[b] ^ s[c]) >>> 0; s[b] = rotl(s[b], 7);
}

function rotl(x: number, n: number): number {
  return ((x << n) | (x >>> (32 - n))) >>> 0;
}

function keyWords(seed: Uint8Array): number[] {
  const key: number[] = [0, 0, 0, 0, 0, 0, 0, 0];
  for (let i = 0; i < 8; i++) {
    const j = i * 4;
    key[i] = (seed[j] | (seed[j + 1] << 8) | (seed[j + 2] << 16) | (seed[j + 3] << 24)) >>> 0;
  }
  return key;
}

function chachaBlock(key: number[], counter: number, stream: number, out: Uint8Array, outOff: number): void {
  const init: number[] = [
    0x61707865, 0x3320646e, 0x79622d32, 0x6b206574,
    key[0], key[1], key[2], key[3], key[4], key[5], key[6], key[7],
    counter >>> 0, Math.floor(counter / 0x100000000) >>> 0, stream >>> 0, 0
  ];
  const s: number[] = init.slice();
  for (let r = 0; r < 10; r++) {
    qr(s, 0, 4, 8, 12); qr(s, 1, 5, 9, 13); qr(s, 2, 6, 10, 14); qr(s, 3, 7, 11, 15);
    qr(s, 0, 5, 10, 15); qr(s, 1, 6, 11, 12); qr(s, 2, 7, 8, 13); qr(s, 3, 4, 9, 14);
  }
  for (let i = 0; i < 16; i++) {
    const w = (s[i] + init[i]) >>> 0;
    const j = outOff + i * 4;
    out[j] = w & 0xff;
    out[j + 1] = (w >>> 8) & 0xff;
    out[j + 2] = (w >>> 16) & 0xff;
    out[j + 3] = (w >>> 24) & 0xff;
  }
}

/** 用第 index 条密钥流把 out[offset..offset+length] 填满伪随机字节。 */
export function fillChaCha(seed: Uint8Array, index: number, out: Uint8Array, offset: number, length: number): void {
  const key = keyWords(seed);
  const block = new Uint8Array(64);
  let counter = 0;
  let pos = 0;
  while (pos < length) {
    chachaBlock(key, counter, index, block, 0);
    const n = Math.min(64, length - pos);
    for (let i = 0; i < n; i++) {
      out[offset + pos + i] = block[i];
    }
    pos += n;
    counter++;
  }
}

// ---------------------------- CRC32 ----------------------------------------

let CRC_TABLE: Uint32Array | null = null;

function crcTable(): Uint32Array {
  if (CRC_TABLE !== null) return CRC_TABLE;
  const t = new Uint32Array(256);
  for (let n = 0; n < 256; n++) {
    let c = n;
    for (let k = 0; k < 8; k++) {
      c = (c & 1) ? (0xedb88320 ^ (c >>> 1)) : (c >>> 1);
    }
    t[n] = c >>> 0;
  }
  CRC_TABLE = t;
  return t;
}

/** 增量 CRC32（初始 0，返回无符号）。 */
export function crc32Update(crc: number, data: Uint8Array, offset: number, length: number): number {
  const t = crcTable();
  let c = (crc ^ 0xffffffff) >>> 0;
  for (let i = 0; i < length; i++) {
    c = t[(c ^ data[offset + i]) & 0xff] ^ (c >>> 8);
  }
  return (c ^ 0xffffffff) >>> 0;
}
