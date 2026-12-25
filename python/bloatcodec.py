#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""
BloatCodec BC-1 —— 「越压越大」压缩算法（Python 版 2.1.2）
=========================================================

设计目标：把一个文件“压缩”成体积远大于原文件的合法压缩包，而且任何普通解压
软件（gzip / 7-Zip / WinRAR / Bandizip / Windows 资源管理器 / Python 标准库）
都能把它原样解压回源文件，一个字节不差。

核心原理（RFC 1952 - GZIP file format）
--------------------------------------
1. 一个 gzip 文件允许由多个“成员（member）”首尾拼接而成，解压器会依次解压
   每个成员并把输出拼接起来。
2. 每个成员的布局为：
       10 字节固定头 | XLEN(2) + FEXTRA 扩展区(≤65535) | DEFLATE 数据 | CRC32(4) | ISIZE(4)
3. “空成员”：FEXTRA 塞满 65535 字节伪随机数据，DEFLATE 段只放合法空块 0x03 0x00，
   CRC32 = 0、ISIZE = 0 —— 完全合规，解压产出 0 字节，却占用 65557 字节。
4. 编码时：源文件正常压成 1 个成员放在最前面，后面按目标体积接 N 个空成员。

ZIP 兼容模式
------------
ZIP 规范允许归档前面带任意前缀数据（自解压 SFX 归档正是这么做的）。在标准 zip
前放一段“膨胀区”即可。源文件 ≥ 4 GiB 时自动启用 ZIP64（本地头 / 中央目录
extra field + 必要时 EOCD64），因此源文件大小没有格式上限。

1.1.0 新增
----------
- 全流式：write_gz_stream / write_gz_file / write_zip_stream / write_zip_file，
  内存占用与源文件大小、目标体积都无关；
- 体积与倍率没有固定上限，只受磁盘剩余空间约束；
- ZIP 前缀原地搬移（不把整个归档读进内存）与 ZIP64 读写支持。

用法
----
    python bloatcodec.py compress  input.txt -o input.txt.gz --size 8M
    python bloatcodec.py compress  input.txt -o input.txt.zip --format zip --ratio 5000
    python bloatcodec.py decompress input.txt.gz -o restored.txt
    python bloatcodec.py demo
