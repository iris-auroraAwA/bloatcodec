"""
BloatCodec 桌面应用（Python 版 2.1.3）
=====================================
引擎只用 Python 标准库；界面由原生桌面窗口承载：Windows 使用内嵌 WebView2，
macOS 使用 WKWebView（pywebview），窗口属于 BloatCodec 进程自己，不启动浏览器。
前端页面在 web/ 目录下（与 Rust 版共享同一份前端），压缩 / 解压复用 bloatcodec.py。

2.1.3：改为真正的原生应用窗口（不再调用 Edge/Chrome/Safari）；关闭窗口即停止本地服务。
--browser 可显式改用默认浏览器标签页，--no-browser 只启动本地服务。
Python 版版本号与 Rust 版统一为 2.1.3。

    python app.py            # 启动原生桌面窗口（需要 pywebview）
    python app.py --browser  # 显式在默认浏览器标签页中打开
    python app.py --no-browser --port 8765
"""

from __future__ import annotations

import argparse
import hashlib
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

# 前端页面：打包版在 RES_DIR/web；源码运行时优先 python/web，其次仓库根目录的 web/
_web_candidates = [
    os.path.join(RES_DIR, "web"),
    os.path.abspath(os.path.join(RES_DIR, "..", "web")),
]
WEB_DIR = next((p for p in _web_candidates if os.path.isdir(p)), _web_candidates[-1])
OUT_DIR = os.path.join(DATA_DIR, "output")

DISK_RESERVE = 256 * 1024 * 1024     # 流式上传 / 压缩期间预留的磁盘安全余量
MAX_JOBS = 40

STATIC_TYPES = {
    ".html": "text/html; charset=utf-8",
    ".css": "text/css; charset=utf-8",
    ".js": "application/javascript; charset=utf-8",
    ".svg": "image/svg+xml",
    ".png": "image/png",
    ".ico": "image/x-icon",
    ".webmanifest": "application/manifest+json; charset=utf-8",
}

_BAD_CHARS = re.compile(r'[<>:"/\\|?*\x00-\x1f]')

_jobs: list[dict] = []
_jobs_lock = threading.Lock()
_counter = 0
NATIVE_WINDOW = False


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


def _downloads_dir() -> str:
    env_dl = os.environ.get("BLOATCODEC_DOWNLOADS", "").strip()
    if env_dl:
        return os.path.abspath(os.path.expanduser(env_dl))
    return os.path.join(os.path.expanduser("~"), "Downloads")


def _unique_dest(directory: str, name: str) -> str:
    base, ext = os.path.splitext(name)
    candidate = os.path.join(directory, name)
    i = 2
    while os.path.exists(candidate):
        candidate = os.path.join(directory, f"{base} ({i}){ext}")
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


def _disk_free() -> int:
    return shutil.disk_usage(OUT_DIR).free


