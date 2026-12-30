@echo off
setlocal EnableExtensions EnableDelayedExpansion
chcp 65001 >nul
cd /d "%~dp0"

set "APK_PATH=apps\aether-android\app\build\outputs\apk\release\app-release.apk"
set "DEFAULT_TARGET=192.168.50.173:5555"

if not exist "%APK_PATH%" (
    echo [ERROR] Khong tim thay file APK: %APK_PATH%
    echo Hay build APK truoc roi chay lai script nay.
    pause
    exit /b 1
)

set "ADB="
where adb >nul 2>nul
if %ERRORLEVEL%==0 (
    for /f "delims=" %%I in ('where adb') do (
        set "ADB=%%I"
        goto :adb_found
    )
)
if exist "%LOCALAPPDATA%\Android\Sdk\platform-tools\adb.exe" (
    set "ADB=%LOCALAPPDATA%\Android\Sdk\platform-tools\adb.exe"
    goto :adb_found
)
if defined ANDROID_HOME if exist "%ANDROID_HOME%\platform-tools\adb.exe" (
    set "ADB=%ANDROID_HOME%\platform-tools\adb.exe"
    goto :adb_found
)

echo [ERROR] Khong tim thay adb.exe trong PATH hoac Android SDK.
pause
exit /b 1

:adb_found
echo [INFO] Su dung ADB: "%ADB%"
echo [INFO] Kiem tra thiet bi dang ket noi...

set "HAS_DEVICE="
for /f "skip=1 tokens=1,2" %%A in ('"%ADB%" devices') do (
    if "%%B"=="device" set "HAS_DEVICE=1"
)

if not defined HAS_DEVICE (
    echo [INFO] Chua thay thiet bi, thu ket noi Wi-Fi ADB toi %DEFAULT_TARGET%...
    "%ADB%" connect %DEFAULT_TARGET%
)

echo.
"%ADB%" devices
echo.
echo [INFO] Dang cai dat %APK_PATH%...
echo [LUU Y] Hay mo khoa man hinh dien thoai va bam Cho phep neu co popup!
echo.

"%ADB%" install -r -t -d "%APK_PATH%"
if %ERRORLEVEL%==0 (
    echo.
    echo [SUCCESS] Da cai dat APK thanh cong!
    pause
    exit /b 0
)

echo.
echo [WARN] adb install that bai (thuong do OriginOS/vivo chan quyen hoac man hinh khoa).
echo [INFO] Dang copy du phong vao /sdcard/Download/Aether-release.apk...
"%ADB%" push "%APK_PATH%" "/sdcard/Download/Aether-release.apk"
if %ERRORLEVEL%==0 (
    echo [INFO] Da copy xong! Ban co the mo Quan ly tep ^> Download ^> Aether-release.apk tren dien thoai de cai.
) else (
    echo [ERROR] Khong the ket noi toi dien thoai qua ADB.
)

pause
exit /b 1
