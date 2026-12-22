import * as fs from 'fs';
import { ArraySource, ArraySink, inflateRawBytes } from '../entry/src/main/ets/engine/deflate';
import { compressGz, compressZip, decompressGz, decompressZip, detectFormat } from '../entry/src/main/ets/engine/engine';
import { sha256Hex } from '../entry/src/main/ets/engine/crypto';

const OUT = __dirname + '/out';
fs.mkdirSync(OUT, { recursive: true });

function check(name: string, cond: boolean, msg: string = '') {
  if (!cond) { console.error('FAIL:', name, msg); process.exit(1); }
  console.log('  ok:', name);
}

// ---- 1. crypto 向量 ----
console.log('== crypto vectors ==');
check('sha256("abc")', sha256Hex(Buffer.from('abc')) === 'ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad');

// ---- 2. gzip: 1B -> 8MiB ----
console.log('== gzip 1B -> 8MiB ==');
{
  const src = Buffer.from('x');
  const sink = new ArraySink();
  const r = compressGz(new ArraySource(new Uint8Array(src)), 8 * 1024 * 1024, sink);
  const blob = Buffer.from(sink.toBytes());
  fs.writeFileSync(OUT + '/one.gz', blob);
  check('gz size exact', blob.length === 8 * 1024 * 1024, 'got ' + blob.length);
  check('gz members', r.members > 0, 'members=' + r.members);
  check('gz sha', r.sha256 === sha256Hex(new Uint8Array(src)));
  // 自解压
  const dsink = new ArraySink();
  const d = decompressGz(new Uint8Array(blob), dsink);
  check('gz self-decompress size', d.outputSize === 1, 'got ' + d.outputSize);
}

// ---- 3. gzip: 0B -> 1MiB ----
console.log('== gzip 0B -> 1MiB ==');
{
  const sink = new ArraySink();
  compressGz(new ArraySource(new Uint8Array(0)), 1024 * 1024, sink);
  const blob = Buffer.from(sink.toBytes());
  fs.writeFileSync(OUT + '/empty.gz', blob);
  check('empty gz size', blob.length === 1024 * 1024);
  const dsink = new ArraySink();
  const d = decompressGz(new Uint8Array(blob), dsink);
  check('empty gz decodes to 0', d.outputSize === 0);
}

// ---- 4. gzip: 文本 -> 4MiB，还原一致 ----
console.log('== gzip text roundtrip ==');
{
  const text = 'hello bloatcodec harmony!\n'.repeat(100);
  const src = Buffer.from(text, 'utf8');
  const sink = new ArraySink();
  compressGz(new ArraySource(new Uint8Array(src)), 4 * 1024 * 1024, sink);
  const blob = Buffer.from(sink.toBytes());
  fs.writeFileSync(OUT + '/text.gz', blob);
  const dsink = new ArraySink();
  decompressGz(new Uint8Array(blob), dsink);
  const restored = Buffer.from(dsink.toBytes());
  check('text roundtrip bytes', restored.equals(src), 'got ' + restored.length + ' want ' + src.length);
}

// ---- 5. zip: 中文名 -> 4MiB ----
console.log('== zip unicode name -> 4MiB ==');
{
  const text = 'zip harmony 测试内容\n'.repeat(50);
  const src = Buffer.from(text, 'utf8');
  const sink = new ArraySink();
  compressZip(() => new ArraySource(new Uint8Array(src)), src.length, 4 * 1024 * 1024, '演示 文件.txt', sink);
  const blob = Buffer.from(sink.toBytes());
  fs.writeFileSync(OUT + '/unicode.zip', blob);
  check('zip size exact', blob.length === 4 * 1024 * 1024, 'got ' + blob.length);
  check('zip detect', detectFormat(new Uint8Array(blob)) === 'zip');
  const dsink = new ArraySink();
  const d = decompressZip(new Uint8Array(blob), dsink);
  check('zip inner name', d.innerName === '演示 文件.txt', 'got ' + d.innerName);
  const restored = Buffer.from(dsink.toBytes());
  check('zip roundtrip bytes', restored.equals(src));
}

// ---- 6. 解压标准 gzip（外部工具生成，fixed/dynamic Huffman）----
console.log('== decompress standard gzip made by system ==');
{
  const data = fs.readFileSync(OUT + '/std.gz');
  const dsink = new ArraySink();
  const d = decompressGz(new Uint8Array(data), dsink);
  const restored = Buffer.from(dsink.toBytes());
  const expected = fs.readFileSync(OUT + '/std_src.txt');
  check('std gzip roundtrip', restored.equals(expected), 'got ' + restored.length + ' want ' + expected.length + ' out=' + d.outputSize);
}

// ---- 7. 解压标准 zip（fixed/dynamic Huffman）----
console.log('== decompress standard zip made by system ==');
{
  const data = fs.readFileSync(OUT + '/std.zip');
  const dsink = new ArraySink();
  const d = decompressZip(new Uint8Array(data), dsink);
  const restored = Buffer.from(dsink.toBytes());
  const expected = fs.readFileSync(OUT + '/std_src.txt');
  check('std zip roundtrip', restored.equals(expected), 'got ' + restored.length + ' want ' + expected.length);
}

console.log('ALL NODE ENGINE TESTS PASSED');
