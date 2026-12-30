//! 本地 Web 服务：只监听 127.0.0.1，前端页面内嵌在二进制里，API 与 v1 完全兼容。

use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{self, BufRead, BufReader, BufWriter, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde_json::{json, Value};
use sha2::{Digest, Sha256};

use crate::{engine, human, outln, ALGO_VERSION, APP_VERSION};

/// 流式上传 / 压缩期间预留的磁盘安全余量。
pub const DISK_RESERVE: u64 = 256 * 1024 * 1024;
pub const MAX_JOBS: usize = 40;

const INDEX_HTML: &[u8] = include_bytes!("../web/index.html");
const STYLE_CSS: &[u8] = include_bytes!("../web/style.css");
const APP_JS: &[u8] = include_bytes!("../web/app.js");
const MOTION_JS: &[u8] = include_bytes!("../web/motion.js");
const MOTION_CONTROLLER_JS: &[u8] = include_bytes!("../web/motion-controller.js");
const ICON_PNG: &[u8] = include_bytes!("../web/icon.png");
const FAVICON_ICO: &[u8] = include_bytes!("../web/favicon.ico");
const MANIFEST_JSON: &[u8] = include_bytes!("../web/manifest.webmanifest");

pub struct ServeOptions {
    pub port: u16,
    pub no_browser: bool,
    /// 默认 true：用 Edge/Chrome 的 --app 模式打开独立桌面窗口；false 则使用默认浏览器标签页。
    pub app_window: bool,
}

pub struct AppState {
    pub out_dir: PathBuf,
    jobs: Mutex<Vec<Value>>,
    counter: AtomicU64,
    /// 是否由应用自己的原生窗口（内嵌 WebView2 / WKWebView）显示界面。
    native_window: bool,
}

impl AppState {
    fn new_id(&self) -> String {
        let millis = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0);
        let n = self.counter.fetch_add(1, Ordering::Relaxed) + 1;
        format!("{:x}{:02x}", millis, n)
    }

    fn add_job(&self, job: Value) {
        let mut jobs = self.jobs.lock().unwrap_or_else(|e| e.into_inner());
        jobs.insert(0, job);
        jobs.truncate(MAX_JOBS);
    }

    fn find_job(&self, id: &str) -> Option<Value> {
        let jobs = self.jobs.lock().unwrap_or_else(|e| e.into_inner());
        jobs.iter()
            .find(|j| j.get("id").and_then(|v| v.as_str()) == Some(id))
            .cloned()
    }

    fn list_jobs(&self) -> Vec<Value> {
        self.jobs
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }
}

enum ConnError {
    Api(u16, String),
    Io,
}

impl From<io::Error> for ConnError {
    fn from(_: io::Error) -> Self {
        ConnError::Io
    }
}

fn api<T>(status: u16, msg: impl Into<String>) -> Result<T, ConnError> {
    Err(ConnError::Api(status, msg.into()))
}

fn disk_free(dir: &Path) -> u64 {
    fs2::available_space(dir).unwrap_or(0)
}

/// 单次上传上限：只受磁盘剩余空间限制（留出安全余量），源文件大小没有固定上限。
fn upload_limit(free: u64) -> u64 {
    free.saturating_sub(DISK_RESERVE)
}

// --------------------------------------------------------------------------
// 路径与系统小工具
// --------------------------------------------------------------------------

fn home_dir() -> PathBuf {
    #[cfg(windows)]
    {
        if let Some(p) = std::env::var_os("USERPROFILE") {
            return PathBuf::from(p);
        }
        if let (Some(d), Some(p)) = (std::env::var_os("HOMEDRIVE"), std::env::var_os("HOMEPATH")) {
            return PathBuf::from(d).join(p);
        }
        PathBuf::from(".")
    }
    #[cfg(not(windows))]
    {
        std::env::var_os("HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("."))
    }
}

fn downloads_dir() -> PathBuf {
    if let Ok(env_dl) = std::env::var("BLOATCODEC_DOWNLOADS") {
        let trimmed = env_dl.trim();
        if !trimmed.is_empty() {
            return PathBuf::from(trimmed);
        }
    }
    home_dir().join("Downloads")
}

fn unique_dest_path(dir: &Path, name: &str) -> PathBuf {
    let (stem, ext) = split_ext(name);
    let mut candidate = dir.join(name);
    let mut i = 2;
    while candidate.exists() {
        candidate = dir.join(format!("{} ({}){}", stem, i, ext));
        i += 1;
    }
    candidate
}

/// 数据目录：`BLOATCODEC_DATA` 环境变量 > macOS .app 包内用 ~/BloatCodec > 可执行文件所在目录。
pub fn data_dir() -> PathBuf {
    if let Ok(env_data) = std::env::var("BLOATCODEC_DATA") {
        let trimmed = env_data.trim();
        if !trimmed.is_empty() {
            let p = PathBuf::from(trimmed);
            return if p.is_absolute() {
                p
            } else {
                std::env::current_dir().unwrap_or_default().join(p)
            };
        }
    }
    let exe = std::env::current_exe().unwrap_or_default();
    let norm = exe.to_string_lossy().replace('\\', "/");
    if norm.contains(".app/Contents/") {
        return home_dir().join("BloatCodec");
    }
    exe.parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from("."))
}

