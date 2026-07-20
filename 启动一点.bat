@echo off
chcp 65001 >nul
cd /d "%~dp0"

set "EXE="
if exist "src-tauri\target\release\onepoint.exe" set "EXE=%~dp0src-tauri\target\release\onepoint.exe"
if exist "src-tauri\target\debug\onepoint.exe" set "EXE=%~dp0src-tauri\target\debug\onepoint.exe"
if not defined EXE if exist "src-tauri\target\release\fugang.exe" set "EXE=%~dp0src-tauri\target\release\fugang.exe"
if not defined EXE if exist "src-tauri\target\debug\fugang.exe" set "EXE=%~dp0src-tauri\target\debug\fugang.exe"
if not defined EXE (
  echo 未找到 onepoint.exe，请先编译：
  echo   cd src-tauri ^& cargo build
  echo 或  npm run tauri build
  pause
  exit /b 1
)

REM 先结束旧实例，避免托盘 / 单实例冲突
taskkill /IM onepoint.exe /F >nul 2>&1
taskkill /IM fugang.exe /F >nul 2>&1
timeout /t 1 /nobreak >nul

REM 用 start 脱离当前控制台作业对象，避免被父进程一起关掉
start "一点" /D "%~dp0" "%EXE%"

echo.
echo 一点已启动：%EXE%
echo.
echo 若看不到窗口：
echo   1. Alt+Tab 找“一点”
echo   2. 任务栏右下角点 ^ 展开，找托盘图标
echo   3. 右键任务栏 - 任务栏设置 - 其他系统托盘图标 - 打开“一点”
echo   4. 默认热键 Ctrl+Space
echo.
timeout /t 4 >nul
