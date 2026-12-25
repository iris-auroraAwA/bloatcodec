//! 独立桌面应用窗口：优先使用系统已安装的 Edge / Chrome 的 `--app=` 模式。
//!
//! 与直接调起默认浏览器不同，`--app=` 窗口没有地址栏和标签页，拥有独立任务栏入口；
//! 配合独立的临时 `--user-data-dir`，窗口进程的生命周期与应用窗口绑定：关闭窗口即停止本地服务。
//! 若系统中找不到 Edge / Chrome，调用方回退到默认浏览器。

use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

static WINDOW_CHILD: OnceLock<Arc<Mutex<Child>>> = OnceLock::new();

#[cfg(windows)]
fn push_env_subdir(list: &mut Vec<PathBuf>, env_key: &str, sub: &str) {
    if let Some(base) = std::env::var_os(env_key) {
        list.push(PathBuf::from(base).join(sub));
    }
}

fn find_on_path(names: &[&str]) -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Some(paths) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&paths) {
            for name in names {
                let p = dir.join(name);
                if p.is_file() {
                    out.push(p);
                }
            }
        }
    }
    out
}

fn browser_candidates() -> Vec<PathBuf> {
    let mut list: Vec<PathBuf> = Vec::new();
    #[cfg(windows)]
    {
        // Windows 10/11 自带 Edge；优先 Edge，其次 Chrome。
        for sub in [
            r"Microsoft\Edge\Application\msedge.exe",
        ] {
            push_env_subdir(&mut list, "ProgramFiles(x86)", sub);
            push_env_subdir(&mut list, "ProgramFiles", sub);
        }
        for sub in [
            r"Google\Chrome\Application\chrome.exe",
        ] {
            push_env_subdir(&mut list, "ProgramFiles", sub);
            push_env_subdir(&mut list, "ProgramFiles(x86)", sub);
            push_env_subdir(&mut list, "LOCALAPPDATA", sub);
        }
        list.extend(find_on_path(&["msedge.exe", "chrome.exe"]));
    }
    #[cfg(target_os = "macos")]
    {
        let mut roots = vec![PathBuf::from("/Applications")];
        if let Some(home) = std::env::var_os("HOME") {
            roots.push(PathBuf::from(home).join("Applications"));
        }
        for root in roots {
            for rel in [
                "Google Chrome.app/Contents/MacOS/Google Chrome",
                "Microsoft Edge.app/Contents/MacOS/Microsoft Edge",
                "Chromium.app/Contents/MacOS/Chromium",
            ] {
                list.push(root.join(rel));
            }
        }
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        list.extend(find_on_path(&[
            "google-chrome",
            "chromium",
            "chromium-browser",
            "microsoft-edge",
        ]));
    }
    list.retain(|p| p.is_file());
    list
}

fn window_args(url: &str, profile_dir: &Path) -> Vec<OsString> {
    let mut user_data = OsString::from("--user-data-dir=");
    user_data.push(profile_dir.as_os_str());
    vec![
        OsString::from(format!("--app={url}")),
        user_data,
        OsString::from("--no-first-run"),
        OsString::from("--no-default-browser-check"),
        OsString::from("--disable-session-crashed-bubble"),
        OsString::from("--window-size=1180,860"),
    ]
}

fn cleanup_profile(dir: &Path) {
    for _ in 0..20 {
        if fs::remove_dir_all(dir).is_ok() || !dir.exists() {
            return;
        }
        thread::sleep(Duration::from_millis(300));
    }
    let _ = fs::remove_dir_all(dir);
}

fn monitor_child(child_arc: Arc<Mutex<Child>>, profile_dir: PathBuf) {
    thread::spawn(move || loop {
        let exited = {
            let mut guard = child_arc.lock().unwrap_or_else(|e| e.into_inner());
            match guard.try_wait() {
                Ok(Some(_)) => true,
                Ok(None) => false,
                Err(_) => true,
            }
        };
        if exited {
            // 给浏览器子进程一点收尾时间再清理临时配置，并关闭本地服务进程。
            thread::sleep(Duration::from_millis(300));
            cleanup_profile(&profile_dir);
            std::process::exit(0);
        }
        thread::sleep(Duration::from_millis(300));
    });
}

/// 打开独立应用窗口并启动生命周期监控；返回 true 表示已交给独立窗口（false 表示调用方应回退浏览器）。
pub fn open_app_window(url: &str) -> bool {
    let candidates = browser_candidates();
    for exe in candidates {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let profile_dir = std::env::temp_dir().join(format!(
            "bloatcodec-window-{}-{}",
            std::process::id(),
            nanos
        ));
        if fs::create_dir_all(&profile_dir).is_err() {
            continue;
        }

        let mut cmd = Command::new(&exe);
        cmd.args(window_args(url, &profile_dir));
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            cmd.creation_flags(CREATE_NO_WINDOW);
        }
        match cmd.spawn() {
            Ok(child) => {
                let arc = Arc::new(Mutex::new(child));
                let _ = WINDOW_CHILD.set(Arc::clone(&arc));
                monitor_child(arc, profile_dir);
                return true;
            }
            Err(_) => {
                let _ = fs::remove_dir_all(&profile_dir);
            }
        }
    }
    false
}

/// 主动退出（界面“退出”按钮）时一并关闭应用窗口，避免留下空白页。
pub fn close_app_window() {
    if let Some(arc) = WINDOW_CHILD.get() {
        let mut guard = arc.lock().unwrap_or_else(|e| e.into_inner());
        if matches!(guard.try_wait(), Ok(None)) {
            let _ = guard.kill();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn app_args_include_standalone_mode_and_isolated_profile() {
        let dir = Path::new("/tmp/bc-profile-test");
        let args = window_args("http://127.0.0.1:8765/", dir);
        let strs: Vec<String> = args
            .iter()
            .map(|s| s.to_string_lossy().into_owned())
            .collect();
        assert_eq!(strs[0], "--app=http://127.0.0.1:8765/");
        assert_eq!(strs[1], "--user-data-dir=/tmp/bc-profile-test");
        assert!(strs.contains(&"--no-first-run".to_string()));
        assert!(strs.contains(&"--window-size=1180,860".to_string()));
    }
}