fn open_browser(url: &str) {
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let _ = std::process::Command::new("rundll32")
            .args(["url.dll,FileProtocolHandler", url])
            .creation_flags(CREATE_NO_WINDOW)
            .spawn();
    }
    #[cfg(target_os = "macos")]
    {
        let _ = std::process::Command::new("open").arg(url).spawn();
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let _ = std::process::Command::new("xdg-open").arg(url).spawn();
    }
}

pub fn reveal_in_folder(path: &Path) -> io::Result<()> {
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        let p = path.to_string_lossy().replace('/', "\\");
        let mut cmd = std::process::Command::new("explorer.exe");
        cmd.raw_arg(format!("/select,\"{}\"", p));
        cmd.spawn()?;
        Ok(())
    }
    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("open")
            .arg("-R")
            .arg(path)
            .spawn()
            .map(|_| ())
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let dir = path.parent().unwrap_or(path);
        std::process::Command::new("xdg-open")
            .arg(dir)
            .spawn()
            .map(|_| ())
    }
}

// --------------------------------------------------------------------------
// 文本小工具
// --------------------------------------------------------------------------

fn split_ext(name: &str) -> (&str, &str) {
    match name.rfind('.') {
        Some(pos) if pos > 0 => (&name[..pos], &name[pos..]),
        _ => (name, ""),
    }
}

fn safe_name(name: &str, fallback: &str) -> String {
    let normalized = name.replace('\\', "/");
    let base = normalized.rsplit('/').next().unwrap_or("").trim();
    let cleaned: String = base
        .chars()
        .map(|c| {
            if c.is_control() || matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*') {
                '_'
            } else {
                c
            }
        })
        .collect();
    let trimmed = cleaned.trim_matches(|c| c == '.' || c == ' ');
    let mut result = if trimmed.is_empty() {
        fallback.to_string()
    } else {
        trimmed.to_string()
    };
    if result.chars().count() > 120 {
        let (root, ext) = split_ext(&result);
        let keep = 120usize.saturating_sub(ext.chars().count()).max(1);
        let root: String = root.chars().take(keep).collect();
        result = format!("{}{}", root, ext);
    }
    result
}

fn unique_path(out_dir: &Path, name: &str) -> PathBuf {
    let candidate = out_dir.join(name);
    if !candidate.exists() {
        return candidate;
    }
    let (base, ext) = split_ext(name);
    let mut i = 2u64;
    loop {
        let cand = out_dir.join(format!("{} ({}){}", base, i, ext));
        if !cand.exists() {
            return cand;
        }
        i += 1;
    }
}

fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

