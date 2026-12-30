@echo off
title Aether Host (LAN + Supabase)
taskkill /F /IM aether-host.exe >nul 2>&1
set AETHER_HOST_ADDR=0.0.0.0:48000
set AETHER_SIGNAL_URL=https://bwfoyyxgiqpsdjkfniml.supabase.co
set AETHER_STUN_ADDR=stun.l.google.com:19302
set RUST_LOG=info
"%~dp0target\release\aether-host.exe"
pause