def _upload_limit(free: int) -> int:
    """单次上传上限：只受磁盘剩余空间限制（留出安全余量），没有固定上限。"""
    return max(0, free - DISK_RESERVE)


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
    server_version = f"BloatCodec/{engine.APP_VERSION}"

    def log_message(self, fmt: str, *args) -> None:  # 静默默认访问日志
        pass

    # -- 基础响应 ---------------------------------------------------------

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

    def _content_length(self) -> int:
        try:
            length = int(self.headers.get("Content-Length") or 0)
        except ValueError:
            length = 0
        return max(0, length)

    def _read_body(self, limit: int) -> bytes:
        length = self._content_length()
        if length > limit:
            raise ApiError(413, f"请求体太大（{engine.human(length)}），上限 {engine.human(limit)}")
        chunks: list[bytes] = []
        remaining = length
        while remaining > 0:
            chunk = self.rfile.read(min(remaining, 1 << 20))
            if not chunk:
                break
            chunks.append(chunk)
            remaining -= len(chunk)
        return b"".join(chunks)

    def _stream_body_to_file(self, path: str, length: int, hasher=None) -> int:
        """把请求体流式写入文件（可选同步更新 hasher），返回写入字节数。"""
        written = 0
        with open(path, "wb") as fh:
            remaining = length
            while remaining > 0:
                chunk = self.rfile.read(min(remaining, 1 << 20))
                if not chunk:
                    break
                fh.write(chunk)
                if hasher is not None:
                    hasher.update(chunk)
                written += len(chunk)
                remaining -= len(chunk)
        if remaining > 0:
            raise ApiError(400, "上传中断")
        return written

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
            free = _disk_free()
            limit = _upload_limit(free)
            self._send_json(200, {
                "ok": True,
                "version": engine.APP_VERSION,
                "algorithm": engine.ALGO_VERSION,
                "engine": "python",
                "nativeWindow": NATIVE_WINDOW,
                "outDir": OUT_DIR,
                "maxUpload": limit,
                "maxSource": limit // 2,
                "freeDisk": free,
                "reserve": DISK_RESERVE,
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

        # 静态资源（含 icon.png / favicon.ico / manifest.webmanifest）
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
        elif path == "/api/save":
            self._handle_save()
        elif path == "/api/clear":
            with _jobs_lock:
                _jobs.clear()
            self._send_json(200, {"ok": True})
        elif path == "/api/shutdown":
            self._send_json(200, {"ok": True})
            def _shutdown():
                _close_native_window()
                self.server.shutdown()
                force = threading.Timer(1.5, lambda: os._exit(0))
                force.daemon = True
                force.start()
            timer = threading.Timer(0.25, _shutdown)
            timer.daemon = True
            timer.start()
        else:
            raise ApiError(404, "接口不存在")

    def _handle_compress(self, q1) -> None:
        length = self._content_length()
        fmt = q1("format", "gz").lower()
        if fmt not in ("gz", "zip"):
            raise ApiError(400, "format 只能是 gz 或 zip")
        name = _safe_name(q1("name", "file.bin"))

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
            if not (ratio > 0) or ratio == float("inf"):
                raise ApiError(400, "膨胀倍率必须大于 0")
            target = int(round(length * ratio))
        else:
            raise ApiError(400, "需要提供 size 或 ratio")
        if target < 0:
            raise ApiError(400, "size 参数无效")

        os.makedirs(OUT_DIR, exist_ok=True)
        free = _disk_free()
        # 体积与倍率没有固定上限，只受磁盘剩余空间约束：
        # 峰值磁盘占用 = 上传的源文件临时副本 + 输出文件（最坏情况约 源大小 + 目标）
        need = length * 2 + target + DISK_RESERVE
        if need > free:
            raise ApiError(
                400,
                f"磁盘剩余空间不足：源文件 {engine.human(length)} + 目标 {engine.human(target)} "
                f"至少需要 {engine.human(need)} 可用（当前 {engine.human(free)}）",
            )

        # 上传内容流式落临时文件（不读进内存），同时计算源文件 SHA-256：任意大小的源文件都能处理
        tmp_path = os.path.join(OUT_DIR, f".upload-{os.getpid()}-{time.time_ns()}.tmp")
        try:
            hasher = hashlib.sha256()
            try:
                self._stream_body_to_file(tmp_path, length, hasher)
            except ApiError:
                raise
            except OSError as exc:
                raise ApiError(400, f"上传失败：{exc}")
            source_hash = hasher.hexdigest()

            out_path = _unique_path(name + (".gz" if fmt == "gz" else ".zip"))
            t0 = time.perf_counter()
            try:
                if fmt == "gz":
                    with open(out_path, "wb") as fh:
                        total, count, _, _ = engine.write_gz_file(
                            tmp_path, target, fh, known_sha=source_hash)
                    detail = f"gzip · 1 个数据成员 + {count} 个空成员"
                    extra = {"members": count}
                else:
                    with open(out_path, "w+b") as fh:
                        total, pad, _, _ = engine.write_zip_file(tmp_path, name, target, fh)
                    detail = f"zip · 前缀膨胀区 {engine.human(pad)}"
                    extra = {"padBytes": pad}
                verified = engine.verify_file(out_path, fmt, source_hash)
            except Exception as exc:
                try:
                    os.remove(out_path)
                except OSError:
                    pass
                raise ApiError(500, f"写入失败：{exc}")
            elapsed_ms = (time.perf_counter() - t0) * 1000.0
        finally:
            try:
                os.remove(tmp_path)
            except OSError:
                pass

        infinite = length == 0
        ratio_value = None if infinite else total / length
        job_id = _new_id()
        job = {
            "id": job_id,
            "kind": "compress",
            "format": fmt,
            "sourceName": name,
            "sourceSize": length,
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
        print(f"[compress] {name}  {engine.human(length)} -> {engine.human(total)}  "
              f"({ratio_text}, {detail})  verified={verified}")
        self._send_json(200, {"ok": True, "job": job})

    def _handle_decompress(self, q1) -> None:
        length = self._content_length()
        if length <= 0:
            raise ApiError(400, "文件是空的")
        os.makedirs(OUT_DIR, exist_ok=True)
        free = _disk_free()
        max_upload = _upload_limit(free)
        if length > max_upload:
            raise ApiError(
                413,
                f"文件太大（{engine.human(length)}），上限 {engine.human(max_upload)}（磁盘可用 {engine.human(free)}）",
            )

        name = _safe_name(q1("name", "archive"))
        lower = name.lower()
        if lower.endswith(".gz"):
            out_name = name[:-3]
        elif lower.endswith(".zip"):
            out_name = name[:-4]
        else:
            out_name = name + ".restored"
        out_name = _safe_name(out_name, "restored.bin")

        tmp_path = os.path.join(OUT_DIR, f".upload-{os.getpid()}-{time.time_ns()}.tmp")
        out_path = _unique_path(out_name)
        try:
            # 上传内容先流式落盘，再用标准解码器流式解压：归档再大也不占内存
            try:
                self._stream_body_to_file(tmp_path, length)
            except ApiError:
                raise
            except OSError as exc:
                raise ApiError(400, f"上传失败：{exc}")
            t0 = time.perf_counter()
            try:
                fmt, out_size, inner, digest = engine.decode_file(tmp_path, out_path)
            except Exception:
                try:
                    os.remove(out_path)
                except OSError:
                    pass
                if _disk_free() < 64 * 1024 * 1024:
                    raise ApiError(400, "磁盘剩余空间不足，无法解压还原")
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

    def _handle_reveal(self) -> None:
        raw = self._read_body(1024 * 1024)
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


    def _handle_save(self) -> None:
        raw = self._read_body(1024 * 1024)
        try:
            payload = json.loads(raw or b"{}")
        except Exception:
            payload = {}
        job_id = payload.get("id") or ""
        job = _find_job(job_id) if job_id else None
        if not job:
            raise ApiError(404, "记录不存在或已过期")
        saved = job.get("savedPath") or ""
        if not os.path.isfile(saved):
            raise ApiError(404, "输出文件不存在或已被移动")
        dest_dir = _downloads_dir()
        try:
            os.makedirs(dest_dir, exist_ok=True)
            dest = _unique_dest(dest_dir, job.get("outputName") or "download")
            shutil.copy2(saved, dest)
        except OSError as exc:
            raise ApiError(500, f"保存失败：{exc}")
        self._send_json(200, {"ok": True, "path": dest, "name": os.path.basename(dest)})


class Server(ThreadingHTTPServer):
    daemon_threads = True
    block_on_close = False
    if os.name == "nt":
        allow_reuse_address = False


# --------------------------------------------------------------------------
# 原生桌面窗口（pywebview：Windows 内嵌 WebView2 / macOS WKWebView）
# --------------------------------------------------------------------------

_native_lock = threading.Lock()
_native_window = None
_native_mode = False


def _close_native_window() -> None:
    """由“退出”接口调用：销毁原生窗口，让 webview.start() 返回。"""
    win = _native_window
    if win is not None:
        try:
            win.destroy()
        except Exception:
            pass


def _run_native_window(url: str) -> int:
    """在主线程运行原生应用窗口，直到用户关闭窗口。不启动任何浏览器。"""
    global _native_window
    try:
        import webview  # pywebview
    except Exception as exc:  # pragma: no cover
        print(f"无法加载原生窗口组件 pywebview：{exc}")
        print("请先安装：pip install pywebview；或显式使用 --browser 在浏览器中打开。")
        return 1

    icon = None
    ico = os.path.join(WEB_DIR, "favicon.ico")
    if os.name == "nt" and os.path.isfile(ico):
        icon = ico
    win = webview.create_window(
        "BloatCodec",
        url,
        width=1180,
        height=860,
        min_size=(900, 620),
        background_color="#f4f4f1",
        text_select=True,
        confirm_close=False,
    )
    with _native_lock:
        _native_window = win
    gui = "edgechromium" if os.name == "nt" else ("cocoa" if sys.platform == "darwin" else None)
    storage = os.path.join(DATA_DIR, "webview")
    try:
        os.makedirs(storage, exist_ok=True)
    except OSError:
        storage = None
    try:
        # private_mode=False + storage_path：WebView2 数据放在应用数据目录，不污染系统
        webview.start(gui=gui, private_mode=False, storage_path=storage, icon=icon)
    finally:
        with _native_lock:
            _native_window = None
    return 0


# --------------------------------------------------------------------------
# 入口
# --------------------------------------------------------------------------

def main(argv: list[str] | None = None) -> int:
    global NATIVE_WINDOW
    if sys.stdout is None:
        sys.stdout = open(os.devnull, "w", encoding="utf-8")
    if sys.stderr is None:
        sys.stderr = open(os.devnull, "w", encoding="utf-8")
    for stream in (sys.stdout, sys.stderr):
        try:
            stream.reconfigure(encoding="utf-8", errors="replace")
        except Exception:
            pass

    parser = argparse.ArgumentParser(description="BloatCodec 桌面应用（Python 版）")
    parser.add_argument("--version", action="version",
                        version=f"BloatCodec {engine.APP_VERSION}（{engine.ALGO_VERSION} · Python）")
    parser.add_argument("--port", type=int, default=8765, help="起始端口（被占用时自动顺延）")
    parser.add_argument("--no-browser", action="store_true", help="只启动本地服务，不打开窗口/浏览器")
    parser.add_argument("--browser", action="store_true",
                        help="显式使用默认浏览器标签页打开（默认是原生桌面窗口）")
    raw_argv = list(sys.argv[1:] if argv is None else argv)
    if raw_argv and raw_argv[0] in ("serve", "gui", "web", "app"):
        raw_argv = raw_argv[1:]
    args = parser.parse_args(raw_argv)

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

    native_mode = not args.no_browser and not args.browser
    NATIVE_WINDOW = native_mode
    url = f"http://127.0.0.1:{port}/"
    print(f"BloatCodec {engine.APP_VERSION}（{engine.ALGO_VERSION} · Python）已启动：{url}")
    print(f"输出目录：{OUT_DIR}")
    print(f"前端目录：{WEB_DIR}")
    print(f"体积 / 倍率 / 源文件大小均不设上限，只受磁盘剩余空间限制（预留 {engine.human(DISK_RESERVE)}）")
    if native_mode:
        print("原生窗口模式：由 BloatCodec 进程内嵌 WebView 显示，不启动浏览器；关闭窗口即退出")
    elif args.no_browser:
        print("仅本地服务模式（--no-browser）；按 Ctrl+C 停止服务")
    else:
        print("浏览器模式（--browser）；按 Ctrl+C 停止服务")

    def _serve() -> None:
        httpd.serve_forever(poll_interval=0.25)

    if args.no_browser:
        try:
            _serve()
        except KeyboardInterrupt:
            print("\n已停止")
        finally:
            httpd.server_close()
        return 0

    threading.Thread(target=_serve, daemon=True).start()

    if args.browser:
        threading.Timer(0.25, lambda: webbrowser.open(url)).start()
        try:
            while True:
                time.sleep(3600)
        except KeyboardInterrupt:
            print("\n已停止")
        finally:
            httpd.shutdown()
            httpd.server_close()
        return 0

    # 原生桌面窗口：主线程交给 pywebview 事件循环
    rc = 1
    try:
        rc = _run_native_window(url)
    except KeyboardInterrupt:
        rc = 0
    finally:
        _close_native_window()
        httpd.shutdown()
        httpd.server_close()
    return rc


if __name__ == "__main__":
    raise SystemExit(main())
