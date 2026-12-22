// ---------------------------------------------------------------------------
// 应用模型：格式化工具、任务历史、压缩/解压编排（连接引擎与文件 I/O）。
// ---------------------------------------------------------------------------

import { fileIo as fs } from '@kit.CoreFileKit';
import { common } from '@kit.AbilityKit';
import { picker } from '@kit.CoreFileKit';
import { JobRecord, CompressResult, DecompressResult } from '../engine/types';
import { compressGz, compressZip, decompressGz, decompressZip, detectFormat } from '../engine/engine';
import { utf8Decode } from '../engine/crypto';
import { FileSource, FileSink, openRead, openWrite, readAllBytes, uniquePath, freeSpace } from '../engine/fileio';

export const APP_VERSION: string = '1.0.0';
export const ALGO_VERSION: string = 'BC-1';
export const DISK_RESERVE: number = 256 * 1024 * 1024;

export interface PickedFile { uri: string; name: string; }

export { freeSpace } from '../engine/fileio';

export function fmtBytes(n: number): string {
  if (!Number.isFinite(n)) return '∞';
  if (n < 1024) return Math.round(n) + ' B';
  const units = ['KiB', 'MiB', 'GiB', 'TiB'];
  let v = n / 1024;
  let i = 0;
  while (v >= 1024 && i < units.length - 1) { v /= 1024; i++; }
  return v.toFixed(2) + ' ' + units[i];
}

export function fmtRatio(r: number): string {
  if (!Number.isFinite(r)) return '∞';
  if (r >= 1e6) return r.toExponential(2).replace('e+', 'e');
  if (r >= 1000) {
    const s = '' + Math.round(r);
    let out = '';
    for (let i = 0; i < s.length; i++) {
      if (i > 0 && (s.length - i) % 3 === 0) out += ',';
      out += s.charAt(i);
    }
    return out;
  }
  return r.toFixed(1);
}

export function nowTime(): string {
  const d = new Date();
  const p = (x: number): string => x < 10 ? '0' + x : '' + x;
  return p(d.getHours()) + ':' + p(d.getMinutes()) + ':' + p(d.getSeconds());
}

/** 任务历史（内存） */
export class JobStore {
  private jobs: JobRecord[] = [];
  add(j: JobRecord): void { this.jobs.unshift(j); if (this.jobs.length > 40) this.jobs.pop(); }
  list(): JobRecord[] { return this.jobs.slice(); }
  clear(): void { this.jobs = []; }
}

/** 输出目录：应用沙箱 filesDir/output */
export function outputDir(ctx: common.UIAbilityContext): string {
  const dir = ctx.filesDir + '/output';
  try { fs.accessSync(dir); } catch (e) { fs.mkdirSync(dir, true); }
  return dir;
}

/** 选择输入文件（DocumentViewPicker），返回 uri 与显示名。 */
export async function pickFile(ctx: common.UIAbilityContext): Promise<PickedFile | null> {
  const options = new picker.DocumentSelectOptions();
  options.maxSelectNumber = 1;
  options.fileSuffixFilters = ['*'];
  const dp = new picker.DocumentViewPicker(ctx);
  const uris = await dp.select(options);
  if (uris.length === 0) return null;
  const uri = uris[0];
  let name = 'file.bin';
  try {
    fs.statSync(uri);
    const parts = uri.split('/');
    name = decodeURIComponent(parts[parts.length - 1].split('?')[0]);
  } catch (e) { /* 保留默认名 */ }
  const pf: PickedFile = { uri: uri, name: name };
  return pf;
}

/** 把 uri 复制到沙箱临时文件，返回沙箱路径（避免直接读 uri 的权限/随机访问问题）。 */
export function copyToSandbox(ctx: common.UIAbilityContext, uri: string, name: string): string {
  const tmpDir = ctx.cacheDir + '/incoming';
  try { fs.accessSync(tmpDir); } catch (e) { fs.mkdirSync(tmpDir, true); }
  const dest = uniquePath(tmpDir, name);
  const srcFd = fs.openSync(uri, fs.OpenMode.READ_ONLY).fd;
  const dstFd = fs.openSync(dest, fs.OpenMode.READ_WRITE | fs.OpenMode.CREATE | fs.OpenMode.TRUNC).fd;
  try {
    const buf = new ArrayBuffer(1 << 20);
    while (true) {
      const n = fs.readSync(srcFd, buf, { length: 1 << 20 });
      if (n <= 0) break;
      fs.writeSync(dstFd, buf.slice(0, n), { length: n });
    }
  } finally {
    fs.closeSync(srcFd);
    fs.closeSync(dstFd);
  }
  return dest;
}

