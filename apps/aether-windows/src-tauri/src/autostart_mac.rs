use std::path::PathBuf;

const LAUNCH_AGENT_LABEL: &str = "app.aether.stream";

fn plist_path() -> Result<PathBuf, String> {
    let home = std::env::var("HOME")
        .map_err(|_| "Không xác định được thư mục HOME trên macOS.".to_string())?;
    Ok(PathBuf::from(home)
        .join("Library")
        .join("LaunchAgents")
        .join(format!("{LAUNCH_AGENT_LABEL}.plist")))
}

fn xml_escape(input: &str) -> String {
    input
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

pub fn format_launch_agent_plist(exe_path: &std::path::Path) -> String {
    let escaped = xml_escape(&exe_path.to_string_lossy());
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>Label</key>
    <string>{LAUNCH_AGENT_LABEL}</string>
    <key>ProgramArguments</key>
    <array>
        <string>{escaped}</string>
    </array>
    <key>RunAtLoad</key>
    <true/>
    <key>KeepAlive</key>
    <false/>
</dict>
</plist>
"#
    )
}

pub fn set_auto_start(enabled: bool) -> Result<(), String> {
    let path = plist_path()?;
    if !enabled {
        if path.exists() {
            std::fs::remove_file(&path)
                .map_err(|e| format!("Không thể tắt khởi động cùng macOS: {e}"))?;
        }
        return Ok(());
    }
    let exe = std::env::current_exe()
        .map_err(|e| format!("Không thể xác định đường dẫn ứng dụng: {e}"))?;
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("Không thể tạo thư mục LaunchAgents: {e}"))?;
    }
    std::fs::write(&path, format_launch_agent_plist(&exe))
        .map_err(|e| format!("Không thể ghi cấu hình LaunchAgent: {e}"))?;
    Ok(())
}

pub fn is_auto_start_enabled() -> bool {
    plist_path().is_ok_and(|p| p.is_file())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn plist_escapes_special_chars() {
        let xml = format_launch_agent_plist(Path::new("/Applications/Aether & Co.app/Contents/MacOS/aether"));
        assert!(xml.contains("app.aether.stream"));
        assert!(xml.contains("Aether &amp; Co.app"));
        assert!(xml.contains("<key>RunAtLoad</key>"));
    }
}
