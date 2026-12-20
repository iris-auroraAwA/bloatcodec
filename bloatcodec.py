#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""
BloatCodec BC-1 —— 「越压越大」压缩算法
=========================================

设计目标：把一个文件“压缩”成体积远大于原文件的合法压缩包，而且任何普通解压
软件（gzip / 7-Zip / WinRAR / Bandizip / Windows 资源管理器 / Python 标准库）
都能把它原样解压回源文件，一个字节不差。

核心原理（RFC 1952 - GZIP file format）
--------------------------------------
1. 一个 gzip 文件允许由多个“成员（member）”首尾拼接而成，解压器会依次解压
   每个成员并把输出拼接起来。
2. 每个成员的布局为：
       10 字节固定头 | XLEN(2) + FEXTRA 扩展区(≤65535) | DEFLATE 数据 | CRC32(4) | ISIZE(4)
   其中 FEXTRA 是规范明确允许、解压器必须跳过的扩展字段。
3. 于是可以构造“空成员”：
       - FEXTRA 塞满 65535 字节伪随机数据（合法的扩展区）
       - DEFLATE 段只放一个合法的空块 0x03 0x00（fixed Huffman, BFINAL=1, 立即 EOB）
       - CRC32 = 0、ISIZE = 0
   它是一个完全合规的 gzip 成员：解压后产出 0 字节，却占用 65557 字节。
4. 编码时：源文件正常压成 1 个成员放在最前面，后面按目标体积接上 N 个空成员。
       解压输出 = 源文件 + 空 + 空 + ... = 源文件
       文件体积 = 正常压缩结果 + N × 65557
   整个文件没有任何一个字节是“垃圾”，每一段都符合 gzip 规范；膨胀倍率可任意指定。

ZIP 兼容模式
------------
ZIP 规范允许归档前面带任意前缀数据（自解压 SFX 归档正是这么做的）。在标准 zip
前放一段“膨胀区”即可；Windows 资源管理器、7-Zip、WinRAR 都能正常打开并解压。
（ZIP 里每个字段都有 16 位长度上限，塞不下这么多冗余，所以 ZIP 模式用的是前缀。）

理论上限
--------
gzip 允许多成员无限拼接，ZIP 允许任意前缀，因此“输出体积 / 源文件体积”在格式层面
没有上限（∞），唯一的上限是目标体积上限（应用默认 512 MiB）：
  - 0 字节源文件：倍率 ∞（输出任意大，解压得 0 字节）
  - 1 字节源文件 + 512 MiB 目标：536,870,912×（当前默认上限下的最高有限倍率）
write_gz / write_zip 均为流式写出，内存占用与目标体积无关，因此能真正写到上限；
decode_file / verify_file 同样是流式的，512 MiB 的产物也能低内存解压校验。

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

VERSION = "BC-1"

GZ_MAGIC = b"\x1f\x8b"
EMPTY_DEFLATE = b"\x03\x00"          # 合法空 DEFLATE 流：BFINAL=1, BTYPE=01(fixed), 立即 EOB
MAX_XLEN = 0xFFFF                    # FEXTRA 长度上限（16 位）
MEMBER_OVERHEAD = 22                 # 10 头 + 2 XLEN + 2 空块 + 4 CRC32 + 4 ISIZE
MAX_MEMBER = MEMBER_OVERHEAD + MAX_XLEN   # 单个空成员最大 65557 字节
DEFAULT_RATIO = 1000.0
DEMO_SIZE = 8 * 1024 * 1024


# --------------------------------------------------------------------------
# 小工具
# --------------------------------------------------------------------------

def human(n: float) -> str:
    """把字节数格式化成易读形式。"""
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


