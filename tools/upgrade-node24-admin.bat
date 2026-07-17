@echo off
chcp 65001 >nul
net session >nul 2>&1
if %errorlevel% neq 0 (
  echo Requesting Administrator privileges...
  powershell -NoProfile -Command "Start-Process -FilePath '%~f0' -Verb RunAs"
  exit /b
)
set "SRC=%~dp0nodejs"
set "DST=C:\Program Files\nodejs"
if not exist "%SRC%\node.exe" (
  echo Missing %SRC%\node.exe
  pause
  exit /b 1
)
echo Installing Node 24 into %DST% ...
robocopy "%SRC%" "%DST%" /E /IS /IT /R:2 /W:1 /NFL /NDL /NP
if errorlevel 8 (
  echo Copy failed
  pause
  exit /b 1
)
echo.
"%DST%\node.exe" -v
call "%DST%\npm.cmd" -v
echo.
echo Done. Close and reopen terminals, then run: node -v
pause
