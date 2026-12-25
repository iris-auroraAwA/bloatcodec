//! 原生桌面应用窗口：Windows 使用内嵌 WebView2，macOS 使用 WKWebView（tao + wry）。
//!
//! 窗口由 BloatCodec 进程自己创建并拥有，任务栏 / Dock 图标、标题栏和窗口生命周期都属于本应用；
//! 不会启动 Edge / Chrome / Safari 等浏览器进程，也没有地址栏和标签页。

#[cfg(any(target_os = "windows", target_os = "macos"))]
fn allowed_navigation(target: &str) -> bool {
    target.starts_with("http://127.0.0.1:")
        || target.starts_with("http://localhost:")
        || target == "about:blank"
}

#[cfg(any(target_os = "windows", target_os = "macos"))]
fn show_error(msg: &str) {
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::ffi::OsStrExt;
        #[link(name = "user32")]
        extern "system" {
            fn MessageBoxW(
                hwnd: *mut core::ffi::c_void,
                text: *const u16,
                caption: *const u16,
                utype: u32,
            ) -> i32;
        }
        let to_wide = |s: &str| -> Vec<u16> {
            std::ffi::OsStr::new(s)
                .encode_wide()
                .chain(std::iter::once(0))
                .collect()
        };
        let text = to_wide(msg);
        let caption = to_wide("BloatCodec");
        unsafe {
            MessageBoxW(
                std::ptr::null_mut(),
                text.as_ptr(),
                caption.as_ptr(),
                0x0000_0010, // MB_ICONERROR
            );
        }
    }
    #[cfg(target_os = "macos")]
    {
        let script = format!(
            "display alert \"BloatCodec\" message \"{}\" as critical",
            msg.replace('\\', "\\\\").replace('"', "\\\"")
        );
        let _ = std::process::Command::new("osascript")
            .args(["-e", &script])
            .status();
    }
}

/// 在主线程运行原生应用窗口，直到用户关闭窗口（随后进程退出）。
/// `url` 是已在后台线程监听的本机服务地址。
#[cfg(any(target_os = "windows", target_os = "macos"))]
pub fn run_native_window(url: &str, data_dir: &std::path::Path) -> i32 {
    use tao::dpi::LogicalSize;
    use tao::event::{Event, WindowEvent};
    use tao::event_loop::{ControlFlow, EventLoop};
    use tao::window::WindowBuilder;
    use wry::{WebContext, WebViewBuilder};

    let event_loop = EventLoop::new();
    let mut window_builder = WindowBuilder::new()
        .with_title("BloatCodec")
        .with_inner_size(LogicalSize::new(1180.0, 860.0))
        .with_min_inner_size(LogicalSize::new(900.0, 620.0));

    #[cfg(target_os = "windows")]
    {
        const ICON_RGBA: &[u8] = include_bytes!("../assets/icon_256.rgba");
        if let Ok(icon) = tao::window::Icon::from_rgba(ICON_RGBA.to_vec(), 256, 256) {
            window_builder = window_builder.with_window_icon(Some(icon));
        }
    }

    let window = match window_builder.build(&event_loop) {
        Ok(w) => w,
        Err(e) => {
            show_error(&format!("无法创建应用窗口：{e}"));
            return 1;
        }
    };

    // WebView2 用户数据放在应用数据目录下，不写进程序安装目录 / 临时目录。
    let webview_dir = data_dir.join("webview");
    let _ = std::fs::create_dir_all(&webview_dir);
    let mut web_context = WebContext::new(Some(webview_dir));

    let builder = WebViewBuilder::new_with_web_context(&mut web_context)
        .with_url(url)
        .with_background_color((244, 244, 241, 255))
        .with_new_window_req_handler(|_, _| wry::NewWindowResponse::Deny)
        .with_navigation_handler(|target| allowed_navigation(&target));

    let webview = match builder.build(&window) {
        Ok(w) => w,
        Err(e) => {
            show_error(&format!(
                "无法初始化内嵌 WebView：{e}\n\nWindows 10/11 通常已自带 WebView2 Runtime；若缺失，请安装 Microsoft Edge WebView2 Runtime 后重试。"
            ));
            return 1;
        }
    };

    event_loop.run(move |event, _, control_flow| {
        *control_flow = ControlFlow::Wait;
        if let Event::WindowEvent {
            event: WindowEvent::CloseRequested,
            ..
        } = event
        {
            *control_flow = ControlFlow::Exit;
        }
        // 保持 WebView 存活直到事件循环结束
        let _ = &webview;
    });
}

/// 非 Windows / macOS 平台：原生窗口暂不支持，由调用方决定回退方式。
#[cfg(not(any(target_os = "windows", target_os = "macos")))]
pub fn run_native_window(_url: &str, _data_dir: &std::path::Path) -> i32 {
    1
}

#[cfg(test)]
mod tests {
    #[cfg(any(target_os = "windows", target_os = "macos"))]
    #[test]
    fn navigation_stays_on_local_server() {
        use super::allowed_navigation;
        assert!(allowed_navigation("http://127.0.0.1:8765/"));
        assert!(allowed_navigation("http://127.0.0.1:8765/api/download/abc"));
        assert!(allowed_navigation("about:blank"));
        assert!(!allowed_navigation("https://example.com/"));
        assert!(!allowed_navigation("file:///etc/passwd"));
    }
}