fn percent_decode(s: &str, plus_as_space: bool) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0usize;
    while i < bytes.len() {
        match bytes[i] {
            b'%' if i + 2 < bytes.len() => {
                if let (Some(h), Some(l)) = (hex_val(bytes[i + 1]), hex_val(bytes[i + 2])) {
                    out.push((h << 4) | l);
                    i += 3;
                    continue;
                }
                out.push(b'%');
                i += 1;
            }
            b'+' if plus_as_space => {
                out.push(b' ');
                i += 1;
            }
            b => {
                out.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// RFC 3986 百分号编码（用于 Content-Disposition 的 filename*）。
fn percent_encode(s: &str) -> String {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let mut out = String::with_capacity(s.len() * 3);
    for &b in s.as_bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push('%');
            out.push(HEX[(b >> 4) as usize] as char);
            out.push(HEX[(b & 0x0f) as usize] as char);
        }
    }
    out
}

fn parse_query(query: &str) -> HashMap<String, String> {
    let mut map = HashMap::new();
    for pair in query.split('&') {
        if pair.is_empty() {
            continue;
        }
        let (k, v) = pair.split_once('=').unwrap_or((pair, ""));
        map.entry(percent_decode(k, true))
            .or_insert_with(|| percent_decode(v, true));
    }
    map
}

fn q1<'a>(query: &'a HashMap<String, String>, key: &str, default: &'a str) -> &'a str {
    query.get(key).map(String::as_str).unwrap_or(default)
}

fn text_preview(data: &[u8]) -> Option<String> {
    if data.is_empty() || data.len() > 65536 {
        return None;
    }
    if data[..data.len().min(4096)].contains(&0) {
        return None;
    }
    let text = std::str::from_utf8(data).ok()?;
    let sample: Vec<char> = text.chars().take(2000).collect();
    if sample.is_empty() {
        return None;
    }
    let printable = sample
        .iter()
        .filter(|c| !c.is_control() || matches!(c, '\n' | '\r' | '\t'))
        .count();
    if (printable as f64) / (sample.len() as f64) < 0.92 {
        return None;
    }
    Some(text.chars().take(1200).collect())
}

// --------------------------------------------------------------------------
// HTTP 基础
// --------------------------------------------------------------------------

fn reason_phrase(status: u16) -> &'static str {
    match status {
        200 => "OK",
        204 => "No Content",
        400 => "Bad Request",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        413 => "Payload Too Large",
        431 => "Request Header Fields Too Large",
        500 => "Internal Server Error",
        _ => "OK",
    }
}

fn respond_json(w: &mut TcpStream, status: u16, payload: &Value) -> io::Result<()> {
    let body = serde_json::to_vec(payload).unwrap_or_else(|_| b"{}".to_vec());
    let head = format!(
        "HTTP/1.1 {} {}\r\nContent-Type: application/json; charset=utf-8\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n",
        status,
        reason_phrase(status),
        body.len()
    );
    w.write_all(head.as_bytes())?;
    w.write_all(&body)?;
    w.flush()
}


fn read_body(
    reader: &mut BufReader<TcpStream>,
    writer: &mut TcpStream,
    content_length: Option<u64>,
    expect_continue: bool,
    limit: u64,
) -> Result<Vec<u8>, ConnError> {
    let length = content_length.unwrap_or(0);
    if length > limit {
        return api(
            413,
            format!("文件太大（{}），上限 {}", human(length), human(limit)),
        );
    }
    if expect_continue && length > 0 {
        writer.write_all(b"HTTP/1.1 100 Continue\r\n\r\n")?;
        writer.flush()?;
    }
    let mut buf: Vec<u8> = Vec::new();
    buf.try_reserve_exact(length as usize)
        .map_err(|_| ConnError::Api(500, "内存不足".to_string()))?;
    let mut remaining = length;
    let mut chunk = vec![0u8; 256 * 1024];
    while remaining > 0 {
        let want = remaining.min(chunk.len() as u64) as usize;
        let n = reader.read(&mut chunk[..want])?;
        if n == 0 {
            break;
        }
        buf.extend_from_slice(&chunk[..n]);
        remaining -= n as u64;
    }
    if remaining > 0 {
        return api(400, "请求体不完整");
    }
    Ok(buf)
}

// --------------------------------------------------------------------------
// 路由
// --------------------------------------------------------------------------

fn handle_conn(stream: TcpStream, state: Arc<AppState>) -> io::Result<()> {
    stream.set_nodelay(true).ok();
    let mut writer = stream.try_clone()?;
    let mut reader = BufReader::with_capacity(64 * 1024, stream);

    let mut head: Vec<u8> = Vec::with_capacity(2048);
    let mut line: Vec<u8> = Vec::new();
    loop {
        line.clear();
        let n = reader.read_until(b'\n', &mut line)?;
        if n == 0 {
            return Ok(());
        }
        head.extend_from_slice(&line);
        if head.len() > 128 * 1024 {
            let _ = respond_json(
                &mut writer,
                431,
                &json!({"ok": false, "error": "请求头过大"}),
            );
            return Ok(());
        }
        if head.ends_with(b"\r\n\r\n") || head.ends_with(b"\n\n") {
            break;
        }
    }

    let head_str = String::from_utf8_lossy(&head);
    let mut lines = head_str.lines();
    let req_line = lines.next().unwrap_or("").trim();
    let mut parts = req_line.split_whitespace();
    let method = parts.next().unwrap_or("").to_ascii_uppercase();
    let target = parts.next().unwrap_or("/").to_string();

    let mut content_length: Option<u64> = None;
    let mut expect_continue = false;
    for l in lines {
        if let Some((k, v)) = l.split_once(':') {
            let k = k.trim().to_ascii_lowercase();
            let v = v.trim();
            if k == "content-length" {
                content_length = v.parse::<u64>().ok();
            } else if k == "expect" && v.eq_ignore_ascii_case("100-continue") {
                expect_continue = true;
            }
        }
    }

    let result = route(
        &mut reader,
        &mut writer,
        &state,
        &method,
        &target,
        content_length,
        expect_continue,
    );
    match result {
        Ok(()) => {}
        Err(ConnError::Api(status, msg)) => {
            let _ = respond_json(&mut writer, status, &json!({"ok": false, "error": msg}));
        }
        Err(ConnError::Io) => {}
    }
    Ok(())
}

