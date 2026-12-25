//! BloatCodec — 越压越大的“压缩”算法（BC-1），Rust 实现。
//!
//! - [`engine`]：BC-1 编码 / 解码 / 校验引擎（纯流式，内存占用与目标体积无关）
//! - [`server`]：只监听 127.0.0.1 的本地 Web 服务（前端资源内嵌在二进制里）
//! - [`cli`]：命令行入口（serve / compress / decompress / demo）

pub mod app_window;
pub mod cli;
pub mod engine;
pub mod server;

pub const APP_NAME: &str = "BloatCodec";
pub const APP_VERSION: &str = env!("CARGO_PKG_VERSION");
pub const ALGO_VERSION: &str = engine::VERSION;

/// 把字节数格式化成易读形式（与 v1 的 `human()` 输出保持一致）。
pub fn human(n: u64) -> String {
    let mut v = n as f64;
    let units = ["B", "KiB", "MiB", "GiB", "TiB"];
    for unit in units.iter() {
        if v.abs() < 1024.0 || *unit == "TiB" {
            return if *unit == "B" {
                format!("{} {}", n, unit)
            } else {
                format!("{:.2} {}", v, unit)
            };
        }
        v /= 1024.0;
    }
    format!("{} B", n)
}

/// 解析 `8M` / `512K` / `1GiB` / `12345` 这类体积写法（1024 进制）。
pub fn parse_size(text: &str) -> Result<u64, String> {
    let mut s = text.trim().to_uppercase().replace("IB", "");
    while s.ends_with('B') {
        s.pop();
    }
    let mut mult: u64 = 1;
    if let Some(last) = s.chars().last() {
        if let Some(pos) = "KMGTPE".find(last) {
            mult = 1024u64.pow(pos as u32 + 1);
            s.pop();
        }
    }
    let v: f64 = s
        .trim()
        .parse()
        .map_err(|_| format!("无法解析体积：{}", text))?;
    if !v.is_finite() || v < 0.0 {
        return Err(format!("无法解析体积：{}", text));
    }
    Ok((v * mult as f64) as u64)
}

/// 在无控制台的 GUI 进程里也能安全使用的 println（写失败时静默忽略）。
#[macro_export]
macro_rules! outln {
    ($($arg:tt)*) => {{
        use std::io::Write as _;
        let stdout = std::io::stdout();
        let mut lock = stdout.lock();
        let _ = writeln!(lock, $($arg)*);
        let _ = lock.flush();
    }};
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn human_formats_like_v1() {
        assert_eq!(human(0), "0 B");
        assert_eq!(human(1023), "1023 B");
        assert_eq!(human(1024), "1.00 KiB");
        assert_eq!(human(8 * 1024 * 1024), "8.00 MiB");
        assert_eq!(human(512 * 1024 * 1024), "512.00 MiB");
        assert_eq!(human(8 * 1024 * 1024 * 1024), "8.00 GiB");
    }

    #[test]
    fn parse_sizes() {
        assert_eq!(parse_size("8M").unwrap(), 8 * 1024 * 1024);
        assert_eq!(parse_size("512K").unwrap(), 512 * 1024);
        assert_eq!(parse_size("1GiB").unwrap(), 1024 * 1024 * 1024);
        assert_eq!(parse_size("64mb").unwrap(), 64 * 1024 * 1024);
        assert_eq!(parse_size("12345").unwrap(), 12345);
        assert!(parse_size("abc").is_err());
    }
}
