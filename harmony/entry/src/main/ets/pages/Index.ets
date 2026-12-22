// BloatCodec 鸿蒙版主界面（ArkUI 声明式）
// 完整对齐桌面版：文件选择、体积/倍率自选无上限、GZ/ZIP、预设、预估、进度、
// 结果卡片、解压验证、历史记录、磁盘空间提示。
import { common } from '@kit.AbilityKit';
import { fileIo as fs } from '@kit.CoreFileKit';
import { promptAction } from '@kit.ArkUI';
import { picker } from '@kit.CoreFileKit';
import {
  APP_VERSION, ALGO_VERSION, DISK_RESERVE, fmtBytes, fmtRatio, nowTime,
  JobStore, pickFile, checkTarget, outputDir, freeSpace, CodecWorker, copyToSandboxAsync, saveToUriAsync
} from '../model/store';
import { JobRecord, CompressResult, DecompressResult } from '../engine/types';

const ACCENT: string = '#5B5BD6';
const OK: string = '#2E9E5B';
const WARN: string = '#D4862B';

@Entry
@Component
struct Index {
  @State private selectedName: string = '';
  @State private selectedPath: string = '';
  @State private selectedSize: number = 0;
  @State private hasFile: boolean = false;
  @State private format: string = 'gz';
  @State private mode: string = 'size';
  @State private targetValue: string = '8';
  @State private unit: string = 'MB';
  @State private ratioValue: string = '1000';
  @State private freeDisk: number = 0;
  @State private busy: boolean = false;
  @State private progressDone: number = 0;
  @State private progressTotal: number = 1;
  @State private busyLabel: string = '';
  @State private estimate: string = '';
  @State private estimateWarn: boolean = false;
  @State private resultVisible: boolean = false;
  @State private resultTitle: string = '';
  @State private resultRatio: string = '';
  @State private resultDetail: string = '';
  @State private resultVerified: boolean = false;
  @State private resultSavedPath: string = '';
  private lastResult: CompressResult | null = null;
  @State private jobs: JobRecord[] = [];
  @State private tab: number = 0;
  @State private decName: string = '';
  @State private decPath: string = '';
  @State private decResultVisible: boolean = false;
  @State private decDetail: string = '';
  @State private decPreview: string = '';
  @State private decSavedPath: string = '';

  private ctx: common.UIAbilityContext = getContext(this) as common.UIAbilityContext;
  private store: JobStore = new JobStore();
  private codec: CodecWorker = new CodecWorker();
  private units: string[] = ['KB', 'MB', 'GB'];

  private errText(e: Object): string {
    return '' + e;
  }

  aboutToAppear(): void {
    this.freeDisk = freeSpace(outputDir(this.ctx));
    this.refreshEstimate();
  }

  aboutToDisappear(): void {
    this.codec.terminate();
  }

  // ---------------- 计算目标体积 ----------------
  private targetBytes(): number {
    if (this.mode === 'size') {
      const v = Number.parseFloat(this.targetValue);
      if (!Number.isFinite(v) || v <= 0) return 0;
      const mult = this.unit === 'KB' ? 1024 : (this.unit === 'GB' ? 1024 * 1024 * 1024 : 1024 * 1024);
      return Math.round(v * mult);
    } else {
      const r = Number.parseFloat(this.ratioValue);
      if (!Number.isFinite(r) || r <= 0) return 0;
      return Math.round(this.selectedSize * r);
    }
  }

  private diskLimit(): number {
    if (this.freeDisk <= 0) return Infinity;
    return Math.max(0, this.freeDisk - DISK_RESERVE - this.selectedSize * 2);
  }