fn route(
    reader: &mut BufReader<TcpStream>,
    writer: &mut TcpStream,
    state: &Arc<AppState>,
    method: &str,
    target: &str,
    content_length: Option<u64>,
    expect_continue: bool,
) -> Result<(), ConnError> {
    let (path, query_str) = match target.split_once('?') {
        Some((p, q)) => (p, q),
        None => (target, ""),
    };
    let query = parse_query(query_str);

    match method {
        "GET" => {
            if path == "/api/status" {
                let free = disk_free(&state.out_dir);
                let limit = upload_limit(free);
                let payload = json!({
                    "ok": true,
                    "version": APP_VERSION,
                    "algorithm": ALGO_VERSION,
                    "engine": "rust",
                    "nativeWindow": state.native_window,
                    "outDir": state.out_dir.to_string_lossy(),
                    "maxUpload": limit,
                    "maxSource": limit / 2,
                    "freeDisk": free,
                    "reserve": DISK_RESERVE,
                });
                respond_json(writer, 200, &payload)?;
                return Ok(());
            }
            if path == "/api/jobs" {
                respond_json(writer, 200, &json!({"ok": true, "jobs": state.list_jobs()}))?;
                return Ok(());
            }
            if let Some(rest) = path.strip_prefix("/api/download/") {
                let job_id = percent_decode(rest, false);
                let Some(job) = state.find_job(&job_id) else {
                    return api(404, "记录不存在或已过期");
                };
                let saved = job.get("savedPath").and_then(|v| v.as_str()).unwrap_or("");
                let name = job
                    .get("outputName")
                    .and_then(|v| v.as_str())
                    .unwrap_or("download");
                serve_download(writer, Path::new(saved), name)?;
                return Ok(());
            }
            return serve_static(writer, path);
        }
        "POST" => match path {
            "/api/compress" => {
                handle_compress(reader, writer, state, &query, content_length, expect_continue)
            }
            "/api/decompress" => {
                handle_decompress(reader, writer, state, &query, content_length, expect_continue)
            }
            "/api/reveal" => handle_reveal(reader, writer, state, content_length, expect_continue),
            "/api/save" => handle_save(reader, writer, state, content_length, expect_continue),
            "/api/clear" => {
                state.jobs.lock().unwrap_or_else(|e| e.into_inner()).clear();
                respond_json(writer, 200, &json!({"ok": true}))?;
                Ok(())
            }
            "/api/shutdown" => {
                respond_json(writer, 200, &json!({"ok": true}))?;
                let _ = writer.flush();
                thread::spawn(|| {
                    thread::sleep(Duration::from_millis(250));
                    std::process::exit(0);
                });
                Ok(())
            }
            _ => api(404, "接口不存在"),
        },
        _ => api(405, "不支持的请求方法"),
    }
}

fn serve_static(w: &mut TcpStream, path: &str) -> Result<(), ConnError> {
    let (body, ctype): (&[u8], &str) = match path {
        "/" | "/index.html" => (INDEX_HTML, "text/html; charset=utf-8"),
        "/style.css" => (STYLE_CSS, "text/css; charset=utf-8"),
        "/app.js" => (APP_JS, "application/javascript; charset=utf-8"),
        "/motion.js" => (MOTION_JS, "application/javascript; charset=utf-8"),
        "/motion-controller.js" => (MOTION_CONTROLLER_JS, "application/javascript; charset=utf-8"),
        "/icon.png" => (ICON_PNG, "image/png"),
        "/favicon.ico" => (FAVICON_ICO, "image/x-icon"),
        "/manifest.webmanifest" => (MANIFEST_JSON, "application/manifest+json; charset=utf-8"),
        _ => return api(404, "页面不存在"),
    };
    let head = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: {}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n",
        ctype,
        body.len()
    );
    w.write_all(head.as_bytes())?;
    w.write_all(body)?;
    w.flush()?;
    Ok(())
}

