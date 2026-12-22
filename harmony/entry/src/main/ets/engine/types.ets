// ---------------------------------------------------------------------------
// 引擎抽象接口：核心算法只依赖这两个接口，因此可在 Node.js 里用内存实现交叉验证。
// 鸿蒙层用 @ohos.file.fs 实现文件版 Source / Sink。
// ---------------------------------------------------------------------------

/** 顺序字节输入流。read 返回实际读取的字节数，0 表示到达末尾。 */
export interface ByteSource {
  read(buf: Uint8Array, offset: number, length: number): number;
  close(): void;
}

/** 顺序字节输出流。 */
export interface ByteSink {
  write(buf: Uint8Array, offset: number, length: number): void;
  flush(): void;
  close(): void;
}

/** 可回读的输出流（ZIP 前缀搬移需要 seek + 读回）。 */
export interface RandomSink extends ByteSink {
  seek(pos: number): void;
  readAt(buf: Uint8Array, offset: number, length: number, pos: number): number;
  position(): number;
  truncate(size: number): void;
}

/** 进度回调：done / total 均为字节数。 */
export type ProgressCallback = (done: number, total: number) => void;

/** 压缩结果。 */
export interface CompressResult {
  outputSize: number;
  members: number;
  padBytes: number;
  sourceSize: number;
  sha256: string;
  format: string;
}

/** 解压结果。 */
export interface DecompressResult {
  outputSize: number;
  format: string;
  innerName: string;
  sha256: string;
  preview: string;
}

/** 单条历史记录。 */
export interface JobRecord {
  id: string;
  kind: string;
  format: string;
  sourceName: string;
  sourceSize: number;
  outputName: string;
  outputSize: number;
  ratio: number;
  infinite: boolean;
  detail: string;
  verified: boolean;
  sha256: string;
  time: string;
  savedPath: string;
}
