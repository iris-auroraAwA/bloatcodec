// Windows 上以 GUI 子系统链接：双击不弹黑色控制台窗口，默认直接打开原生桌面应用窗口（不启动浏览器）。
// macOS / Linux 上不需要这个变体（.app 直接使用 bloatcodec 主程序）。
#![cfg_attr(windows, windows_subsystem = "windows")]

fn main() {
    std::process::exit(bloatcodec::cli::cli_main());
}