fn serve_download(w: &mut TcpStream, path: &Path, download_name: &str) -> Result<(), ConnError> {
    let mut f = match File::open(path) {
        Ok(f) => f,
        Err(_) => return api(404, "文件不存在"),
    };
    let size = f.metadata().map(|m| m.len()).unwrap_or(0);
    let ascii: String = download_name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | ' ' | '-') {
                c
            } else {
                '_'
            }
        })
        .collect();
    let ascii = if ascii.is_empty() {
        "download".to_string()
    } else {
        ascii
    };
    let quoted = percent_encode(download_name);
    let head = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: application/octet-stream\r\nContent-Disposition: attachment; filename=\"{}\"; filename*=UTF-8''{}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n",
        ascii, quoted, size
    );
    w.write_all(head.as_bytes())?;
    let mut buf = vec![0u8; 1 << 20];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        w.write_all(&buf[..n])?;
    }
    w.flush()?;
    Ok(())
}

// --------------------------------------------------------------------------
// API 实现
// --------------------------------------------------------------------------

fn handle_compress(
    reader: &mut BufReader<TcpStream>,
    writer: &mut TcpStream,
    state: &Arc<AppState>,
    query: &HashMap<String, String>,
    content_length: Option<u64>,
    expect_continue: bool,
) -> Result<(), ConnError> {
    let length = content_length.unwrap_or(0);
    let fmt = q1(query, "format", "gz").to_lowercase();
    if fmt != "gz" && fmt != "zip" {
        return api(400, "format 只能是 gz 或 zip");
    }
    let name = safe_name(q1(query, "name", "file.bin"), "file.bin");

    let size_s = q1(query, "size", "");
    let ratio_s = q1(query, "ratio", "");
    let target: u64 = if !size_s.is_empty() {
        let v: f64 = size_s
            .trim()
            .parse()
            .map_err(|_| ConnError::Api(400, "size 参数无效".to_string()))?;
        if !v.is_finite() || v < 0.0 {
            return api(400, "size 参数无效");
        }
        v as u64
    } else if !ratio_s.is_empty() {
        let ratio: f64 = ratio_s
            .trim()
            .parse()
            .map_err(|_| ConnError::Api(400, "ratio 参数无效".to_string()))?;
        if !(ratio > 0.0) || !ratio.is_finite() {
            return api(400, "膨胀倍率必须大于 0");
        }
        ((length as f64) * ratio).round() as u64
    } else {
        return api(400, "需要提供 size 或 ratio");
    };
    fs::create_dir_all(&state.out_dir)?;
    let free = disk_free(&state.out_dir);
    // 体积与倍率没有固定上限，只受磁盘剩余空间约束：
    // 峰值磁盘占用 = 上传的源文件临时副本 + 输出文件（最坏情况约 源大小 + 目标）
    let need = length
        .saturating_mul(2)
        .saturating_add(target)
        .saturating_add(DISK_RESERVE);
    if need > free {
        return api(
            400,
            format!(
                "磁盘剩余空间不足：源文件 {} + 目标 {} 至少需要 {} 可用（当前 {}）",
                human(length),
                human(target),
                human(need),
                human(free)
            ),
        );
    }
    if expect_continue && length > 0 {
        writer.write_all(b"HTTP/1.1 100 Continue\r\n\r\n")?;
        writer.flush()?;
    }

    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let tmp_path = state
        .out_dir
        .join(format!(".upload-{}-{}.tmp", std::process::id(), nanos));

    // 上传内容流式落临时文件（不读进内存），同时计算源文件 SHA-256：任意大小的源文件都能处理
    let mut hasher = Sha256::new();
    let save_result = (|| -> io::Result<()> {
        let mut fh = BufWriter::with_capacity(1 << 20, File::create(&tmp_path)?);
        let mut remaining = length;
        let mut chunk = vec![0u8; 256 * 1024];
        while remaining > 0 {
            let want = remaining.min(chunk.len() as u64) as usize;
            let n = reader.read(&mut chunk[..want])?;
            if n == 0 {
                break;
            }
            fh.write_all(&chunk[..n])?;
            hasher.update(&chunk[..n]);
            remaining -= n as u64;
        }
        fh.flush()?;
        if remaining > 0 {
            return Err(io::Error::new(io::ErrorKind::UnexpectedEof, "上传中断"));
        }
        Ok(())
    })();
    if let Err(e) = save_result {
        let _ = fs::remove_file(&tmp_path);
        return api(400, format!("上传失败：{}", e));
    }
    let source_hash = engine::hex(&hasher.finalize());

    let out_name = format!("{}{}", name, if fmt == "gz" { ".gz" } else { ".zip" });
    let out_path = unique_path(&state.out_dir, &out_name);

    let t0 = Instant::now();
    let write_result = (|| -> io::Result<(u64, String, u64, u64)> {
        if fmt == "gz" {
            let out_file = File::create(&out_path)?;
            let mut fh = BufWriter::with_capacity(1 << 20, out_file);
            let (total, count, _size, _sha) =
                engine::write_gz_file(&tmp_path, target, &mut fh, Some(&source_hash))?;
            fh.flush()?;
            Ok((
                total,
                format!("gzip · 1 个数据成员 + {} 个空成员", count),
                count,
                0u64,
            ))
        } else {
            let mut fh = engine::create_rw(&out_path)?;
            let (total, pad, _size, _sha) =
                engine::write_zip_file(&tmp_path, &name, target, &mut fh)?;
            fh.flush()?;
            Ok((
                total,
                format!("zip · 前缀膨胀区 {}", human(pad)),
                0u64,
                pad,
            ))
        }
    })();
    let _ = fs::remove_file(&tmp_path);

    let (total, detail, members, pad) = match write_result {
        Ok(v) => v,
        Err(e) => {
            let _ = fs::remove_file(&out_path);
            return api(500, format!("写入失败：{}", e));
        }
    };
    let verified = engine::verify_file(&out_path, &fmt, &source_hash);
    let elapsed_ms = t0.elapsed().as_secs_f64() * 1000.0;

    let infinite = length == 0;
    let ratio_value: Option<f64> = if infinite {
        None
    } else {
        Some(total as f64 / length as f64)
    };
    let job_id = state.new_id();
    let output_name = out_path
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| out_name.clone());
    let mut job = json!({
        "id": job_id,
        "kind": "compress",
        "format": fmt,
        "sourceName": name,
        "sourceSize": length,
        "outputName": output_name,
        "outputSize": total,
        "ratio": ratio_value,
        "infinite": infinite,
        "detail": detail,
        "elapsedMs": (elapsed_ms * 10.0).round() / 10.0,
        "verified": verified,
        "sha256": source_hash,
        "savedPath": out_path.to_string_lossy(),
        "savedRel": format!("output/{}", output_name),
        "downloadUrl": format!("/api/download/{}", job_id),
        "time": chrono::Local::now().format("%H:%M:%S").to_string(),
    });
    if fmt == "gz" {
        job["members"] = json!(members);
    } else {
        job["padBytes"] = json!(pad);
    }
    state.add_job(job.clone());

    let ratio_text = if infinite {
        "∞".to_string()
    } else {
        format!("{:.1}x", ratio_value.unwrap_or(0.0))
    };
    outln!(
        "[compress] {}  {} -> {}  ({}, {})  verified={}",
        name,
        human(length),
        human(total),
        ratio_text,
        detail,
        verified
    );
    respond_json(writer, 200, &json!({"ok": true, "job": job}))?;
    Ok(())
}

