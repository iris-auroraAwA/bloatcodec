#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""
BloatCodec 本地 Web 应用
========================
零依赖（只用 Python 标准库）：启动一个只监听 127.0.0.1 的小服务，前端页面在
web/ 目录下，压缩 / 解压全部复用 bloatcodec.py 里的 BC-1 引擎。

    python app.py            # 启动并自动打开浏览器
    python app.py --no-browser --port 8765
"""

from __future__ import annotations

import argparse
import json
import os
import re
import shutil
import subprocess
import sys
import threading
import time
import urllib.parse
import webbrowser
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

def _app_paths() -> tuple[str, str]:
    """返回 (资源目录, 数据目录)，兼容源码运行、PyInstaller exe 与 macOS .app 包。"""
    if getattr(sys, "frozen", False):
        app_dir = os.path.dirname(os.path.abspath(sys.executable))
        res_dir = getattr(sys, "_MEIPASS", app_dir)
    else:
        app_dir = os.path.dirname(os.path.abspath(__file__))
        res_dir = app_dir
    norm_app = app_dir.replace("\\", "/")
    norm_res = res_dir.replace("\\", "/")
    env_data = os.environ.get("BLOATCODEC_DATA")
    if env_data:
        data_dir = os.path.abspath(os.path.expanduser(env_data))
    elif ".app/Contents/" in norm_app or ".app/Contents/" in norm_res:
        data_dir = os.path.join(os.path.expanduser("~"), "BloatCodec")
    else:
        data_dir = app_dir
    return res_dir, data_dir


RES_DIR, DATA_DIR = _app_paths()
if RES_DIR not in sys.path:
    sys.path.insert(0, RES_DIR)

import bloatcodec as engine  # noqa: E402

WEB_DIR = os.path.join(RES_DIR, "web")
OUT_DIR = os.path.join(DATA_DIR, "output")
MAX_UPLOAD = 512 * 1024 * 1024      # 默认上传/解压上限（解锁后解压上限随 max_target 放宽）
MAX_SOURCE = 512 * 1024 * 1024      # 源文件上传上限（读入内存压缩，不随解锁放宽）
MAX_TARGET = 512 * 1024 * 1024      # 默认目标体积上限（1 字节源文件 → 最高 536,870,912×）
HARD_MAX_TARGET = 8 * 1024 ** 3     # 前端“解锁上限”的硬顶（还受磁盘可用空间约束）
MIN_TARGET = 1 * 1024 * 1024        # 解锁时允许的最小上限
MAX_JOBS = 40

STATIC_TYPES = {
    ".html": "text/html; charset=utf-8",
    ".css": "text/css; charset=utf-8",
    ".js": "application/javascript; charset=utf-8",
    ".svg": "image/svg+xml",
    ".png": "image/png",
    ".ico": "image/x-icon",
}

_BAD_CHARS = re.compile(r'[<>:"/\\|?*\x00-\x1f]')

_jobs: list[dict] = []
_jobs_lock = threading.Lock()
_counter = 0


class ApiError(Exception):
    def __init__(self, status: int, message: str):
        super().__init__(message)
        self.status = status
        self.message = message


# --------------------------------------------------------------------------
# 小工具
# --------------------------------------------------------------------------

def _new_id() -> str:
    global _counter
    with _jobs_lock:
        _counter += 1
        return f"{int(time.time() * 1000):x}{_counter:02x}"


def _safe_name(name: str, fallback: str = "file") -> str:
    name = os.path.basename((name or "").replace("\\", "/")).strip()
    name = _BAD_CHARS.sub("_", name).strip(". ")
    if not name:
        name = fallback
    if len(name) > 120:
        root, ext = os.path.splitext(name)
        name = root[: max(1, 120 - len(ext))] + ext
    return name


def _unique_path(name: str) -> str:
    base, ext = os.path.splitext(name)
    candidate = os.path.join(OUT_DIR, name)
    i = 2
    while os.path.exists(candidate):
        candidate = os.path.join(OUT_DIR, f"{base} ({i}){ext}")
        i += 1
    return candidate


def _add_job(job: dict) -> None:
    with _jobs_lock:
        _jobs.insert(0, job)
        del _jobs[MAX_JOBS:]


def _find_job(job_id: str) -> dict | None:
    with _jobs_lock:
        for job in _jobs:
            if job["id"] == job_id:
                return dict(job)
    return None


def _list_jobs() -> list[dict]:
    with _jobs_lock:
        return [dict(job) for job in _jobs]


def _text_preview(data: bytes) -> str | None:
    """如果内容像 UTF-8 文本，返回一小段预览，否则返回 None。"""
    if not data or len(data) > 65536 or b"\x00" in data[:4096]:
        return None
    try:
        text = data.decode("utf-8")
    except UnicodeDecodeError:
        return None
    sample = text[:2000]
    if not sample:
        return None
    printable = sum(1 for ch in sample if ch.isprintable() or ch in "\n\r\t")
    if printable / len(sample) < 0.92:
        return None
    return text[:1200]


def _reveal_in_folder(path: str) -> None:
    path = os.path.normpath(path)
    try:
        if os.name == "nt":
            subprocess.Popen(["explorer", "/select,", path])
        elif sys.platform == "darwin":
            subprocess.Popen(["open", "-R", path])
        else:
            subprocess.Popen(["xdg-open", os.path.dirname(path) or path])
    except Exception:
        if os.name == "nt" and hasattr(os, "startfile"):
            os.startfile(OUT_DIR)  # type: ignore[attr-defined]
        else:
            raise


# --------------------------------------------------------------------------
# HTTP 处理
# --------------------------------------------------------------------------

class Handler(BaseHTTPRequestHandler):
    server_version = "BloatCodec/BC-1"

    # -- 基础响应 ---------------------------------------------------------

    def log_message(self, fmt: str, *args) -> None:  # 静默默认访问日志
        pass

    def _max_upload(self) -> int:
        return getattr(self.server, "max_upload", MAX_UPLOAD)

    def _max_target(self) -> int:
        return getattr(self.server, "max_target", MAX_TARGET)

    def _hard_max_target(self) -> int:
        return getattr(self.server, "hard_max_target", HARD_MAX_TARGET)

    def _send_json(self, status: int, payload: dict) -> None:
        body = json.dumps(payload, ensure_ascii=False).encode("utf-8")
        self.send_response(status)
        self.send_header("Content-Type", "application/json; charset=utf-8")
        self.send_header("Content-Length", str(len(body)))
        self.send_header("Cache-Control", "no-store")
        self.end_headers()
        self.wfile.write(body)

    def _serve_file(self, path: str, download_name: str | None = None) -> None:
        if not os.path.isfile(path):
            raise ApiError(404, "文件不存在")
        size = os.path.getsize(path)
        self.send_response(200)
        if download_name is not None:
            ascii_name = re.sub(r"[^A-Za-z0-9._ -]", "_", download_name) or "download"
            quoted = urllib.parse.quote(download_name)
            self.send_header(
                "Content-Disposition",
                f'attachment; filename="{ascii_name}"; filename*=UTF-8\'\'{quoted}',
            )
            self.send_header("Content-Type", "application/octet-stream")
        else:
            ext = os.path.splitext(path)[1].lower()
            self.send_header("Content-Type", STATIC_TYPES.get(ext, "application/octet-stream"))
        self.send_header("Content-Length", str(size))
        self.send_header("Cache-Control", "no-store")
        self.end_headers()
        with open(path, "rb") as f:
            while True:
                chunk = f.read(1 << 20)
                if not chunk:
                    break
                self.wfile.write(chunk)

    def _read_body(self, limit: int | None = None) -> bytes:
        try:
            length = int(self.headers.get("Content-Length") or 0)
        except ValueError:
            length = 0
        length = max(0, length)
        limit = self._max_upload() if limit is None else limit
        if length > limit:
            raise ApiError(413, f"文件太大（{engine.human(length)}），上限 {engine.human(limit)}")
        chunks: list[bytes] = []
        remaining = length
        while remaining > 0:
            chunk = self.rfile.read(min(remaining, 1 << 20))
            if not chunk:
                break
            chunks.append(chunk)
            remaining -= len(chunk)
        return b"".join(chunks)

    # -- GET --------------------------------------------------------------

    def do_GET(self) -> None:
        try:
            self._handle_get()
        except ApiError as exc:
            self._send_json(exc.status, {"ok": False, "error": exc.message})
        except (BrokenPipeError, ConnectionResetError, ConnectionAbortedError):
            pass
        except Exception as exc:  # pragma: no cover
            self._send_json(500, {"ok": False, "error": f"服务器内部错误：{exc}"})

    def _handle_get(self) -> None:
        url = urllib.parse.urlsplit(self.path)
        path = url.path

        if path == "/api/status":
            self._send_json(200, {
                "ok": True,
                "version": engine.VERSION,
                "python": sys.version.split()[0],
                "outDir": OUT_DIR,
                "maxUpload": self._max_upload(),
                "maxTarget": self._max_target(),
                "defaultMaxTarget": MAX_TARGET,
                "hardMaxTarget": self._hard_max_target(),
                "freeDisk": shutil.disk_usage(OUT_DIR).free,
            })
            return

        if path == "/api/jobs":
            self._send_json(200, {"ok": True, "jobs": _list_jobs()})
            return

        if path.startswith("/api/download/"):
            job_id = urllib.parse.unquote(path[len("/api/download/"):])
            job = _find_job(job_id)
            if not job:
                raise ApiError(404, "记录不存在或已过期")
            self._serve_file(job["savedPath"], download_name=job["outputName"])
            return

        if path == "/favicon.ico":
            self.send_response(204)
            self.send_header("Content-Length", "0")
            self.end_headers()
            return

        # 静态资源
        rel = "index.html" if path in ("/", "/index.html") else path.lstrip("/")
        candidate = os.path.realpath(os.path.join(WEB_DIR, rel))
        web_root = os.path.realpath(WEB_DIR)
        if not (candidate == web_root or candidate.startswith(web_root + os.sep)):
            raise ApiError(403, "禁止访问")
        if not os.path.isfile(candidate):
            raise ApiError(404, "页面不存在")
        self._serve_file(candidate)

    # -- POST -------------------------------------------------------------

    def do_POST(self) -> None:
        try:
            self._handle_post()
        except ApiError as exc:
            self._send_json(exc.status, {"ok": False, "error": exc.message})
        except (BrokenPipeError, ConnectionResetError, ConnectionAbortedError):
            pass
        except Exception as exc:  # pragma: no cover
            self._send_json(500, {"ok": False, "error": f"服务器内部错误：{exc}"})

    def _handle_post(self) -> None:
        url = urllib.parse.urlsplit(self.path)
        path = url.path
        query = urllib.parse.parse_qs(url.query)

        def q1(key: str, default: str = "") -> str:
            return (query.get(key) or [default])[0]

        if path == "/api/compress":
            self._handle_compress(q1)
        elif path == "/api/decompress":
            self._handle_decompress(q1)
        elif path == "/api/reveal":
            self._handle_reveal()
        elif path == "/api/config":
            self._handle_config()
        elif path == "/api/clear":
            with _jobs_lock:
                _jobs.clear()
            self._send_json(200, {"ok": True})
        elif path == "/api/shutdown":
            self._send_json(200, {"ok": True})
            timer = threading.Timer(0.25, self.server.shutdown)
            timer.daemon = True
            timer.start()
        else:
            raise ApiError(404, "接口不存在")

    def _handle_compress(self, q1) -> None:
        data = self._read_body(MAX_SOURCE)
        fmt = q1("format", "gz").lower()
        if fmt not in ("gz", "zip"):
            raise ApiError(400, "format 只能是 gz 或 zip")
        name = _safe_name(q1("name", "file.bin"))
        max_target = self._max_target()

        size_s, ratio_s = q1("size", ""), q1("ratio", "")
        if size_s:
            try:
                target = int(float(size_s))
            except ValueError:
                raise ApiError(400, "size 参数无效")
        elif ratio_s:
            try:
                ratio = float(ratio_s)
            except ValueError:
                raise ApiError(400, "ratio 参数无效")
            if ratio <= 0:
                raise ApiError(400, "膨胀倍率必须大于 0")
            target = int(round(len(data) * ratio))
        else:
            raise ApiError(400, "需要提供 size 或 ratio")
        if target > max_target:
            raise ApiError(400, f"目标体积过大（上限 {engine.human(max_target)}）")

        os.makedirs(OUT_DIR, exist_ok=True)
        free = shutil.disk_usage(OUT_DIR).free
        if target + 64 * 1024 * 1024 > free:
            raise ApiError(400, f"磁盘剩余空间不足：目标 {engine.human(target)}，当前可用 {engine.human(free)}")
        out_path = _unique_path(name + (".gz" if fmt == "gz" else ".zip"))
        source_hash = engine.sha256(data)

        # 流式写出 + 流式回读校验：内存占用与目标体积无关
        t0 = time.perf_counter()
        try:
            with open(out_path, "wb") as fh:
                if fmt == "gz":
                    total, count = engine.write_gz(data, target, fh)
                    detail = f"gzip · 1 个数据成员 + {count} 个空成员"
                    extra = {"members": count}
                else:
                    total, pad = engine.write_zip(data, name, target, fh)
                    detail = f"zip · 前缀膨胀区 {engine.human(pad)}"
                    extra = {"padBytes": pad}
            verified = engine.verify_file(out_path, fmt, source_hash)
        except Exception:
            try:
                os.remove(out_path)
            except OSError:
                pass
            raise
        elapsed_ms = (time.perf_counter() - t0) * 1000.0

        infinite = len(data) == 0
        ratio_value = None if infinite else total / len(data)
        job_id = _new_id()
        job = {
            "id": job_id,
            "kind": "compress",
            "format": fmt,
            "sourceName": name,
            "sourceSize": len(data),
            "outputName": os.path.basename(out_path),
            "outputSize": total,
            "ratio": ratio_value,
            "infinite": infinite,
            "detail": detail,
            "elapsedMs": round(elapsed_ms, 1),
            "verified": verified,
            "sha256": source_hash,
            "savedPath": out_path,
            "savedRel": "output/" + os.path.basename(out_path),
            "downloadUrl": f"/api/download/{job_id}",
            "time": time.strftime("%H:%M:%S"),
            **extra,
        }
        _add_job(job)
        ratio_text = "∞" if infinite else f"{ratio_value:,.1f}x"
        print(f"[compress] {name}  {engine.human(len(data))} -> {engine.human(total)}  "
              f"({ratio_text}, {detail})  verified={verified}")
        self._send_json(200, {"ok": True, "job": job})

    def _handle_decompress(self, q1) -> None:
        try:
            length = int(self.headers.get("Content-Length") or 0)
        except ValueError:
            length = 0
        if length <= 0:
            raise ApiError(400, "文件是空的")
        max_upload = self._max_upload()
        if length > max_upload:
            raise ApiError(413, f"文件太大（{engine.human(length)}），上限 {engine.human(max_upload)}")

        name = _safe_name(q1("name", "archive"))
        lower = name.lower()
        if lower.endswith(".gz"):
            out_name = name[:-3]
        elif lower.endswith(".zip"):
            out_name = name[:-4]
        else:
            out_name = name + ".restored"
        out_name = _safe_name(out_name, "restored.bin")

        os.makedirs(OUT_DIR, exist_ok=True)
        tmp_path = os.path.join(OUT_DIR, f".upload-{os.getpid()}-{time.time_ns()}.tmp")
        out_path = _unique_path(out_name)
        try:
            # 上传内容先流式落盘，再用标准解码器流式解压，512 MiB 的包也不会吃内存
            with open(tmp_path, "wb") as fh:
                remaining = length
                while remaining > 0:
                    chunk = self.rfile.read(min(remaining, 1 << 20))
                    if not chunk:
                        break
                    fh.write(chunk)
                    remaining -= len(chunk)
            t0 = time.perf_counter()
            try:
                fmt, out_size, inner, digest = engine.decode_file(tmp_path, out_path)
            except Exception:
                raise ApiError(400, "不是有效的 gzip / zip 文件，无法解压")
            elapsed_ms = (time.perf_counter() - t0) * 1000.0
        finally:
            try:
                os.remove(tmp_path)
            except OSError:
                pass

        preview = None
        if 0 < out_size <= 65536:
            with open(out_path, "rb") as f:
                preview = _text_preview(f.read())

        job_id = _new_id()
        job = {
            "id": job_id,
            "kind": "decompress",
            "format": fmt,
            "sourceName": name,
            "archiveSize": length,
            "outputName": os.path.basename(out_path),
            "outputSize": out_size,
            "innerName": inner,
            "sha256": digest,
            "preview": preview,
            "elapsedMs": round(elapsed_ms, 1),
            "savedPath": out_path,
            "savedRel": "output/" + os.path.basename(out_path),
            "downloadUrl": f"/api/download/{job_id}",
            "time": time.strftime("%H:%M:%S"),
        }
        _add_job(job)
        print(f"[decompress] {name}  {engine.human(length)} -> {engine.human(out_size)}  ({fmt})")
        self._send_json(200, {"ok": True, "job": job})

    def _handle_config(self) -> None:
        """前端「解锁上限」：运行时调整目标体积上限，并同步解压上传上限。"""
        raw = self._read_body(64 * 1024)
        try:
            payload = json.loads(raw or b"{}")
        except Exception:
            raise ApiError(400, "请求格式无效")
        try:
            new_max = int(payload.get("maxTarget", 0))
        except (TypeError, ValueError):
            raise ApiError(400, "maxTarget 参数无效")

        hard_max = self._hard_max_target()
        if new_max < MIN_TARGET:
            raise ApiError(400, f"上限不能小于 {engine.human(MIN_TARGET)}")
        if new_max > hard_max:
            raise ApiError(400, f"最高只能解锁到 {engine.human(hard_max)}")

        os.makedirs(OUT_DIR, exist_ok=True)
        free = shutil.disk_usage(OUT_DIR).free
        need = new_max * 2 + 256 * 1024 * 1024
        if free < need:
            raise ApiError(400, f"磁盘剩余空间不足：解锁到 {engine.human(new_max)} 至少需要 {engine.human(need)} 可用（当前 {engine.human(free)}）")

        self.server.max_target = new_max
        self.server.max_upload = max(MAX_UPLOAD, new_max)
        print(f"[config] 目标上限 -> {engine.human(new_max)}（1 字节源文件最高 {new_max:,}×）")
        self._send_json(200, {
            "ok": True,
            "maxTarget": new_max,
            "maxUpload": self.server.max_upload,
            "defaultMaxTarget": MAX_TARGET,
            "hardMaxTarget": hard_max,
            "freeDisk": free,
        })

    def _handle_reveal(self) -> None:
        raw = self._read_body()
        try:
            payload = json.loads(raw or b"{}")
        except Exception:
            payload = {}
        job_id = payload.get("id") or ""
        job = _find_job(job_id) if job_id else None
        target_path = job["savedPath"] if job and os.path.exists(job["savedPath"]) else OUT_DIR
        os.makedirs(OUT_DIR, exist_ok=True)
        try:
            _reveal_in_folder(target_path)
        except Exception as exc:
            raise ApiError(500, f"无法打开文件夹：{exc}")
        self._send_json(200, {"ok": True, "path": target_path})


class Server(ThreadingHTTPServer):
    daemon_threads = True
    max_target = MAX_TARGET
    max_upload = MAX_UPLOAD
    hard_max_target = HARD_MAX_TARGET
    if os.name == "nt":
        allow_reuse_address = False


# --------------------------------------------------------------------------
# 入口
# --------------------------------------------------------------------------

def main(argv: list[str] | None = None) -> int:
    # 以 --noconsole / .app 方式打包时 stdout/stderr 可能为 None
    if sys.stdout is None:
        sys.stdout = open(os.devnull, "w", encoding="utf-8")
    if sys.stderr is None:
        sys.stderr = open(os.devnull, "w", encoding="utf-8")
    for stream in (sys.stdout, sys.stderr):
        try:
            stream.reconfigure(encoding="utf-8", errors="replace")
        except Exception:
            pass

    parser = argparse.ArgumentParser(description="BloatCodec 本地 Web 应用")
    parser.add_argument("--port", type=int, default=8765, help="起始端口（被占用时自动顺延）")
    parser.add_argument("--no-browser", action="store_true", help="不自动打开浏览器")
    parser.add_argument("--max-target", type=engine.parse_size, default=MAX_TARGET,
                        help="目标体积上限，如 512M、2G（默认 512M；1 字节源文件最高倍率 = 该值）")
    args = parser.parse_args(argv)

    os.makedirs(OUT_DIR, exist_ok=True)

    port = args.port
    httpd: Server | None = None
    for _ in range(40):
        try:
            httpd = Server(("127.0.0.1", port), Handler)
            break
        except OSError:
            port += 1
    if httpd is None:
        print("启动失败：找不到可用端口")
        return 1

    httpd.max_target = max(MIN_TARGET, args.max_target)
    httpd.max_upload = max(MAX_UPLOAD, httpd.max_target)
    httpd.hard_max_target = max(HARD_MAX_TARGET, httpd.max_target)

    url = f"http://127.0.0.1:{port}/"
    print(f"BloatCodec {engine.VERSION} 已启动：{url}")
    print(f"输出目录：{OUT_DIR}")
    print(f"目标上限：{engine.human(httpd.max_target)}（1 字节源文件最高 {httpd.max_target:,}×；0 字节源文件 ∞）")
    print(f"前端可解锁至：{engine.human(httpd.hard_max_target)}（POST /api/config）")
    print("按 Ctrl+C 停止服务")
    if not args.no_browser:
        threading.Timer(0.7, lambda: webbrowser.open(url)).start()
    try:
        httpd.serve_forever()
    except KeyboardInterrupt:
        print("\n已停止")
    finally:
        httpd.server_close()
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
