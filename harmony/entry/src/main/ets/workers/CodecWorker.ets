// ---------------------------------------------------------------------------
// BloatCodec 后台工作线程：所有重活（文件复制、压缩、解压、校验）都在这里做，
// 避免阻塞 UI 主线程触发 THREAD_BLOCK 卡顿杀进程。
// 主线程通过 postMessage 下发任务，本线程用 workerPort.postMessage 回传进度/结果。
// ---------------------------------------------------------------------------
import { worker, MessageEvents, ThreadWorkerGlobalScope } from '@kit.ArkTS';
import { fileIo as fs } from '@kit.CoreFileKit';
import { CompressResult, DecompressResult } from '../engine/types';
import { compressGz, compressZip, decompressGz, decompressZip, detectFormat } from '../engine/engine';
import { FileSource, FileSink, openRead, openWrite, readAllBytes, uniquePath } from '../engine/fileio';

const port: ThreadWorkerGlobalScope = worker.workerPort;

interface Reply {
  type: string;
  id?: string;
  path?: string;
  size?: number;
  result?: Object;
  savedPath?: string;
  done?: number;
  total?: number;
  message?: string;
}

interface TaskMsg {
  type: string;
  id: string;
  uri?: string;
  name?: string;
  cacheDir?: string;
  filesDir?: string;
  srcPath?: string;
  format?: string;
  target?: number;
  srcSize?: number;
  archivePath?: string;
  archiveName?: string;
  fileName?: string;
  destUri?: string;
}

/** 把 picker uri 复制到沙箱（在 worker 线程做，卡住也不影响 UI）。 */
function copyToSandbox(cacheDir: string, uri: string, name: string): string {
  const tmpDir = cacheDir + '/incoming';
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

/** 把沙箱文件写到用户选择的目标 uri（保存用，同样放后台）。 */
function saveToUri(srcPath: string, destUri: string): void {
  const dstFd = fs.openSync(destUri, fs.OpenMode.WRITE_ONLY | fs.OpenMode.TRUNC).fd;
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
}

function outputDir(filesDir: string): string {
  const dir = filesDir + '/output';
  try { fs.accessSync(dir); } catch (e) { fs.mkdirSync(dir, true); }
  return dir;
}

port.onmessage = (ev: MessageEvents) => {
  const msg = ev.data as TaskMsg;
  const id = msg.id;
  try {
    switch (msg.type) {
      case 'copy': {
        const dest = copyToSandbox(msg.cacheDir!, msg.uri!, msg.name!);
        let size = 0;
        try { size = fs.statSync(dest).size; } catch (e) { size = 0; }
        const r: Reply = { type: 'copy-done', id: id, path: dest, size: size };
        port.postMessage(r);
        break;
      }
      case 'compress': {
        const dir = outputDir(msg.filesDir!);
        const outName = msg.name! + (msg.format === 'gz' ? '.gz' : '.zip');
        const outPath = uniquePath(dir, outName);
        const sink = new FileSink(openWrite(outPath));
        let result: CompressResult;
        try {
          if (msg.format === 'gz') {
            result = compressGz(new FileSource(openRead(msg.srcPath!)), msg.target!, sink,
              (done: number, total: number) => {
                const pr: Reply = { type: 'progress', id: id, done: done, total: total };
                port.postMessage(pr);
              });
          } else {
            result = compressZip(() => new FileSource(openRead(msg.srcPath!)), msg.srcSize!,
              msg.target!, msg.name!, sink, (done: number, total: number) => {
                const pr: Reply = { type: 'progress', id: id, done: done, total: total };
                port.postMessage(pr);
              });
          }
        } finally {
          sink.close();
        }
        const r: Reply = { type: 'compress-done', id: id, result: result, savedPath: outPath };
        port.postMessage(r);
        break;
      }
      case 'decompress': {
        const data = readAllBytes(msg.archivePath!);
        const fmt = detectFormat(data);
        if (fmt === 'unknown') throw new Error('不是有效的 gzip / zip 文件');
        const dir = outputDir(msg.filesDir!);
        let base = msg.archiveName!;
        for (const ext of ['.gz', '.zip']) {
          if (base.toLowerCase().endsWith(ext)) base = base.substring(0, base.length - ext.length);
        }
        const outPath = uniquePath(dir, base + '.restored');
        const sink = new FileSink(openWrite(outPath));
        let result: DecompressResult;
        try {
          result = fmt === 'gz' ? decompressGz(data, sink) : decompressZip(data, sink);
        } finally {
          sink.close();
        }
        const r: Reply = { type: 'decompress-done', id: id, result: result, savedPath: outPath };
        port.postMessage(r);
        break;
      }
      case 'save': {
        saveToUri(msg.srcPath!, msg.destUri!);
        const r: Reply = { type: 'save-done', id: id };
        port.postMessage(r);
        break;
      }
      default:
        const r: Reply = { type: 'error', id: id, message: '未知任务类型 ' + msg.type };
        port.postMessage(r);
    }
  } catch (e) {
    const r: Reply = { type: 'error', id: id, message: '' + e };
    port.postMessage(r);
  }
};