  private refreshEstimate(): void {
    const target = this.targetBytes();
    const limit = this.diskLimit();
    if (this.mode === 'size' && !(target > 0)) {
      this.estimate = '请输入大于 0 的目标体积';
      this.estimateWarn = true;
      return;
    }
    if (this.mode === 'ratio' && !this.hasFile) {
      this.estimate = '选择文件后显示预计输出体积（目标倍率 ' + fmtRatio(Number.parseFloat(this.ratioValue) || 0) + '×）';
      this.estimateWarn = false;
      return;
    }
    if (this.mode === 'size' && this.hasFile && this.selectedSize === 0) {
      this.estimate = '预计输出约 ' + fmtBytes(target) + ' · 膨胀 ∞×（源文件 0 B）';
      this.estimateWarn = false;
      return;
    }
    if (target <= 0) {
      this.estimate = '请输入大于 0 的膨胀倍率';
      this.estimateWarn = true;
      return;
    }
    if (target > limit) {
      this.estimate = '目标 ' + fmtBytes(target) + ' 超过磁盘可用上限 ' + fmtBytes(limit) +
        '（可用 ' + fmtBytes(this.freeDisk) + '，需预留 2×源文件 + 256 MiB）';
      this.estimateWarn = true;
      return;
    }
    if (!this.hasFile) {
      this.estimate = '预计输出约 ' + fmtBytes(target) + ' · 选择文件后计算膨胀倍率';
      this.estimateWarn = false;
      return;
    }
    const ratio = target / Math.max(1, this.selectedSize);
    this.estimate = '预计输出约 ' + fmtBytes(target) + ' · 膨胀约 ' + fmtRatio(ratio) + '×';
    this.estimateWarn = false;
  }

  private canCompress(): boolean {
    const target = this.targetBytes();
    return this.hasFile && !this.busy && target > 0 && target <= this.diskLimit();
  }

  // ---------------- 文件选择 ----------------
  private async chooseFile(): Promise<void> {
    if (this.busy) return;
    try {
      const picked = await pickFile(this.ctx);
      if (!picked) return;
      const copied = await copyToSandboxAsync(this.ctx.cacheDir, picked.uri, picked.name);
      const sandboxPath = copied.path;
      const size = copied.size;
      if (size > this.diskLimit()) {
        promptAction.showToast({ message: '文件太大，当前磁盘空间最多支持约 ' + fmtBytes(this.diskLimit()), duration: 2500 });
        return;
      }
      this.selectedName = picked.name;
      this.selectedPath = sandboxPath;
      this.selectedSize = size;
      this.hasFile = true;
      this.resultVisible = false;
      this.refreshEstimate();
    } catch (e) {
      promptAction.showToast({ message: '选择文件失败：' + this.errText(e), duration: 2500 });
    }
  }

  private clearFile(): void {
    this.selectedName = '';
    this.selectedPath = '';
    this.selectedSize = 0;
    this.hasFile = false;
    this.resultVisible = false;
    this.refreshEstimate();
  }

  // ---------------- 压缩 ----------------
  private async compress(): Promise<void> {
    if (!this.canCompress()) return;
    const target = this.targetBytes();
    const err = checkTarget(this.selectedSize, target, this.ctx);
    if (err) { promptAction.showToast({ message: err, duration: 3000 }); return; }
    this.busy = true;
    this.progressDone = 0;
    this.progressTotal = target;
    this.busyLabel = '正在膨胀压缩…';
    this.resultVisible = false;
    try {
      // 在 UI 线程同步执行（ArkTS 单线程），让出一次以刷新进度
      await new Promise<void>((resolve) => setTimeout(() => resolve(), 30));
      const done = await this.codec.compress(this.ctx.filesDir, this.selectedPath, this.selectedName,
        this.format, target, this.selectedSize, (done: number, total: number) => {
          this.progressDone = done;
          this.progressTotal = total > 0 ? total : 1;
        });
      const result = done.result;
      this.lastResult = result;
      const ratio = this.selectedSize === 0 ? Infinity : result.outputSize / this.selectedSize;
      this.resultTitle = this.selectedName + (this.format === 'gz' ? '.gz' : '.zip');
      this.resultRatio = this.selectedSize === 0 ? '∞' : fmtRatio(ratio) + '×';
      this.resultDetail = this.format === 'gz'
        ? ('gzip · 1 个数据成员 + ' + fmtRatio(result.members) + ' 个空成员')
        : ('zip · 前缀膨胀区 ' + fmtBytes(result.padBytes));
      this.resultVerified = true;
      this.resultSavedPath = done.savedPath;
      const record: JobRecord = {
        id: '' + Date.now(), kind: 'compress', format: this.format,
        sourceName: this.selectedName, sourceSize: this.selectedSize,
        outputName: this.resultTitle, outputSize: result.outputSize,
        ratio: ratio, infinite: this.selectedSize === 0,
        detail: this.resultDetail, verified: true, sha256: result.sha256,
        time: nowTime(), savedPath: this.resultSavedPath
      };
      this.store.add(record);
      this.jobs = this.store.list();
      this.resultVisible = true;
      this.freeDisk = freeSpace(outputDir(this.ctx));
      this.refreshEstimate();
      promptAction.showToast({ message: '压缩完成：' + fmtBytes(result.outputSize), duration: 2000 });
    } catch (e) {
      promptAction.showToast({ message: '压缩失败：' + this.errText(e), duration: 3500 });
    } finally {
      this.busy = false;
    }
  }