fn handle_decompress(
    reader: &mut BufReader<TcpStream>,
    writer: &mut TcpStream,
    state: &Arc<AppState>,
    query: &HashMap<String, String>,
    content_length: Option<u64>,
    expect_continue: bool,
) -> Result<(), ConnError> {
    let length = content_length.unwrap_or(0);
    if length == 0 {
        return api(400, "文件是空的");
    }
    let free = disk_free(&state.out_dir);
    let max_upload = upload_limit(free);
    if length > max_upload {
        return api(
            413,
            format!(
                "文件太大（{}），上限 {}（磁盘可用 {}）",
                human(length),
                human(max_upload),
                human(free)
            ),
        );
    }
    if expect_continue {
        writer.write_all(b"HTTP/1.1 100 Continue\r\n\r\n")?;
        writer.flush()?;
    }

    let name = safe_name(q1(query, "name", "archive"), "archive");
    let lower = name.to_lowercase();
    let out_name_raw = if lower.ends_with(".gz") {
        name[..name.len() - 3].to_string()
    } else if lower.ends_with(".zip") {
        name[..name.len() - 4].to_string()
    } else {
        format!("{}.restored", name)
    };
    let out_name = safe_name(&out_name_raw, "restored.bin");

    fs::create_dir_all(&state.out_dir)?;
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let tmp_path = state
        .out_dir
        .join(format!(".upload-{}-{}.tmp", std::process::id(), nanos));
    let out_path = unique_path(&state.out_dir, &out_name);

    // 上传内容先流式落盘，再用标准解码逻辑流式解压：归档再大也不占内存
    let save_result = (|| -> io::Result<()> {
        let mut fh = BufWriter::with_capacity(1 << 20, File::create(&tmp_path)?);
        let mut remaining = length;
        let mut chunk = vec![0u8; 256 * 1024];
        while remaining > 0 {
            let want = remaining.min(chunk.len() as u64) as usize;
            let n = reader.read(&mut chunk[..want])?;
            if n == 0 {
                break;
            }
            fh.write_all(&chunk[..n])?;
            remaining -= n as u64;
        }
        fh.flush()?;
        if remaining > 0 {
            return Err(io::Error::new(io::ErrorKind::UnexpectedEof, "上传中断"));
        }
        Ok(())
    })();
    if let Err(e) = save_result {
        let _ = fs::remove_file(&tmp_path);
        return api(400, format!("上传失败：{}", e));
    }

    let t0 = Instant::now();
    let decoded = engine::decode_file(&tmp_path, &out_path);
    let _ = fs::remove_file(&tmp_path);
    let (fmt, out_size, inner, digest) = match decoded {
        Ok(v) => v,
        Err(_) => {
            let _ = fs::remove_file(&out_path);
            if disk_free(&state.out_dir) < 64 * 1024 * 1024 {
                return api(400, "磁盘剩余空间不足，无法解压还原");
            }
            return api(400, "不是有效的 gzip / zip 文件，无法解压");
        }
    };
    let elapsed_ms = t0.elapsed().as_secs_f64() * 1000.0;

    let mut preview: Option<String> = None;
    if out_size > 0 && out_size <= 65536 {
        if let Ok(bytes) = fs::read(&out_path) {
            preview = text_preview(&bytes);
        }
    }

    let job_id = state.new_id();
    let output_name = out_path
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| out_name.clone());
    let job = json!({
        "id": job_id,
        "kind": "decompress",
        "format": fmt,
        "sourceName": name,
        "archiveSize": length,
        "outputName": output_name,
        "outputSize": out_size,
        "innerName": inner,
        "sha256": digest,
        "preview": preview,
        "elapsedMs": (elapsed_ms * 10.0).round() / 10.0,
        "savedPath": out_path.to_string_lossy(),
        "savedRel": format!("output/{}", output_name),
        "downloadUrl": format!("/api/download/{}", job_id),
        "time": chrono::Local::now().format("%H:%M:%S").to_string(),
    });
    state.add_job(job.clone());
    outln!(
        "[decompress] {}  {} -> {}  ({})",
        name,
        human(length),
        human(out_size),
        fmt
    );
    respond_json(writer, 200, &json!({"ok": true, "job": job}))?;
    Ok(())
}

