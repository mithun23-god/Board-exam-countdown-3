# Board Exam Countdown - Rust build

Same widget, native Windows build (no PowerShell / WPF). Reads and writes the SAME
config file as the old version: %APPDATA%\BoardExamCountdown\config.json

## Build (once)
1. Install Rust: https://rustup.rs  (choose the default "MSVC" option; it asks to install
   the Visual Studio C++ Build Tools - say yes).
2. Double-click `build.bat`  (or run `cargo build --release`).
3. Your program is `target\release\board-exam-countdown.exe` - a single file, copy it anywhere.

## Use
- Drag anywhere to move. Drag the dotted corner grip (or Ctrl + mouse wheel) to resize.
- Lock icon: lock/unlock position and size.
- "..." button or right-click: menu (theme, layout, font, size, opacity, lock, always on top,
  start with Windows, close).
- Double-click the aim panel: quick mark-aim +/- menu.
- "Edit exams & colours" opens config.json in Notepad; the widget reloads it as soon as you save.
