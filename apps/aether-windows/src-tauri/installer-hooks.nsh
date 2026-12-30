; Aether NSIS installer/uninstaller hooks for optional VMulti virtual HID driver.
; Works on both Windows 10 and Windows 11. Never modifies Bluetooth/real keyboards.

!macro NSIS_HOOK_POSTINSTALL
  MessageBox MB_YESNO|MB_ICONQUESTION "Bạn có muốn cài đặt driver ảo VMulti (chuột & cảm ứng đa điểm xuyên UAC / Lock Screen, hỗ trợ Windows 10/11)?$\r$\n$\r$\nLưu ý: Aether chỉ gửi chuột và cảm ứng qua VMulti, không xung đột với bàn phím thật hoặc bàn phím Bluetooth." IDNO _aether_skip_vmulti_install
    DetailPrint "Đang cài đặt driver ảo VMulti..."
    nsExec::ExecToLog 'powershell.exe -NoProfile -ExecutionPolicy Bypass -WindowStyle Hidden -File "$INSTDIR\resources\manage-vmulti.ps1" -Action Install'
  _aether_skip_vmulti_install:
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  MessageBox MB_YESNO|MB_ICONQUESTION "Bạn có muốn gỡ bỏ luôn driver ảo VMulti khỏi hệ thống không?$\r$\n$\r$\nChỉ gỡ đúng driver VMulti (vmulti.inf / VID_00FF&PID_BACC), không ảnh hưởng bàn phím hoặc chuột Bluetooth." IDNO _aether_skip_vmulti_uninstall
    DetailPrint "Đang gỡ bỏ driver ảo VMulti..."
    nsExec::ExecToLog 'powershell.exe -NoProfile -ExecutionPolicy Bypass -WindowStyle Hidden -File "$INSTDIR\resources\manage-vmulti.ps1" -Action Uninstall'
  _aether_skip_vmulti_uninstall:
!macroend
