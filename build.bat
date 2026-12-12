@echo off
cargo build --release
if errorlevel 1 (echo. & echo BUILD FAILED - copy the red error text and send it back. & pause & exit /b 1)
echo.
echo Done: target\release\board-exam-countdown.exe
pause