/** 执行压缩。onProgress(done,total) 回调。 */
export function doCompress(
  ctx: common.UIAbilityContext,
  srcPath: string,
  srcName: string,
  format: 'gz' | 'zip',
  target: number,
  onProgress: (done: number, total: number) => void
): CompressResult {
  const dir = outputDir(ctx);
  const outName = srcName + (format === 'gz' ? '.gz' : '.zip');
  const outPath = uniquePath(dir, outName);
  const outFd = openWrite(outPath);
  const sink = new FileSink(outFd);
  let result: CompressResult;
  try {
    if (format === 'gz') {
      result = compressGz(new FileSource(openRead(srcPath)), target, sink, onProgress);
    } else {
      // zip 需要两遍读源：每次重新打开新的 FileSource
      const size = fs.statSync(srcPath).size;
      result = compressZip(() => new FileSource(openRead(srcPath)), size, target, srcName, sink, onProgress);
    }
  } catch (e) {
    sink.close();
    try { fs.unlinkSync(outPath); } catch (e2) { /* ignore */ }
    throw new Error('' + e);
  }
  sink.close();
  return result;
}

/** 执行解压验证。 */
export function doDecompress(
  ctx: common.UIAbilityContext,
  archivePath: string,
  archiveName: string
): DecompressResult {
  const data = readAllBytes(archivePath);
  const fmt = detectFormat(data);
  if (fmt === 'unknown') throw new Error('不是有效的 gzip / zip 文件');
  const dir = outputDir(ctx);
  let baseName = archiveName;
  for (const ext of ['.gz', '.zip']) {
    if (baseName.toLowerCase().endsWith(ext)) baseName = baseName.substring(0, baseName.length - ext.length);
  }
  const outPath = uniquePath(dir, baseName + '.restored');
  const outFd = openWrite(outPath);
  const sink = new FileSink(outFd);
  let result: DecompressResult;
  try {
    result = fmt === 'gz' ? decompressGz(data, sink) : decompressZip(data, sink);
  } catch (e) {
    sink.close();
    try { fs.unlinkSync(outPath); } catch (e2) { /* ignore */ }
    throw new Error('' + e);
  }
  sink.close();
  // 用解压结果重算 preview（引擎内的 preview 基于压缩数据，这里从还原文件读）
  const outData = readAllBytes(outPath);
  let preview = '';
  const head = outData.subarray(0, Math.min(256, outData.length));
  let printable = true;
  for (let i = 0; i < head.length; i++) {
    const b = head[i];
    if (b === 0) { printable = false; break; }
  }
  if (printable) {
    // 简易 UTF-8 可视字符判断
    let ok = true;
    for (let i = 0; i < head.length; i++) {
      const b = head[i];
      if (b >= 32 && b < 127) continue;
      if (b >= 0xc0) continue;
      if (b === 10 || b === 13 || b === 9) continue;
      ok = false; break;
    }
    if (ok) preview = utf8Decode(head, 0, head.length);
  }
  return {
    outputSize: result.outputSize,
    format: result.format,
    innerName: result.innerName || baseName,
    sha256: result.sha256,
    preview: preview
  };
}

/** 目标体积校验：只受磁盘剩余空间约束（2×源 + 目标 + 256MiB 预留）。 */
export function checkTarget(srcSize: number, target: number, ctx: common.UIAbilityContext): string | null {
  if (!(target > 0)) return '请输入大于 0 的目标体积或倍率';
  const free = freeSpace(outputDir(ctx));
  const need = srcSize * 2 + target + DISK_RESERVE;
  if (need > free) {
    return '磁盘剩余空间不足：需要约 ' + fmtBytes(need) + '，当前可用 ' + fmtBytes(free);
  }
  return null;
}

/** 保存输出到用户选定位置（DocumentViewPicker.save），返回是否成功。 */
export async function saveAs(ctx: common.UIAbilityContext, srcPath: string, fileName: string): Promise<boolean> {
  const options = new picker.DocumentSaveOptions();
  options.newFileNames = [fileName];
  const dp = new picker.DocumentViewPicker(ctx);
  const uris = await dp.save(options);
  if (uris.length === 0) return false;
  const dstFd = fs.openSync(uris[0], fs.OpenMode.WRITE_ONLY | fs.OpenMode.TRUNC).fd;
  const srcFd = fs.openSync(srcPath, fs.OpenMode.READ_ONLY).fd;
  try {
    const buf = new ArrayBuffer(1 << 20);
    while (true) {
      const n = fs.readSync(srcFd, buf, { length: 1 << 20 });
      if (n <= 0) break;
      fs.writeSync(dstFd, buf.slice(0, n), { length: n });
    }
  } finally {
    fs.closeSync(srcFd);
    fs.closeSync(dstFd);
  }
  return true;
}
