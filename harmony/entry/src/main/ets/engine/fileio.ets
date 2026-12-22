// ---------------------------------------------------------------------------
// 鸿蒙文件 I/O 适配：把引擎的 ByteSource / ByteSink / RandomSink 接到 @ohos.file.fs。
// 只用 Core File Kit 的稳定 API（API 12+），fd 级流式读写，支持大文件。
// 注意：fs.readSync/writeSync 的 options.offset 是「文件内偏移」，故用 pos 追踪。
// ---------------------------------------------------------------------------

import { fileIo as fs } from '@kit.CoreFileKit';
import { ByteSource, ByteSink, RandomSink } from './types';

/** 基于文件描述符的顺序输入流。 */
export class FileSource implements ByteSource {
  private fd: number;
  private own: boolean;
  private pos: number = 0;
  constructor(fd: number, own: boolean = true) { this.fd = fd; this.own = own; }
  read(buf: Uint8Array, offset: number, length: number): number {
    if (length <= 0) return 0;
    const want = Math.min(length, buf.length - offset);
    const b = new ArrayBuffer(want);
    const n = fs.readSync(this.fd, b, { offset: this.pos, length: want });
    if (n > 0) {
      const view = new Uint8Array(b, 0, n);
      for (let i = 0; i < n; i++) buf[offset + i] = view[i];
      this.pos += n;
    }
    return n;
  }
  close(): void { if (this.own) { try { fs.closeSync(this.fd); } catch (e) { /* ignore */ } } }
}

/** 基于文件描述符的顺序输出流。 */
export class FileSink implements ByteSink {
  protected fd: number;
  protected pos: number = 0;
  constructor(fd: number) { this.fd = fd; }
  write(buf: Uint8Array, offset: number, length: number): void {
    if (length <= 0) return;
    const b = new ArrayBuffer(length);
    const view = new Uint8Array(b);
    for (let i = 0; i < length; i++) view[i] = buf[offset + i];
    let written = 0;
    while (written < length) {
      const n = fs.writeSync(this.fd, b.slice(written), { offset: this.pos + written, length: length - written });
      if (n <= 0) break;
      written += n;
    }
    this.pos += written;
  }
  flush(): void { /* fd 写入即落盘 */ }
  close(): void { try { fs.closeSync(this.fd); } catch (e) { /* ignore */ } }
}

/** 可回读的输出流（接口完整性）。 */
export class FileRandomSink extends FileSink implements RandomSink {
  seek(pos: number): void { this.pos = pos; fs.lseek(this.fd, pos, fs.SeekMode.SEEK_SET); }
  position(): number { return this.pos; }
  readAt(buf: Uint8Array, offset: number, length: number, pos: number): number {
    const b = new ArrayBuffer(length);
    const n = fs.readSync(this.fd, b, { offset: pos, length: length });
    if (n > 0) {
      const view = new Uint8Array(b, 0, n);
      for (let i = 0; i < n; i++) buf[offset + i] = view[i];
    }
    return n;
  }
  truncate(size: number): void { fs.truncateSync(this.fd, size); }
}

/** 读整个文件到内存（解压用：归档先落盘再整体读入，便于随机访问解析）。 */
export function readAllBytes(path: string): Uint8Array {
  const file = fs.openSync(path, fs.OpenMode.READ_ONLY);
  try {
    const stat = fs.statSync(file.fd);
    const out = new Uint8Array(stat.size);
    const CHUNK = 1 << 20;
    let pos = 0;
    while (pos < out.length) {
      const want = Math.min(CHUNK, out.length - pos);
      const b = new ArrayBuffer(want);
      const n = fs.readSync(file.fd, b, { offset: pos, length: want });
      if (n <= 0) break;
      const view = new Uint8Array(b, 0, n);
      for (let i = 0; i < n; i++) out[pos + i] = view[i];
      pos += n;
    }
    return out;
  } finally {
    fs.closeSync(file.fd);
  }
}

/** 磁盘可用空间（字节）。 */
export function freeSpace(dir: string): number {
  try {
    const s = fs.statfs(dir);
    return s.freeBytes;
  } catch (e) {
    return 0;
  }
}

/** 确保目录存在。 */
export function ensureDir(dir: string): void {
  try { fs.accessSync(dir); } catch (e) { fs.mkdirSync(dir, true); }
}

/** 生成唯一输出路径（避免覆盖）。 */
export function uniquePath(dir: string, name: string): string {
  const dot = name.lastIndexOf('.');
  const stem = dot > 0 ? name.substring(0, dot) : name;
  const ext = dot > 0 ? name.substring(dot) : '';
  let p = dir + '/' + name;
  let i = 2;
  while (true) {
    let exists = true;
    try { fs.accessSync(p); } catch (e) { exists = false; }
    if (!exists) return p;
    p = dir + '/' + stem + ' (' + i + ')' + ext;
    i++;
  }
}

/** 打开只读 fd（供 FileSource 使用）。 */
export function openRead(path: string): number {
  return fs.openSync(path, fs.OpenMode.READ_ONLY).fd;
}

/** 打开创建/截断 fd（供 FileSink 使用）。 */
export function openWrite(path: string): number {
  const slash = path.lastIndexOf('/');
  if (slash > 0) ensureDir(path.substring(0, slash));
  return fs.openSync(path, fs.OpenMode.READ_WRITE | fs.OpenMode.CREATE | fs.OpenMode.TRUNCATE).fd;
}
