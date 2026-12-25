@echo off
rem 构建 Python 版 2.1.2 的 Windows 单文件 exe（无控制台窗口，需要 Python 3.9+ 与 PyInstaller）
cd /d "%~dp0\.."
python -m pip install --quiet pyinstaller
python -m PyInstaller --noconfirm --clean --onefile --windowed --name BloatCodec --icon ..\assets\icon.ico --add-data "..\web;web" app.py
if errorlevel 1 exit /b 1
if not exist release mkdir release
copy /y dist\BloatCodec.exe release\BloatCodec-Python-Windows-x64.exe >nul
echo Done: python\release\BloatCodec-Python-Windows-x64.exe