  // ---------------- 解压 ----------------
  private async chooseDec(): Promise<void> {
    if (this.busy) return;
    try {
      const picked = await pickFile(this.ctx);
      if (!picked) return;
      const copied = await copyToSandboxAsync(this.ctx.cacheDir, picked.uri, picked.name);
      this.decPath = copied.path;
      this.decName = picked.name;
      this.decResultVisible = false;
      this.busy = true;
      this.busyLabel = '正在解压验证…';
      const done = await this.codec.decompress(this.ctx.filesDir, this.decPath, picked.name);
      const result = done.result;
      let preview = result.preview;
      if (preview.length === 0) preview = '（二进制文件，无文本预览）';
      this.decDetail = result.format + ' · 还原 ' + fmtBytes(result.outputSize) +
        ' · 内部文件 ' + result.innerName + ' · SHA-256 校验通过';
      this.decPreview = preview;
      this.decSavedPath = done.savedPath;
      this.decResultVisible = true;
      promptAction.showToast({ message: '解压验证通过', duration: 2000 });
    } catch (e) {
      promptAction.showToast({ message: '解压失败：' + this.errText(e), duration: 3500 });
    } finally {
      this.busy = false;
    }
  }

  // ---------------- 保存 ----------------
  private async saveResult(srcPath: string, fileName: string): Promise<void> {
    const opt = new picker.DocumentSaveOptions();
    opt.newFileNames = [fileName];
    const dp = new picker.DocumentViewPicker(this.ctx);
    const uris = await dp.save(opt);
    if (uris.length === 0) return;
    await saveToUriAsync(srcPath, uris[0]);
    promptAction.showToast({ message: '已保存到选定位置', duration: 2000 });
  }

  private async saveCompressed(): Promise<void> {
    if (!this.resultVisible) return;
    try {
      await this.saveResult(this.resultSavedPath, this.resultTitle);
    } catch (e) {
      promptAction.showToast({ message: '保存失败：' + this.errText(e), duration: 2500 });
    }
  }

  private async saveDecompressed(): Promise<void> {
    if (!this.decResultVisible) return;
    const name = this.decName.replace(/\.(gz|zip)$/i, '') + '.restored';
    try {
      await this.saveResult(this.decSavedPath, name);
    } catch (e) {
      promptAction.showToast({ message: '保存失败：' + this.errText(e), duration: 2500 });
    }
  }

  // ---------------- 预设应用 ----------------
  private applySize(bytes: number): void {
    this.mode = 'size';
    if (bytes >= 1024 * 1024 * 1024) {
      this.unit = 'GB';
      this.targetValue = '' + (Math.round(bytes / (1024 * 1024 * 1024) * 100) / 100);
    } else {
      this.unit = 'MB';
      this.targetValue = '' + (Math.round(bytes / (1024 * 1024) * 1000) / 1000);
    }
    this.refreshEstimate();
  }

  // ---------------- UI ----------------
  build() {
    Column() {
      // 顶部
      Row() {
        Column() {
          Text('BloatCodec').fontSize(26).fontWeight(FontWeight.Bolder).fontColor('#1A1A2E')
          Text('越压越大的"压缩"算法 · 输出仍是标准 gzip / zip').fontSize(12).fontColor('#888899')
        }
        .alignItems(HorizontalAlign.Start)
        .layoutWeight(1)
        Column() {
          Text('v' + APP_VERSION).fontSize(12).fontColor(Color.White)
            .backgroundColor(ACCENT).borderRadius(10).padding({ left: 8, right: 8, top: 3, bottom: 3 })
          Text(ALGO_VERSION + ' · HarmonyOS').fontSize(10).fontColor('#888899').margin({ top: 4 })
        }
      }
      .width('100%').padding({ left: 18, right: 18, top: 18, bottom: 12 })

      Tabs({ barPosition: BarPosition.Start, index: this.tab }) {
        TabContent() { this.compressView() }.tabBar('膨胀压缩')
        TabContent() { this.decompressView() }.tabBar('解压验证')
        TabContent() { this.historyView() }.tabBar('历史记录')
      }
      .width('100%').layoutWeight(1)
      .barHeight(46)
      .onChange((i: number) => { this.tab = i; })

      // 底部磁盘提示
      Row() {
        Text('💾 磁盘可用 ' + fmtBytes(this.freeDisk) + ' · 体积/倍率无上限，仅受磁盘空间限制')
          .fontSize(11).fontColor('#666677')
      }
      .width('100%').padding({ left: 18, right: 18, top: 8, bottom: 14 })

      if (this.busy) {
        Column() {
          Progress({ value: Math.min(this.progressDone, this.progressTotal), total: this.progressTotal, type: ProgressType.Linear })
            .width('80%').color(ACCENT)
          Text(this.busyLabel + ' ' + fmtBytes(this.progressDone) + ' / ' + fmtBytes(this.progressTotal))
            .fontSize(12).fontColor('#444455').margin({ top: 8 })
        }
        .width('100%').height('100%').justifyContent(FlexAlign.Center)
        .backgroundColor('#EEEEF7AA')
      }
    }
    .width('100%').height('100%')
    .backgroundColor('#F7F7FB')
  }