def sha256(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def _seed(data: bytes) -> bytes:
    """由源文件内容派生的种子：同样的输入永远生成同样的膨胀字节。"""
    return hashlib.sha256(b"BloatCodec/" + VERSION.encode() + sha256(data).encode()).digest()


def _filler(seed: bytes, index: int, size: int) -> bytes:
    """确定性的伪随机填充，看起来像正经的压缩数据。"""
    rng = random.Random(hashlib.sha256(seed + struct.pack("<I", index & 0xFFFFFFFF)).digest())
    return rng.randbytes(size)


def _filler_chunks(seed: bytes, index: int, size: int, block: int = 1 << 20):
    """按 1 MiB 分块产出 size 字节伪随机填充，避免一次性分配大块内存。"""
    written = 0
    i = 0
    while written < size:
        n = min(block, size - written)
        yield _filler(seed, index + i, n)
        written += n
        i += 1


# --------------------------------------------------------------------------
# 编码（膨胀）
# --------------------------------------------------------------------------

def _empty_gzip_member(seed: bytes, index: int, xlen: int) -> bytes:
    """构造一个携带 xlen 字节 FEXTRA、解压结果为 0 字节的合法 gzip 成员。"""
    header = struct.pack(
        "<BBBBIBB",
        0x1F, 0x8B,   # ID1, ID2
        0x08,         # CM = deflate
        0x04,         # FLG = FEXTRA
        0,            # MTIME
        0,            # XFL
        3,            # OS = Unix
    )
    return b"".join((
        header,
        struct.pack("<H", xlen),
        _filler(seed, index, xlen),
        EMPTY_DEFLATE,
        struct.pack("<II", 0, 0),   # CRC32 = 0, ISIZE = 0
    ))


def write_gz(data: bytes, target_size: int, fh) -> tuple[int, int]:
    """BC-1 主算法（流式）：把膨胀后的 gzip 写入 fh，返回 (总字节数, 空成员个数)。

    逐成员生成、逐成员写出，内存占用与目标体积无关，所以可以一路写到
    目标体积上限（默认 512 MiB）：1 字节源文件即可达到 536,870,912×。
    """
    payload = gzip.compress(data, compresslevel=9, mtime=0)
    fh.write(payload)
    total = len(payload)
    remaining = target_size - total
    if remaining <= 0:
        return total, 0

    seed = _seed(data)
    members = 0
    while remaining > 0:
        if remaining >= MAX_MEMBER:
            xlen = MAX_XLEN
        elif remaining >= MEMBER_OVERHEAD:
            xlen = remaining - MEMBER_OVERHEAD      # 最后一个成员按需裁短，精确对齐目标体积
        else:
            xlen = MAX_XLEN                         # 差几个字节凑不齐，就多塞一个满成员
        chunk = _empty_gzip_member(seed, members, xlen)
        fh.write(chunk)
        total += len(chunk)
        remaining -= len(chunk)
        members += 1
    return total, members


def encode_gz(data: bytes, target_size: int) -> tuple[bytes, int]:
    """返回 (膨胀后的 .gz 内容, 空成员个数)。"""
    buf = io.BytesIO()
    _, members = write_gz(data, target_size, buf)
    return buf.getvalue(), members


def _build_zip(data: bytes, name: str) -> bytes:
    buf = io.BytesIO()
    with zipfile.ZipFile(buf, "w", zipfile.ZIP_DEFLATED, compresslevel=9) as zf:
        info = zipfile.ZipInfo(name, date_time=(1980, 1, 1, 0, 0, 0))
        info.compress_type = zipfile.ZIP_DEFLATED
        info.external_attr = 0o644 << 16
        zf.writestr(info, data)
    return buf.getvalue()


def write_zip(data: bytes, name: str, target_size: int, fh) -> tuple[int, int]:
    """ZIP 兼容模式（流式）：标准 zip 前写一段膨胀区。返回 (总字节数, 膨胀区字节数)。"""
    archive = _build_zip(data, name)
    pad = max(0, target_size - len(archive))
    total = 0
    if pad > 0:
        for chunk in _filler_chunks(_seed(data), 0xFFFFFFFF, pad):
            fh.write(chunk)
            total += len(chunk)
    fh.write(archive)
    total += len(archive)
    return total, pad


def encode_zip(data: bytes, name: str, target_size: int) -> tuple[bytes, int]:
    """返回 (内容, 膨胀区字节数)。"""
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
    with open(args.src, "rb") as f:
        data = f.read()
    target = _resolve_target(len(data), args.size, args.ratio)
    name = os.path.basename(args.src)
    out = args.output or (args.src + (".gz" if args.format == "gz" else ".zip"))

    with open(out, "wb") as fh:
        if args.format == "gz":
            out_len, members = write_gz(data, target, fh)
            detail = f"gzip, 1 个数据成员 + {members} 个空成员"
        else:
            out_len, pad = write_zip(data, name, target, fh)
            detail = f"zip, 前缀膨胀区 {human(pad)}"

    ok = verify_file(out, args.format, sha256(data))
    return 0 if _report(args.src, len(data), out, out_len, detail, ok) else 1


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
    print(f"BloatCodec {VERSION} · 演示（目标体积 {human(target)}）\n")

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
        ok = sha256(restored) == sha256(data)
        print(f"[{fmt.upper()} 模式]")
        all_ok &= _report(src_path, len(data), out_path, len(blob), detail, ok)
        print()

    print("演示文件已生成在:", demo_dir)
    return 0 if all_ok else 1


def build_parser() -> argparse.ArgumentParser:
    p = argparse.ArgumentParser(
        prog="bloatcodec",
        description=f"BloatCodec {VERSION} —— 越压越大的“压缩”算法（输出仍是标准 gz/zip，可被普通软件解压）",
    )
    sub = p.add_subparsers(dest="cmd", required=True)

    c = sub.add_parser("compress", help="把文件“压缩”得更大")
    c.add_argument("src", help="源文件")
    c.add_argument("-o", "--output", help="输出文件（默认 源文件 + .gz/.zip）")
    c.add_argument("-f", "--format", choices=("gz", "zip"), default="gz",
                   help="gz = 纯合规 gzip 多成员（默认）；zip = 前缀膨胀，兼容 Windows 资源管理器")
    c.add_argument("--size", type=parse_size, help="目标体积，如 8M、512K")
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
