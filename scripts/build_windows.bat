@echo off
cd /d "%~dp0\.."
python -m pip install --quiet pyinstaller
python -m PyInstaller --noconfirm --clean --onefile --name BloatCodec --icon assets\icon.ico --add-data "web;web" app.py
if errorlevel 1 exit /b 1
if not exist release mkdir release
copy /y dist\BloatCodec.exe release\BloatCodec-Windows-x64.exe >nul
echo Done: release\BloatCodec-Windows-x64.exe