  @Builder
  compressView() {
    Scroll() {
      Column() {
        // 文件选择
        Column() {
          if (!this.hasFile) {
            Row() {
              Text('＋').fontSize(34).fontColor(ACCENT)
              Text('点击选择文件').fontSize(15).fontColor('#333344').margin({ left: 12 })
            }
            .width('100%').height(76).justifyContent(FlexAlign.Center)
            .border({ width: 1.5, color: ACCENT, style: BorderStyle.Dashed }).borderRadius(12)
            .onClick(() => this.chooseFile())
          } else {
            Row() {
              Column() {
                Text(this.selectedName).fontSize(14).fontWeight(FontWeight.Medium).maxLines(1).textOverflow({ overflow: TextOverflow.Ellipsis })
                Text(fmtBytes(this.selectedSize)).fontSize(12).fontColor('#888899').margin({ top: 3 })
              }.layoutWeight(1).alignItems(HorizontalAlign.Start)
              Text('✕').fontSize(18).fontColor('#9999AA').padding(8).onClick(() => this.clearFile())
            }
            .width('100%').padding(12).backgroundColor('#FFFFFF').borderRadius(12)
            .border({ width: 1, color: '#E4E4EE' })
          }
          Text('不限文件大小（仅受磁盘剩余空间限制）· 空文件也可以')
            .fontSize(11).fontColor('#9999AA').margin({ top: 7 })
        }
        .width('100%').padding({ left: 18, right: 18, top: 10 })

        // 格式切换
        Row() {
          Text('输出格式').fontSize(13).fontColor('#555566').layoutWeight(1)
          Row() {
            Text('GZ').fontSize(12).fontColor(this.format === 'gz' ? Color.White : '#555566')
              .backgroundColor(this.format === 'gz' ? ACCENT : '#EDEDF5').borderRadius(8)
              .padding({ left: 14, right: 14, top: 6, bottom: 6 }).onClick(() => { this.format = 'gz'; })
            Text('ZIP').fontSize(12).fontColor(this.format === 'zip' ? Color.White : '#555566')
              .backgroundColor(this.format === 'zip' ? ACCENT : '#EDEDF5').borderRadius(8)
              .padding({ left: 14, right: 14, top: 6, bottom: 6 }).margin({ left: 6 })
              .onClick(() => { this.format = 'zip'; })
          }
        }
        .width('100%').padding({ left: 18, right: 18, top: 16 })

        // 模式切换
        Row() {
          Text('膨胀参数').fontSize(13).fontColor('#555566').layoutWeight(1)
          Row() {
            Text('按体积').fontSize(12).fontColor(this.mode === 'size' ? Color.White : '#555566')
              .backgroundColor(this.mode === 'size' ? ACCENT : '#EDEDF5').borderRadius(8)
              .padding({ left: 12, right: 12, top: 6, bottom: 6 }).onClick(() => { this.mode = 'size'; this.refreshEstimate(); })
            Text('按倍率').fontSize(12).fontColor(this.mode === 'ratio' ? Color.White : '#555566')
              .backgroundColor(this.mode === 'ratio' ? ACCENT : '#EDEDF5').borderRadius(8)
              .padding({ left: 12, right: 12, top: 6, bottom: 6 }).margin({ left: 6 })
              .onClick(() => { this.mode = 'ratio'; this.refreshEstimate(); })
          }
        }
        .width('100%').padding({ left: 18, right: 18, top: 14 })

        if (this.mode === 'size') {
          Row() {
            TextInput({ text: this.targetValue })
              .width('55%').height(42).fontSize(16)
              .type(InputType.Number)
              .onChange((v: string) => { this.targetValue = v; this.refreshEstimate(); })
            Row() {
              ForEach(this.units, (u: string) => {
                Text(u).fontSize(12).fontColor(this.unit === u ? Color.White : '#555566')
                  .backgroundColor(this.unit === u ? ACCENT : '#EDEDF5').borderRadius(7)
                  .padding({ left: 10, right: 10, top: 6, bottom: 6 })
                  .margin({ left: 4 })
                  .onClick(() => { this.unit = u; this.refreshEstimate(); })
              }, (u: string) => u)
            }.layoutWeight(1).justifyContent(FlexAlign.End)
          }
          .width('100%').padding({ left: 18, right: 18, top: 10 })

          Scroll() {
            Row() {
              ForEach([1, 8, 64, 256, 512, 1024, 2048, 4096, 8192], (mb: number) => {
                Text(mb >= 1024 ? (mb / 1024) + ' GB' : mb + ' MB')
                  .fontSize(11).fontColor('#555566').backgroundColor('#FFFFFF')
                  .border({ width: 1, color: '#DDDDE8' }).borderRadius(14)
                  .padding({ left: 10, right: 10, top: 5, bottom: 5 })
                  .margin({ right: 6 }).onClick(() => this.applySize(mb * 1024 * 1024))
              }, (mb: number) => '' + mb)
              if (Number.isFinite(this.diskLimit()) && this.diskLimit() >= 1024 * 1024) {
                Text('磁盘极限 ' + fmtBytes(this.diskLimit())).fontSize(11).fontColor(Color.White)
                  .backgroundColor(OK).borderRadius(14).padding({ left: 10, right: 10, top: 5, bottom: 5 })
                  .onClick(() => this.applySize(Math.floor(this.diskLimit())))
              }
            }
          }
          .width('100%').scrollable(ScrollDirection.Horizontal)
          .padding({ left: 18, right: 18, top: 10 })
        } else {
          Row() {
            TextInput({ text: this.ratioValue })
              .width('70%').height(42).fontSize(16).type(InputType.Number)
              .onChange((v: string) => { this.ratioValue = v; this.refreshEstimate(); })
            Text('×').fontSize(18).fontColor('#555566').margin({ left: 10 })
          }
          .width('100%').padding({ left: 18, right: 18, top: 10 })
          Scroll() {
            Row() {
              ForEach([100, 1000, 10000, 100000, 1000000], (r: number) => {
                Text(fmtRatio(r) + '×').fontSize(11).fontColor('#555566').backgroundColor('#FFFFFF')
                  .border({ width: 1, color: '#DDDDE8' }).borderRadius(14)
                  .padding({ left: 10, right: 10, top: 5, bottom: 5 }).margin({ right: 6 })
                  .onClick(() => { this.ratioValue = '' + r; this.refreshEstimate(); })
              }, (r: number) => '' + r)
            }
          }.width('100%').scrollable(ScrollDirection.Horizontal).padding({ left: 18, right: 18, top: 10 })
        }

        // 预估
        Row() {
          Text('ⓘ').fontSize(13).fontColor(this.estimateWarn ? WARN : '#5A7A9A')
          Text(this.estimate).fontSize(12).fontColor(this.estimateWarn ? WARN : '#5A6A7A')
            .margin({ left: 7 }).layoutWeight(1)
        }
        .width('calc(100% - 36vp)').margin({ left: 18, right: 18, top: 14 })
        .padding(11).backgroundColor(this.estimateWarn ? '#FFF4E6' : '#EAF2FB').borderRadius(10)

        // 开始按钮
        Button('开始膨胀压缩')
          .width('calc(100% - 36vp)').margin({ left: 18, right: 18, top: 16, bottom: 10 })
          .height(46).fontSize(16).fontWeight(FontWeight.Medium)
          .backgroundColor(this.canCompress() ? ACCENT : '#C5C5D6')
          .enabled(this.canCompress())
          .onClick(() => this.compress())

        // 结果卡片
        if (this.resultVisible) {
          Column() {
            Row() {
              Text('✓ 标准解码校验通过').fontSize(12).fontColor(OK)
              Text(this.resultRatio).fontSize(22).fontWeight(FontWeight.Bolder).fontColor(ACCENT)
            }.width('100%').justifyContent(FlexAlign.SpaceBetween)
            Text(this.resultTitle).fontSize(13).fontColor('#333344').margin({ top: 8 })
            Text(this.resultDetail).fontSize(11).fontColor('#888899').margin({ top: 4 })
            Row() {
              Button('保存到文件').fontSize(12).height(34).backgroundColor(ACCENT)
                .onClick(() => this.saveCompressed())
              Button('在输出目录查看').fontSize(12).height(34).backgroundColor('#EDEDF5').fontColor('#444455')
                .margin({ left: 8 }).onClick(() => {
                  promptAction.showToast({ message: this.resultSavedPath, duration: 4000 });
                })
            }.width('100%').margin({ top: 12 })
          }
          .width('calc(100% - 36vp)').margin({ left: 18, right: 18, top: 14, bottom: 16 })
          .padding(14).backgroundColor(Color.White).borderRadius(12).border({ width: 1, color: '#E4E4EE' })
        }
      }
      .width('100%')
    }
    .width('100%').height('100%')
  }

