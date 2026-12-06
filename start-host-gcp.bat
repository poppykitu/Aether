@echo off
title Aether Host (LAN + GCP 4G)
taskkill /F /IM aether-host.exe >nul 2>&1
set AETHER_HOST_ADDR=0.0.0.0:49000
set AETHER_SIGNAL_URL=ws://35.211.102.215:8443/ws
set AETHER_STUN_ADDR=35.211.102.215:3478
set RUST_LOG=info
"%~dp0target\release\aether-host.exe"
pause