"""

from __future__ import annotations

import argparse
import gzip
import hashlib
import io
import os
import random
import struct
import sys
import zipfile
import zlib

ALGO_VERSION = "BC-1"
APP_VERSION = "2.1.2"
VERSION = ALGO_VERSION  # 填充种子派生用的算法代号

GZ_MAGIC = b"\x1f\x8b"
EMPTY_DEFLATE = b"\x03\x00"          # 合法空 DEFLATE 流：BFINAL=1, BTYPE=01(fixed), 立即 EOB
MAX_XLEN = 0xFFFF                    # FEXTRA 长度上限（16 位）
MEMBER_OVERHEAD = 22                 # 10 头 + 2 XLEN + 2 空块 + 4 CRC32 + 4 ISIZE
MAX_MEMBER = MEMBER_OVERHEAD + MAX_XLEN   # 单个空成员最大 65557 字节
DEFAULT_RATIO = 1000.0
DEMO_SIZE = 8 * 1024 * 1024
ZIP64_THRESHOLD = 0xFF000000         # 4 GiB − 16 MiB，覆盖 deflate 最坏膨胀

ZIP_LOCAL_SIG = 0x04034B50
ZIP_CENTRAL_SIG = 0x02014B50
ZIP_EOCD_SIG = 0x06054B50
ZIP64_EOCD_SIG = 0x06064B50
ZIP64_LOCATOR_SIG = 0x07064B50
ZIP64_EXTRA_ID = 0x0001


# --------------------------------------------------------------------------
# 小工具
# --------------------------------------------------------------------------

def human(n: float) -> str:
    """把字节数格式化成易读形式。"""
    n = float(n)
    for unit in ("B", "KiB", "MiB", "GiB", "TiB"):
        if abs(n) < 1024 or unit == "TiB":
            return f"{int(n)} {unit}" if unit == "B" else f"{n:.2f} {unit}"
        n /= 1024.0
    return f"{n} B"


def parse_size(text: str) -> int:
    """解析 '8M' / '512K' / '1GiB' / '12345' 这类体积写法（1024 进制）。"""
    s = text.strip().upper().replace("IB", "").rstrip("B")
    mult = 1
    if s and s[-1] in "KMGTPE":
        mult = 1024 ** ("KMGTPE".index(s[-1]) + 1)
        s = s[:-1]
    return int(float(s) * mult)


def sha256_hex(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def seed_from_sha256_hex(source_sha_hex: str) -> bytes:
    """由源文件 SHA-256（十六进制字符串）派生填充种子。"""
    return hashlib.sha256(b"BloatCodec/" + VERSION.encode() + source_sha_hex.encode()).digest()


def seed(data: bytes) -> bytes:
    """由源文件内容派生的种子：同样的输入永远生成同样的膨胀字节。"""
    return seed_from_sha256_hex(sha256_hex(data))


def hash_file(path: str) -> tuple[str, int]:
    """流式计算文件的 SHA-256 与字节数（不把文件读进内存）。"""
    digest = hashlib.sha256()
    total = 0
    with open(path, "rb") as f:
        while True:
            chunk = f.read(1 << 20)
            if not chunk:
                break
            digest.update(chunk)
            total += len(chunk)
    return digest.hexdigest(), total


def _filler(seed_bytes: bytes, index: int, size: int) -> bytes:
    """确定性的伪随机填充（MT19937，种子 = SHA-256(seed + index)），看起来像正经的压缩数据。"""
    rng = random.Random(hashlib.sha256(seed_bytes + struct.pack("<I", index & 0xFFFFFFFF)).digest())
    return rng.randbytes(size)


def filler(seed_bytes: bytes, index: int, size: int) -> bytes:
    return _filler(seed_bytes, index, size)


def _write_filler_chunks(fh, seed_bytes: bytes, start_index: int, size: int, block: int = 1 << 20) -> int:
    """按 1 MiB 分块写出 size 字节伪随机填充；第 i 块使用密钥流 start_index + i。"""
    written = 0
    i = 0
    while written < size:
        n = min(block, size - written)
        fh.write(_filler(seed_bytes, (start_index + i) & 0xFFFFFFFF, n))
        written += n
        i += 1
    return written


class _CountingWriter:
    """统计写出的字节数（用于流式计算压缩后大小，不缓存数据）。"""

    def __init__(self, fh):
        self.fh = fh
        self.count = 0

    def write(self, data) -> int:
        n = self.fh.write(data)
        if n is None:
            n = len(data)
        self.count += n
        return n

    def flush(self):
        flush = getattr(self.fh, "flush", None)
        if flush is not None:
            flush()


# --------------------------------------------------------------------------
# 编码（膨胀）—— gzip
# --------------------------------------------------------------------------

def write_gz_stream(reader, target_size: int, fh, known_sha: str | None = None) -> tuple[int, int, int, str]:
    """流式 BC-1 gzip 编码：从 reader 读源数据，把膨胀后的 gzip 写入 fh。

    返回 (总字节数, 空成员个数, 源字节数, 源 SHA-256)。内存占用与源文件大小、目标体积都无关。
    """
    hasher = hashlib.sha256() if known_sha is None else None
    cw = _CountingWriter(fh)
    gz = gzip.GzipFile(filename="", mode="wb", fileobj=cw, compresslevel=9, mtime=0)
    source_size = 0
    while True:
        chunk = reader.read(1 << 20)
        if not chunk:
            break
        gz.write(chunk)
        if hasher is not None:
            hasher.update(chunk)
        source_size += len(chunk)
    gz.close()

    sha = known_sha if known_sha is not None else hasher.hexdigest()
    total = cw.count
    members = 0
    if target_size > total:
        seed_bytes = seed_from_sha256_hex(sha)
        remaining = target_size - total
        while remaining > 0:
            if remaining >= MAX_MEMBER:
                xlen = MAX_XLEN
            elif remaining >= MEMBER_OVERHEAD:
                xlen = remaining - MEMBER_OVERHEAD      # 最后一个成员按需裁短，精确对齐目标体积
            else:
                xlen = MAX_XLEN                         # 差几个字节凑不齐，就多塞一个满成员
            header = struct.pack("<BBBBIBB", 0x1F, 0x8B, 0x08, 0x04, 0, 0, 3)
            member = (
                header
                + struct.pack("<H", xlen)
                + _filler(seed_bytes, members & 0xFFFFFFFF, xlen)
                + EMPTY_DEFLATE
                + struct.pack("<II", 0, 0)
            )
            cw.write(member)
            total += len(member)
            remaining = max(0, remaining - len(member))
            members += 1
    return cw.count, members, source_size, sha


def write_gz_file(src_path: str, target_size: int, fh, known_sha: str | None = None) -> tuple[int, int, int, str]:
    """流式编码整个文件到 fh，返回 (总字节数, 空成员个数, 源字节数, 源 SHA-256)。"""
    with open(src_path, "rb") as reader:
        return write_gz_stream(reader, target_size, fh, known_sha=known_sha)


def write_gz(data: bytes, target_size: int, fh) -> tuple[int, int]:
    """内存切片版本：返回 (总字节数, 空成员个数)。"""
    total, members, _, _ = write_gz_stream(io.BytesIO(data), target_size, fh)
    return total, members


def encode_gz(data: bytes, target_size: int) -> tuple[bytes, int]:
    """返回 (膨胀后的 .gz 内容, 空成员个数)。仅用于小体积测试 / 演示。"""
    buf = io.BytesIO()
    _, members = write_gz(data, target_size, buf)
    return buf.getvalue(), members


# --------------------------------------------------------------------------
# 编码（膨胀）—— zip（流式 + ZIP64）
# --------------------------------------------------------------------------

def _write_zip_archive_stream(reader, source_size: int, name: str, fh,
                              force_zip64: bool = False, force_eocd64: bool = False) -> int:
    """把一个 zip 归档流式写入 fh（从当前流位置开始，偏移量均相对归档起点）。返回归档字节数。"""
    name_bytes = name.encode("utf-8")
    if len(name_bytes) > 0xFFFF:
        raise ValueError("文件名过长")
    zip64 = force_zip64 or source_size >= ZIP64_THRESHOLD
    start_pos = fh.tell()
    flags = 0 if name.isascii() else 0x0800
    method = 8
    dos_time = 0
    dos_date = 0x0021  # 1980-01-01
    version_needed = 45 if zip64 else 20
    extralen = 20 if zip64 else 0
    placeholder = 0xFFFFFFFF if zip64 else 0

    # Local file header（CRC / 大小先占位，压完后 seek 回来补写）
    lh = struct.pack(
        "<IHHHHHIIIHH",
        ZIP_LOCAL_SIG, version_needed, flags, method, dos_time, dos_date,
        0, placeholder, placeholder, len(name_bytes), extralen,
    )
    fh.write(lh)
    fh.write(name_bytes)
    if zip64:
        fh.write(struct.pack("<HHQQ", ZIP64_EXTRA_ID, 16, 0, 0))
    extra_data_pos = start_pos + 30 + len(name_bytes) + 4

    # 流式 deflate 源数据，同时计算 CRC32 与压缩后大小
    cw = _CountingWriter(fh)
    comp = zlib.compressobj(9, zlib.DEFLATED, -15)
    crc = 0
    usize_count = 0
    while True:
        chunk = reader.read(1 << 20)
        if not chunk:
            break
        crc = zlib.crc32(chunk, crc) & 0xFFFFFFFF
        out = comp.compress(chunk)
        if out:
            cw.write(out)
        usize_count += len(chunk)
    out = comp.flush()
    if out:
        cw.write(out)
    csize = cw.count
    data_end = fh.tell()

    # 回填本地头
    csize32 = 0xFFFFFFFF if zip64 else csize
    usize32 = 0xFFFFFFFF if zip64 else usize_count
    fh.seek(start_pos + 14)
    fh.write(struct.pack("<III", crc, csize32, usize32))
    if zip64:
        fh.seek(extra_data_pos)
        fh.write(struct.pack("<QQ", usize_count, csize))
    fh.seek(data_end)

    # Central directory header
    cd_offset = data_end - start_pos
    cd = struct.pack(
        "<IHHHHHHIIIHHHHHII",
        ZIP_CENTRAL_SIG, 0x031E, version_needed, flags, method, dos_time, dos_date,
        crc, csize32, usize32, len(name_bytes), extralen, 0, 0, 0,
        0o100644 << 16, 0,
    )
    fh.write(cd)
    fh.write(name_bytes)
    if zip64:
        fh.write(struct.pack("<HHQQ", ZIP64_EXTRA_ID, 16, usize_count, csize))
    cd_end = fh.tell()
    cd_size = cd_end - (start_pos + cd_offset)

    # 只有中央目录偏移/大小真正超出 32 位时才写 ZIP64 EOCD（更兼容只认普通 EOCD 的工具）
    need_eocd64 = force_eocd64 or cd_offset > 0xFFFFFFFE or cd_size > 0xFFFFFFFE
    if need_eocd64:
        eocd64_offset = cd_end - start_pos
        fh.write(struct.pack(
            "<IQHHIIQQQQ",
            ZIP64_EOCD_SIG, 44, 45, 45, 0, 0, 1, 1, cd_size, cd_offset,
        ))
        fh.write(struct.pack("<IIQI", ZIP64_LOCATOR_SIG, 0, eocd64_offset, 1))

    entries16 = 0xFFFF if need_eocd64 else 1
    cd_size32 = 0xFFFFFFFF if need_eocd64 else cd_size
    cd_off32 = 0xFFFFFFFF if need_eocd64 else cd_offset
    fh.write(struct.pack(
        "<IHHHHIIH",
        ZIP_EOCD_SIG, 0, 0, entries16, entries16, cd_size32, cd_off32, 0,
    ))
    return fh.tell() - start_pos


def _write_zip_stream_impl(reader, source_size: int, source_sha_hex: str, name: str,
                           target_size: int, fh, force_zip64: bool = False,
                           force_eocd64: bool = False) -> tuple[int, int]:
    start_pos = fh.tell()
    archive_len = _write_zip_archive_stream(reader, source_size, name, fh, force_zip64, force_eocd64)
    pad = max(0, target_size - archive_len)
    if pad == 0:
        return archive_len, 0

    # 前缀膨胀区必须位于归档之前：把归档整体向后搬移 pad 字节（倒序原地搬移，不额外占用磁盘）
    remaining = archive_len
    buf_size = 4 << 20
    while remaining > 0:
        chunk_len = min(buf_size, remaining)
        src_off = start_pos + remaining - chunk_len
        dst_off = src_off + pad
        fh.seek(src_off)
        data = fh.read(chunk_len)
        if len(data) != chunk_len:
            raise IOError("读取归档临时数据失败")
        fh.seek(dst_off)
        fh.write(data)
        remaining -= chunk_len
    fh.seek(start_pos)
    seed_bytes = seed_from_sha256_hex(source_sha_hex)
    _write_filler_chunks(fh, seed_bytes, 0xFFFFFFFF, pad)
    fh.seek(start_pos + pad + archive_len)
    return pad + archive_len, pad


def write_zip_stream(reader, source_size: int, source_sha_hex: str, name: str,
                     target_size: int, fh) -> tuple[int, int]:
    """ZIP 兼容模式（流式）：标准 zip 前写一段膨胀区，返回 (总字节数, 膨胀区字节数)。"""
    return _write_zip_stream_impl(reader, source_size, source_sha_hex, name, target_size, fh)


def write_zip_file(src_path: str, name: str, target_size: int, fh) -> tuple[int, int, int, str]:
    """流式编码整个文件为 ZIP 兼容模式，返回 (总字节数, 膨胀区字节数, 源字节数, 源 SHA-256)。"""
    sha, size = hash_file(src_path)
    with open(src_path, "rb") as reader:
        total, pad = write_zip_stream(reader, size, sha, name, target_size, fh)
    return total, pad, size, sha


def write_zip(data: bytes, name: str, target_size: int, fh) -> tuple[int, int]:
    """内存切片版本：返回 (总字节数, 膨胀区字节数)。fh 需要支持读写与 seek（如 io.BytesIO）。"""
    sha = sha256_hex(data)
    return write_zip_stream(io.BytesIO(data), len(data), sha, name, target_size, fh)


def encode_zip(data: bytes, name: str, target_size: int) -> tuple[bytes, int]:
    """返回 (内容, 膨胀区字节数)。仅用于小体积测试 / 演示。"""
    buf = io.BytesIO()
    _, pad = write_zip(data, name, target_size, buf)
    return buf.getvalue(), pad


# --------------------------------------------------------------------------
# 解码（用标准库，等价于普通解压软件）
# --------------------------------------------------------------------------

def decode(blob: bytes) -> tuple[str, bytes, str]:
    """用标准 gzip / zip 解码器还原。返回 (格式, 内容, 内部文件名)。"""
    if blob[:2] == GZ_MAGIC:
        return "gzip", gzip.decompress(blob), ""
    with zipfile.ZipFile(io.BytesIO(blob)) as zf:
        names = [i.filename for i in zf.infolist() if not i.is_dir()]
        if len(names) != 1:
            raise ValueError(f"期望归档里恰好有 1 个文件，实际有 {len(names)} 个")
        return "zip", zf.read(names[0]), names[0]


def decode_file(src_path: str, dst_path: str) -> tuple[str, int, str, str]:
    """流式解压到文件。返回 (格式, 输出字节数, 内部文件名, SHA-256)。"""
    with open(src_path, "rb") as f:
        magic = f.read(2)
    digest = hashlib.sha256()
    total = 0
    inner = ""
    try:
        if magic == GZ_MAGIC:
            fmt = "gzip"
            with gzip.open(src_path, "rb") as fin, open(dst_path, "wb") as fout:
                while True:
                    chunk = fin.read(1 << 20)
                    if not chunk:
                        break
                    fout.write(chunk)
                    digest.update(chunk)
                    total += len(chunk)
        else:
            fmt = "zip"
            with zipfile.ZipFile(src_path) as zf:
                names = [i.filename for i in zf.infolist() if not i.is_dir()]
                if len(names) != 1:
                    raise ValueError(f"期望归档里恰好有 1 个文件，实际有 {len(names)} 个")
                inner = names[0]
                with zf.open(inner) as fin, open(dst_path, "wb") as fout:
                    while True:
                        chunk = fin.read(1 << 20)
                        if not chunk:
                            break
                        fout.write(chunk)
                        digest.update(chunk)
                        total += len(chunk)
    except Exception:
        try:
            os.remove(dst_path)
        except OSError:
            pass
        raise
    return fmt, total, inner, digest.hexdigest()


def verify_file(path: str, fmt: str, expected_sha: str) -> bool:
    """用标准 gzip / zip 解码器流式读完整份文件并校验 SHA-256。fmt 取 'gz'/'gzip'/'zip'。"""
    digest = hashlib.sha256()
    try:
        if fmt in ("gz", "gzip"):
            with gzip.open(path, "rb") as fin:
                while True:
                    chunk = fin.read(1 << 20)
                    if not chunk:
                        break
                    digest.update(chunk)
        else:
            with zipfile.ZipFile(path) as zf:
                names = [i.filename for i in zf.infolist() if not i.is_dir()]
                if len(names) != 1:
                    return False
                with zf.open(names[0]) as fin:
                    while True:
                        chunk = fin.read(1 << 20)
                        if not chunk:
                            break
                        digest.update(chunk)
    except Exception:
        return False
    return digest.hexdigest() == expected_sha


# --------------------------------------------------------------------------
# 命令行
# --------------------------------------------------------------------------

def _resolve_target(data_len: int, size: int | None, ratio: float | None) -> int:
    if size is not None:
        return size
    return int(round(data_len * (DEFAULT_RATIO if ratio is None else ratio)))


def _report(src: str, src_len: int, out: str, out_len: int, detail: str, ok: bool) -> bool:
    ratio = "∞（源文件为空）" if src_len == 0 else f"{out_len / src_len:,.1f}x"
    print(f"  源文件      : {src}  ({human(src_len)})")
    print(f"  压缩后      : {out}  ({human(out_len)})  [{detail}]")
    print(f"  膨胀倍率    : {ratio}")
    print(f"  标准解码校验: {'通过 ✓' if ok else '失败 ✗'}  "
          f"(解压还原 {human(src_len) if ok else '?'}, SHA-256 {'一致' if ok else '不一致'})")
    return ok


def cmd_compress(args: argparse.Namespace) -> int:
    src_len = os.path.getsize(args.src)
    target = _resolve_target(src_len, args.size, args.ratio)
    name = os.path.basename(args.src)
    out = args.output or (args.src + (".gz" if args.format == "gz" else ".zip"))

    # 全程流式：源文件多大都不读进内存
    try:
        if args.format == "gz":
            with open(out, "wb") as fh:
                out_len, members, written_size, source_sha = engine_write_gz_file(args.src, target, fh)
            detail = f"gzip, 1 个数据成员 + {members} 个空成员"
        else:
            with open(out, "w+b") as fh:
                out_len, pad, written_size, source_sha = engine_write_zip_file(args.src, name, target, fh)
            detail = f"zip, 前缀膨胀区 {human(pad)}"
    except OSError as exc:
        try:
            os.remove(out)
        except OSError:
            pass
        print(f"写入失败：{exc}")
        return 1

    ok = verify_file(out, args.format, source_sha)
    return 0 if _report(args.src, written_size, out, out_len, detail, ok) else 1


def cmd_decompress(args: argparse.Namespace) -> int:
    if args.output:
        out = args.output
    elif args.src.endswith(".gz"):
        out = args.src[:-3]
    elif args.src.endswith(".zip"):
        out = args.src[:-4]
    else:
        out = args.src + ".restored"
    fmt, size, inner_name, _ = decode_file(args.src, out)
    print(f"  格式        : {fmt}" + (f"（内部文件 {inner_name}）" if inner_name else ""))
    print(f"  输入        : {args.src}  ({human(os.path.getsize(args.src))})")
    print(f"  输出        : {out}  ({human(size)})")
    return 0


DEMO_TEXT = (
    "BloatCodec BC-1 演示文件\n"
    "这个文件只有几百字节，但经过「膨胀压缩」之后，\n"
    "它会变成一个 8 MiB 的合法压缩包，而且任何解压软件都能把它原样还原。\n"
    "别人压缩是为了省空间，我压缩是为了占空间。\n"
    "—— 越压越大，一个字节都不少。\n"
)


def cmd_demo(args: argparse.Namespace) -> int:
    demo_dir = os.path.join(os.path.dirname(os.path.abspath(__file__)), "demo")
    os.makedirs(demo_dir, exist_ok=True)
    src_path = os.path.join(demo_dir, "source.txt")
    data = DEMO_TEXT.encode("utf-8")
    with open(src_path, "wb") as f:
        f.write(data)
    target = args.size
    print(f"BloatCodec {APP_VERSION}（{ALGO_VERSION} · Python）· 演示（目标体积 {human(target)}）\n")

    all_ok = True
    for fmt in ("gz", "zip"):
        out_path = os.path.join(demo_dir, f"source.txt.{fmt}")
        if fmt == "gz":
            blob, members = encode_gz(data, target)
            detail = f"gzip, 1 个数据成员 + {members} 个空成员"
        else:
            blob, pad = encode_zip(data, "source.txt", target)
            detail = f"zip, 前缀膨胀区 {human(pad)}"
        with open(out_path, "wb") as f:
            f.write(blob)

        _, restored, _ = decode(blob)
        restored_path = os.path.join(demo_dir, f"restored_from_{fmt}.txt")
        with open(restored_path, "wb") as f:
            f.write(restored)
        ok = sha256_hex(restored) == sha256_hex(data)
        print(f"[{fmt.upper()} 模式]")
        all_ok &= _report(src_path, len(data), out_path, len(blob), detail, ok)
        print()

    print("演示文件已生成在:", demo_dir)
    return 0 if all_ok else 1


# 延迟绑定，方便测试时替换 / 保持命令行代码简洁
engine_write_gz_file = write_gz_file
engine_write_zip_file = write_zip_file


def build_parser() -> argparse.ArgumentParser:
    p = argparse.ArgumentParser(
        prog="bloatcodec",
        description=f"BloatCodec {APP_VERSION}（{ALGO_VERSION}）—— 越压越大的“压缩”算法（输出仍是标准 gz/zip，可被普通软件解压）",
    )
    p.add_argument("--version", action="version", version=f"BloatCodec {APP_VERSION}（{ALGO_VERSION} · Python）")
    sub = p.add_subparsers(dest="cmd", required=True)

    c = sub.add_parser("compress", help="把文件“压缩”得更大")
    c.add_argument("src", help="源文件")
    c.add_argument("-o", "--output", help="输出文件（默认 源文件 + .gz/.zip）")
    c.add_argument("-f", "--format", choices=("gz", "zip"), default="gz",
                   help="gz = 纯合规 gzip 多成员（默认）；zip = 前缀膨胀，兼容 Windows 资源管理器")
    c.add_argument("--size", type=parse_size, help="目标体积，如 8M、512K（没有固定上限，只受磁盘限制）")
    c.add_argument("--ratio", type=float, help="目标膨胀倍率，如 5000（与 --size 二选一）")
    c.set_defaults(func=cmd_compress)

    d = sub.add_parser("decompress", help="用标准解码器还原文件")
    d.add_argument("src", help="压缩包（.gz / .zip）")
    d.add_argument("-o", "--output", help="输出文件（默认去掉扩展名）")
    d.set_defaults(func=cmd_decompress)

    m = sub.add_parser("demo", help="生成演示文件并做端到端校验")
    m.add_argument("--size", type=parse_size, default=DEMO_SIZE, help="每个压缩包的目标体积（默认 8M）")
    m.set_defaults(func=cmd_demo)
    return p


def main(argv: list[str] | None = None) -> int:
    for stream in (sys.stdout, sys.stderr):
        try:
            stream.reconfigure(encoding="utf-8", errors="replace")
        except Exception:
            pass
    args = build_parser().parse_args(argv)
    return args.func(args)


if __name__ == "__main__":
    raise SystemExit(main())