  @Builder
  decompressView() {
    Scroll() {
      Column() {
        Column() {
          Row() {
            Text('📦').fontSize(28)
            Text(this.decName ? this.decName : '点击选择 .gz / .zip 归档')
              .fontSize(14).fontColor('#333344').margin({ left: 10 }).layoutWeight(1)
          }
          .width('100%').height(70).justifyContent(FlexAlign.Center)
          .border({ width: 1.5, color: ACCENT, style: BorderStyle.Dashed }).borderRadius(12)
          .onClick(() => this.chooseDec())
          Text('用标准解码逻辑还原，并逐成员校验 CRC32 / SHA-256')
            .fontSize(11).fontColor('#9999AA').margin({ top: 7 })
        }
        .width('100%').padding({ left: 18, right: 18, top: 14 })

        if (this.decResultVisible) {
          Column() {
            Row() {
              Text('✓ 解压验证通过').fontSize(13).fontColor(OK).fontWeight(FontWeight.Medium)
            }
            Text(this.decDetail).fontSize(12).fontColor('#555566').margin({ top: 10 })
            if (this.decPreview.length > 0) {
              Text('预览：').fontSize(11).fontColor('#888899').margin({ top: 12 })
              Text(this.decPreview).fontSize(11).fontColor('#444455').maxLines(6)
                .textOverflow({ overflow: TextOverflow.Ellipsis }).margin({ top: 4 })
            }
            Row() {
              Button('保存到文件').fontSize(12).height(34).backgroundColor(ACCENT)
                .onClick(() => this.saveDecompressed())
            }.width('100%').margin({ top: 12 })
          }
          .width('calc(100% - 36vp)').margin({ left: 18, right: 18, top: 16 })
          .padding(14).backgroundColor(Color.White).borderRadius(12).border({ width: 1, color: '#E4E4EE' })
        }
      }.width('100%')
    }.width('100%').height('100%')
  }

