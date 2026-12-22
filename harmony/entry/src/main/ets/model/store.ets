// ---------------------------------------------------------------------------
// 应用模型：格式化工具、任务历史、Worker 消息编排。
// 所有重活（复制/压缩/解压/保存）都在 CodecWorker 线程执行，UI 线程只发消息。
// ---------------------------------------------------------------------------

import { common } from '@kit.AbilityKit';
import { fileIo as fs } from '@kit.CoreFileKit';
import { picker } from '@kit.CoreFileKit';
import { worker, MessageEvents, ErrorEvent } from '@kit.ArkTS';
import { hilog } from '@kit.PerformanceAnalysisKit';
import { JobRecord, CompressResult, DecompressResult } from '../engine/types';
import { freeSpace, uniquePath } from '../engine/fileio';

export const APP_VERSION: string = '1.0.0';
export const ALGO_VERSION: string = 'BC-1';
export const DISK_RESERVE: number = 256 * 1024 * 1024;

export interface PickedFile { uri: string; name: string; }
export interface CopyResult { path: string; size: number; }
export interface CompressDone { result: CompressResult; savedPath: string; }
export interface DecompressDone { result: DecompressResult; savedPath: string; }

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

export function outputDir(ctx: common.UIAbilityContext): string {
  const dir = ctx.filesDir + '/output';
  try { fs.accessSync(dir); } catch (e) { fs.mkdirSync(dir, true); }
  return dir;
}

/** 选择输入文件（DocumentViewPicker）——必须在 UI 主线程调用。 */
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
    const parts = uri.split('/');
    name = decodeURIComponent(parts[parts.length - 1].split('?')[0]);
  } catch (e) { /* 保留默认名 */ }
  if (name.length === 0) name = 'file.bin';
  const pf: PickedFile = { uri: uri, name: name };
  return pf;
}

/** 目标体积校验：只受磁盘剩余空间约束。 */
export function checkTarget(srcSize: number, target: number, ctx: common.UIAbilityContext): string | null {
  if (!(target > 0)) return '请输入大于 0 的目标体积或倍率';
  const free = freeSpace(outputDir(ctx));
  const need = srcSize * 2 + target + DISK_RESERVE;
  if (need > free) {
    return '磁盘剩余空间不足：需要约 ' + fmtBytes(need) + '，当前可用 ' + fmtBytes(free);
  }
  return null;
}


/** 主线程异步复制 picker uri 到沙箱（系统后台完成，不阻塞 UI）。 */
export async function copyToSandboxAsync(cacheDir: string, uri: string, name: string): Promise<CopyResult> {
  const tmpDir = cacheDir + '/incoming';
  try { fs.accessSync(tmpDir); } catch (e) { fs.mkdirSync(tmpDir, true); }
  // 清洗文件名：只保留安全字符，避免超长/特殊字符导致路径异常
  let safe = name.replace(/[\\/:*?"<>|%]/g, '_');
  if (safe.length > 120) safe = safe.substring(0, 120);
  const dest = uniquePath(tmpDir, safe);
  hilog.info(0xBC1, 'BloatCodec', 'copyToSandboxAsync: dest=%{public}s', dest);
  await fs.copyFile(uri, dest);
  let size = 0;
  try { size = fs.statSync(dest).size; } catch (e) { size = 0; }
  hilog.info(0xBC1, 'BloatCodec', 'copyToSandboxAsync done: size=%{public}d', size);
  return { path: dest, size: size };
}

/** 主线程异步保存沙箱文件到用户 uri。 */
export async function saveToUriAsync(srcPath: string, destUri: string): Promise<void> {
  await fs.copyFile(srcPath, destUri);
}

// ---------------------------- Worker 编排 ----------------------------------

interface WMsg {
  type: string;
  id?: string;
  cacheDir?: string;
  uri?: string;
  name?: string;
  srcPath?: string;
  format?: string;
  target?: number;
  srcSize?: number;
  archivePath?: string;
  archiveName?: string;
  destUri?: string;
  filesDir?: string;
  done?: number;
  total?: number;
  result?: Object;
  savedPath?: string;
  path?: string;
  size?: number;
  message?: string;
}

interface Pending {
  resolve: (v: Object) => void;
  reject: (e: Error) => void;
  onProgress?: (done: number, total: number) => void;
}

/** 后台任务管理器：一个 ThreadWorker + 请求 id 复用，Promise 化消息。 */
export class CodecWorker {
  private wk: worker.ThreadWorker;
  private seq: number = 0;
  private pending: Map<string, Pending> = new Map();

  constructor() {
    hilog.info(0xBC1, 'BloatCodec', 'CodecWorker: creating worker');
    this.wk = new worker.ThreadWorker('entry/ets/workers/CodecWorker.ets');
    hilog.info(0xBC1, 'BloatCodec', 'CodecWorker: worker created');
    this.wk.onmessage = (ev: MessageEvents) => {
      const d = ev.data as WMsg;
      const id = '' + d.id;
      const type = '' + d.type;
      const p = this.pending.get(id);
      if (!p) return;
      if (type === 'progress') {
        if (p.onProgress) p.onProgress(d.done as number, d.total as number);
        return;
      }
      this.pending.delete(id);
      if (type === 'error') {
        p.reject(new Error('' + d.message));
      } else {
        p.resolve(d);
      }
    };
    this.wk.onerror = (e: ErrorEvent) => {
      hilog.error(0xBC1, 'BloatCodec', 'CodecWorker onerror');
      this.pending.forEach((p) => p.reject(new Error('worker error')));
      this.pending.clear();
    };
  }

  private call(msg: WMsg, onProgress?: (done: number, total: number) => void): Promise<Object> {
    const id = '' + (++this.seq);
    msg.id = id;
    return new Promise<Object>((resolve, reject) => {
      this.pending.set(id, { resolve: resolve, reject: reject, onProgress: onProgress });
      hilog.info(0xBC1, 'BloatCodec', 'postMessage type=%{public}s id=%{public}s', msg.type, id);
      this.wk.postMessage(msg);
    });
  }

  async copy(cacheDir: string, uri: string, name: string): Promise<CopyResult> {
    const m: WMsg = { type: 'copy', cacheDir: cacheDir, uri: uri, name: name };
    const d = await this.call(m) as WMsg;
    return { path: '' + d.path, size: d.size as number };
  }

  async compress(filesDir: string, srcPath: string, srcName: string, format: string,
                 target: number, srcSize: number,
                 onProgress: (done: number, total: number) => void): Promise<CompressDone> {
    const m: WMsg = {
      type: 'compress', filesDir: filesDir, srcPath: srcPath, name: srcName,
      format: format, target: target, srcSize: srcSize
    };
    const d = await this.call(m, onProgress) as WMsg;
    return { result: d.result as CompressResult, savedPath: '' + d.savedPath };
  }

  async decompress(filesDir: string, archivePath: string, archiveName: string): Promise<DecompressDone> {
    const m: WMsg = {
      type: 'decompress', filesDir: filesDir, archivePath: archivePath, archiveName: archiveName
    };
    const d = await this.call(m) as WMsg;
    return { result: d.result as DecompressResult, savedPath: '' + d.savedPath };
  }

  async save(srcPath: string, destUri: string): Promise<void> {
    const m: WMsg = { type: 'save', srcPath: srcPath, destUri: destUri };
    await this.call(m);
  }

  terminate(): void {
    try { this.wk.terminate(); } catch (e) { /* ignore */ }
  }
}
