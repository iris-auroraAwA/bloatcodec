@echo off
rem 一键构建 Windows 发布二进制（需要 Rust 工具链：https://rustup.rs）
setlocal
cd /d "%~dp0\.."
cargo build --release --locked
if errorlevel 1 exit /b 1
if not exist release mkdir release
copy /y target\release\bloatcodec-gui.exe release\BloatCodec-Windows-x64.exe >nul
copy /y target\release\bloatcodec.exe release\bloatcodec-cli-windows-x64.exe >nul
echo 已生成:
echo   release\BloatCodec-Windows-x64.exe       （图形界面，双击启动）
echo   release\bloatcodec-cli-windows-x64.exe   （命令行工具）