  @Builder
  historyView() {
    Column() {
      Row() {
        Text('最近生成 ' + this.jobs.length + ' 条').fontSize(13).fontColor('#555566').layoutWeight(1)
        Button('清空').fontSize(12).height(30).backgroundColor('#EDEDF5').fontColor('#555566')
          .onClick(() => { this.store.clear(); this.jobs = []; })
      }.width('100%').padding({ left: 18, right: 18, top: 14 })

      if (this.jobs.length === 0) {
        Column() {
          Text('暂无记录').fontSize(14).fontColor('#9999AA')
        }.width('100%').layoutWeight(1).justifyContent(FlexAlign.Center)
      } else {
        List() {
          ForEach(this.jobs, (j: JobRecord) => {
            ListItem() {
              Row() {
                Column() {
                  Text(j.outputName).fontSize(13).fontColor('#222233').maxLines(1).textOverflow({ overflow: TextOverflow.Ellipsis })
                  Text(fmtBytes(j.outputSize) + ' · ' + (j.infinite ? '∞' : fmtRatio(j.ratio) + '×') +
                    ' · ' + j.time).fontSize(11).fontColor('#888899').margin({ top: 4 })
                }.layoutWeight(1).alignItems(HorizontalAlign.Start)
                Text('✓').fontSize(16).fontColor(OK)
              }.width('100%').padding(12).backgroundColor(Color.White).borderRadius(10)
              .margin({ bottom: 8 })
            }
          }, (j: JobRecord) => j.id)
        }
        .width('100%').layoutWeight(1).padding({ left: 18, right: 18, top: 10 })
      }
    }.width('100%').height('100%')
  }
}
