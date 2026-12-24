@echo off
chcp 65001 >nul
cd /d "%~dp0"
title Compilar o KiTTY
where cargo >nul 2>nul
if errorlevel 1 (
  echo O Rust nao esta instalado neste computador.
  echo.
  echo Instale pelo site https://rustup.rs e abra este arquivo de novo.
  echo O instalador tambem oferece as ferramentas de C++ da Microsoft: aceite.
  echo.
  pause
  exit /b 1
)
echo Compilando. A primeira vez leva alguns minutos...
cargo build --release
if errorlevel 1 (
  echo.
  echo A compilacao falhou. Veja a mensagem acima.
  pause
  exit /b 1
)
copy /y "target\release\kitty.exe" "kitty.exe" >nul
if errorlevel 1 (
  echo.
  echo Compilou, mas o kitty.exe esta em uso. Feche o KiTTY e tente de novo.
  pause
  exit /b 1
)
echo.
echo Pronto: kitty.exe atualizado nesta pasta.
pause