fn handle_reveal(
    reader: &mut BufReader<TcpStream>,
    writer: &mut TcpStream,
    state: &Arc<AppState>,
    content_length: Option<u64>,
    expect_continue: bool,
) -> Result<(), ConnError> {
    let raw = read_body(reader, writer, content_length, expect_continue, 1024 * 1024)?;
    let payload: Value = serde_json::from_slice(&raw).unwrap_or(Value::Null);
    let job_id = payload.get("id").and_then(|v| v.as_str()).unwrap_or("");
    let job = if job_id.is_empty() {
        None
    } else {
        state.find_job(job_id)
    };
    let target_path = job
        .and_then(|j| {
            j.get("savedPath")
                .and_then(|v| v.as_str())
                .map(PathBuf::from)
        })
        .filter(|p| p.exists())
        .unwrap_or_else(|| state.out_dir.clone());
    fs::create_dir_all(&state.out_dir)?;
    reveal_in_folder(&target_path)
        .map_err(|e| ConnError::Api(500, format!("无法打开文件夹：{}", e)))?;
    respond_json(
        writer,
        200,
        &json!({"ok": true, "path": target_path.to_string_lossy()}),
    )?;
    Ok(())
}

fn handle_save(
    reader: &mut BufReader<TcpStream>,
    writer: &mut TcpStream,
    state: &Arc<AppState>,
    content_length: Option<u64>,
    expect_continue: bool,
) -> Result<(), ConnError> {
    let raw = read_body(reader, writer, content_length, expect_continue, 1024 * 1024)?;
    let payload: Value = serde_json::from_slice(&raw).unwrap_or(Value::Null);
    let job_id = payload.get("id").and_then(|v| v.as_str()).unwrap_or("");
    let Some(job) = state.find_job(job_id) else {
        return api(404, "记录不存在或已过期");
    };
    let saved = PathBuf::from(job.get("savedPath").and_then(|v| v.as_str()).unwrap_or(""));
    if !saved.is_file() {
        return api(404, "输出文件不存在或已被移动");
    }
    let name = job
        .get("outputName")
        .and_then(|v| v.as_str())
        .unwrap_or("download");
    let dir = downloads_dir();
    fs::create_dir_all(&dir)
        .map_err(|e| ConnError::Api(500, format!("无法创建下载文件夹：{}", e)))?;
    let dest = unique_dest_path(&dir, name);
    fs::copy(&saved, &dest).map_err(|e| ConnError::Api(500, format!("保存失败：{}", e)))?;
    let dest_name = dest
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| name.to_string());
    respond_json(
        writer,
        200,
        &json!({"ok": true, "path": dest.to_string_lossy(), "name": dest_name}),
    )?;
    Ok(())
}

