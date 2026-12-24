@echo off
setlocal EnableExtensions
rem Builds Inkpill on your own PC. Needs nothing installed: it fetches a private
rem copy of Rust plus a small MinGW linker (no Visual Studio) into "build-tools".
rem Usage: double-click. Result: inkpill.exe next to this file.
cd /d "%~dp0"
set "ROOT=%CD%"
set "RUSTUP_HOME=%ROOT%\build-tools\rustup"
set "CARGO_HOME=%ROOT%\build-tools\cargo"
set "LLVM=%ROOT%\build-tools\llvm-mingw-20261215-ucrt-x86_64"
set "PATH=%CARGO_HOME%\bin;%LLVM%\bin;%PATH%"

if not exist Cargo.toml (
  echo Source not found next to this script - downloading it from GitHub...
  curl.exe -L --fail -o inkpill-src.zip https://github.com/Upr1s1ng/inkpill/archive/refs/heads/main.zip || goto :fail
  "%SystemRoot%\System32\tar.exe" -xf inkpill-src.zip || goto :fail
  del inkpill-src.zip
  cd inkpill-main || goto :fail
)

if not exist "%LLVM%\bin\clang.exe" (
  echo Downloading the linker ^(one time, about 85 MB^)...
  if not exist build-tools mkdir build-tools
  curl.exe -L --fail -o "%TEMP%\llvm-mingw.zip" https://github.com/mstorsjo/llvm-mingw/releases/download/20261215/llvm-mingw-20261215-ucrt-x86_64.zip || goto :fail
  "%SystemRoot%\System32\tar.exe" -xf "%TEMP%\llvm-mingw.zip" -C build-tools || goto :fail
  del "%TEMP%\llvm-mingw.zip"
)

if not exist "%CARGO_HOME%\bin\cargo.exe" (
  echo Downloading the Rust toolchain ^(one time, about 250 MB^)...
  curl.exe -L --fail -o "%TEMP%\rustup-init.exe" https://win.rustup.rs/x86_64 || goto :fail
  "%TEMP%\rustup-init.exe" -y --no-modify-path --profile minimal --default-host x86_64-pc-windows-gnullvm --default-toolchain stable || goto :fail
  del "%TEMP%\rustup-init.exe"
)

echo Building Inkpill ^(a few minutes the first time^)...
set "CARGO_BUILD_TARGET="
cargo build --release --target-dir "%ROOT%\build-tools\target" || goto :fail
copy /y "%ROOT%\build-tools\target\release\inkpill.exe" "%ROOT%\inkpill.exe" >nul || goto :fail
powershell -NoProfile -Command "Unblock-File -LiteralPath '%ROOT%\inkpill.exe'" >nul 2>&1
echo.
echo Done: %ROOT%\inkpill.exe
echo If Windows still blocks it, Smart App Control is On and blocks every unsigned
echo program (including the compiler tools); it can only be turned off in
echo Windows Security ^> App ^& browser control ^> Smart App Control.
pause
exit /b 0

:fail
echo.
echo Build failed. Smart App Control may be blocking the downloaded compiler tools;
echo see the note in README.md. Otherwise copy the messages above into an issue.
pause
exit /b 1