// --------------------------------------------------------------------------
// 启动
// --------------------------------------------------------------------------

pub fn serve(opts: ServeOptions) -> i32 {
    let data_root = data_dir();
    let out_dir = data_root.join("output");
    if let Err(e) = fs::create_dir_all(&out_dir) {
        outln!("无法创建输出目录 {}：{}", out_dir.display(), e);
        return 1;
    }

    let mut port = opts.port;
    let mut listener: Option<TcpListener> = None;
    for _ in 0..40 {
        match TcpListener::bind(("127.0.0.1", port)) {
            Ok(l) => {
                listener = Some(l);
                break;
            }
            Err(_) => port += 1,
        }
    }
    let Some(listener) = listener else {
        outln!("启动失败：找不到可用端口");
        return 1;
    };

    let native_window = !opts.no_browser && opts.app_window;
    let state = Arc::new(AppState {
        out_dir: out_dir.clone(),
        jobs: Mutex::new(Vec::new()),
        counter: AtomicU64::new(0),
        native_window,
    });

    let url = format!("http://127.0.0.1:{}/", port);
    outln!("BloatCodec {}（Rust · {}）已启动：{}", APP_VERSION, ALGO_VERSION, url);
    outln!("输出目录：{}", out_dir.display());
    outln!("体积 / 倍率 / 源文件大小均不设上限，只受磁盘剩余空间限制（预留 {}）", human(DISK_RESERVE));
    if native_window {
        outln!("原生窗口模式：由 BloatCodec 进程内嵌 WebView 显示，不启动浏览器；关闭窗口即退出");
    } else if opts.no_browser {
        outln!("仅本地服务模式（--no-browser）；按 Ctrl+C 停止服务");
    } else {
        outln!("浏览器模式（--browser）；按 Ctrl+C 停止服务");
    }

    // HTTP 服务放到后台线程，主线程留给原生窗口事件循环（Windows / macOS 的 GUI 要求主线程）。
    let accept_state = Arc::clone(&state);
    thread::spawn(move || {
        for stream in listener.incoming() {
            match stream {
                Ok(s) => {
                    let st = Arc::clone(&accept_state);
                    thread::spawn(move || {
                        let _ = handle_conn(s, st);
                    });
                }
                Err(_) => continue,
            }
        }
    });

    if opts.no_browser {
        loop {
            thread::sleep(Duration::from_secs(3600));
        }
    }

    if native_window {
        #[cfg(any(target_os = "windows", target_os = "macos"))]
        {
            return crate::app_window::run_native_window(&url, &data_root);
        }
        #[cfg(not(any(target_os = "windows", target_os = "macos")))]
        {
            outln!("当前平台暂不支持原生窗口，使用默认浏览器打开（--browser 模式）");
            open_browser(&url);
            loop {
                thread::sleep(Duration::from_secs(3600));
            }
        }
    }

    // --browser：显式要求用默认浏览器标签页打开
    let url_clone = url.clone();
    thread::spawn(move || {
        thread::sleep(Duration::from_millis(250));
        open_browser(&url_clone);
    });
    loop {
        thread::sleep(Duration::from_secs(3600));
    }
}
