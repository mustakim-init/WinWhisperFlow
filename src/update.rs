use serde_json::Value;
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
#[cfg(not(target_os = "windows"))]
use std::process::Command;
#[cfg(target_os = "windows")]
use std::process::Stdio;
use std::time::Duration;

use crate::platform::hidden_command;

pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");
const REPO_URL: &str = "https://api.github.com/repos/mustakim-init/WinWhisperFlow";
const USER_AGENT: &str = "WinWhisperFlow/1.0";
const ASSET_NAME: &str = "WinWhisperFlow-portable.zip";

#[derive(Clone, Debug, PartialEq)]
pub struct UpdateInfo {
    pub version: String,
    pub download_url: String,
    pub notes: String,
}

pub fn parse_version(s: &str) -> Option<(u32, u32, u32)> {
    let clean = s.trim().trim_start_matches(['v', 'V']);
    let core = clean.split(['-', '+']).next().unwrap_or(clean);
    let mut parts = core.split('.');
    let major = parts.next()?.parse::<u32>().ok()?;
    let minor = parts.next().unwrap_or("0").parse::<u32>().ok()?;
    let patch = parts.next().unwrap_or("0").parse::<u32>().ok()?;
    Some((major, minor, patch))
}

pub fn is_newer(remote: &str, local: &str) -> bool {
    match (parse_version(remote), parse_version(local)) {
        (Some(r), Some(l)) => r > l,
        _ => false,
    }
}

pub fn parse_release(json: &str) -> Option<UpdateInfo> {
    let root: Value = serde_json::from_str(json).ok()?;
    let tag = root.get("tag_name").and_then(|t| t.as_str())?;
    let version = tag.trim_start_matches(['v', 'V']).to_string();
    let assets = root.get("assets").and_then(|a| a.as_array())?;
    let download_url = assets
        .iter()
        .find(|a| a.get("name").and_then(|n| n.as_str()) == Some(ASSET_NAME))
        .and_then(|a| a.get("browser_download_url").and_then(|u| u.as_str()))
        .map(|s| s.to_string())?;
    let notes = root
        .get("body")
        .and_then(|b| b.as_str())
        .unwrap_or("")
        .to_string();
    Some(UpdateInfo {
        version,
        download_url,
        notes,
    })
}

pub fn check_for_update(current: &str) -> Result<Option<UpdateInfo>, String> {
    let url = format!("{REPO_URL}/releases/latest");
    let resp = ureq::get(&url)
        .set("User-Agent", USER_AGENT)
        .set("Accept", "application/vnd.github+json")
        .timeout(Duration::from_secs(15))
        .call()
        .map_err(|e| format!("Update check failed: {e}"))?;
    let body = resp
        .into_string()
        .map_err(|e| format!("Could not read update response: {e}"))?;
    let Some(info) = parse_release(&body) else {
        return Ok(None);
    };
    if !is_newer(&info.version, current) {
        return Ok(None);
    }
    Ok(Some(info))
}

pub fn update_temp_dir() -> PathBuf {
    std::env::temp_dir().join("WinWhisperFlow-Update")
}

pub fn download_and_extract<F: FnMut(u32)>(
    download_url: &str,
    mut progress: F,
) -> Result<PathBuf, String> {
    let temp_dir = update_temp_dir();
    if temp_dir.exists() {
        let _ = fs::remove_dir_all(&temp_dir);
    }
    fs::create_dir_all(&temp_dir).map_err(|e| format!("Could not create update folder: {e}"))?;
    let zip_path = temp_dir.join("update.zip");

    let resp = ureq::get(download_url)
        .set("User-Agent", USER_AGENT)
        .timeout(Duration::from_secs(600))
        .call()
        .map_err(|e| format!("Update download failed: {e}"))?;
    let total: u64 = resp
        .header("Content-Length")
        .and_then(|v| v.parse::<u64>().ok())
        .unwrap_or(0);
    let mut reader = resp.into_reader();
    let mut file = fs::File::create(&zip_path).map_err(|e| format!("Could not create update.zip: {e}"))?;
    let mut buf = [0u8; 64 * 1024];
    let mut read_so_far: u64 = 0;
    let mut last_pct = 255u32;
    loop {
        let n = reader.read(&mut buf).map_err(|e| format!("Update download interrupted: {e}"))?;
        if n == 0 {
            break;
        }
        file.write_all(&buf[..n]).map_err(|e| format!("Could not write update.zip: {e}"))?;
        read_so_far += n as u64;
        if total > 0 {
            let pct = ((read_so_far * 100) / total).min(100) as u32;
            if pct != last_pct {
                last_pct = pct;
                progress(pct);
            }
        }
    }
    drop(file);
    if total > 0 && read_so_far != total {
        let _ = fs::remove_dir_all(&temp_dir);
        return Err("Update download was incomplete. Check your connection and try again.".into());
    }

    let extract_dir = temp_dir.join("extracted");
    fs::create_dir_all(&extract_dir).map_err(|e| format!("Could not create extract folder: {e}"))?;
    extract_zip(&zip_path, &extract_dir)?;
    let _ = fs::remove_file(&zip_path);
    progress(100);
    Ok(extract_dir)
}

#[cfg(target_os = "windows")]
fn extract_zip(zip_path: &Path, extract_dir: &Path) -> Result<(), String> {
    let ps = format!(
        "$ProgressPreference = 'SilentlyContinue'; Expand-Archive -LiteralPath '{}' -DestinationPath '{}' -Force",
        zip_path.to_string_lossy().replace('\'', "''"),
        extract_dir.to_string_lossy().replace('\'', "''")
    );
    // Capture the output (and give the child a null stdin) instead of letting
    // PowerShell inherit the GUI app's std handles: inherited or closed handles
    // from a terminal launch can make PowerShell fail before extracting.
    let out = hidden_command("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-Command", &ps])
        .output()
        .map_err(|e| format!("Could not start PowerShell to extract update: {e}"))?;
    if !out.status.success() {
        let _ = fs::remove_dir_all(update_temp_dir());
        let stderr = String::from_utf8_lossy(&out.stderr);
        let detail = stderr.trim();
        return Err(if detail.is_empty() {
            format!("Update archive could not be extracted (exit code {:?}).", out.status.code())
        } else {
            format!("Update archive could not be extracted: {detail}")
        });
    }
    Ok(())
}

#[cfg(not(target_os = "windows"))]
fn extract_zip(zip_path: &Path, extract_dir: &Path) -> Result<(), String> {
    let candidates: &[(&str, &[&str])] = if cfg!(target_os = "macos") {
        &[
            ("ditto", &["-x", "-k"]),
            ("unzip", &["-o", "-q"]),
        ]
    } else {
        &[
            ("unzip", &["-o", "-q"]),
            ("bsdtar", &["-xf"]),
        ]
    };
    for (program, args) in candidates {
        let result = if *program == "ditto" {
            Command::new(program)
                .args(*args)
                .arg(zip_path)
                .arg(extract_dir)
                .status()
        } else if *program == "bsdtar" {
            Command::new(program)
                .args(*args)
                .arg(zip_path)
                .arg("-C")
                .arg(extract_dir)
                .status()
        } else {
            Command::new(program).args(*args).arg(zip_path).arg("-d").arg(extract_dir).status()
        };
        if let Ok(status) = result {
            if status.success() {
                return Ok(());
            }
        }
    }
    let _ = fs::remove_dir_all(update_temp_dir());
    Err("Update archive could not be extracted. Install unzip or bsdtar and try again.".into())
}

#[cfg(target_os = "windows")]
pub fn resolve_install_dir() -> PathBuf {
    let roots = [
        ("HKCU", "HKCU\\Software\\WinWhisperFlow"),
        ("HKLM", "HKLM\\Software\\WinWhisperFlow"),
    ];
    for (_label, key) in roots {
        let output = hidden_command("reg.exe")
            .args(["query", key, "/v", "InstallDir"])
            .output();
        if let Ok(out) = output {
            if out.status.success() {
                let text = String::from_utf8_lossy(&out.stdout);
                if let Some(dir) = parse_reg_install_dir(&text) {
                    if Path::new(&dir).is_dir() {
                        return PathBuf::from(dir);
                    }
                }
            }
        }
    }
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.to_path_buf()))
        .unwrap_or_else(|| PathBuf::from("."))
}

#[cfg(not(target_os = "windows"))]
pub fn resolve_install_dir() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.to_path_buf()))
        .unwrap_or_else(|| PathBuf::from("."))
}

#[cfg(target_os = "windows")]
fn parse_reg_install_dir(text: &str) -> Option<String> {
    for line in text.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("InstallDir") {
            let rest = rest.trim_start();
            if let Some(rest) = rest.strip_prefix("REG_SZ") {
                let value = rest.trim();
                if !value.is_empty() {
                    return Some(value.to_string());
                }
            }
        }
    }
    None
}

pub fn is_under_program_files(path: &Path) -> bool {
    #[cfg(target_os = "windows")]
    {
        let p = path.to_string_lossy().to_lowercase();
        let pf = std::env::var("ProgramFiles").unwrap_or_else(|_| "C:\\Program Files".into());
        let pf86 =
            std::env::var("ProgramFiles(x86)").unwrap_or_else(|_| "C:\\Program Files (x86)".into());
        return p.starts_with(&pf.to_lowercase()) || p.starts_with(&pf86.to_lowercase());
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = path;
        false
    }
}

#[cfg(target_os = "windows")]
pub fn write_updater_script(install_dir: &Path, update_dir: &Path) -> Result<PathBuf, String> {
    let exe = install_dir.join("WinWhisperFlow.exe");
    let script_path = std::env::temp_dir().join("WinWhisperFlow-Updater.ps1");
    let esc = |s: &str| s.replace('\'', "''");
    let app_dir = esc(&install_dir.to_string_lossy());
    let src_dir = esc(&update_dir.to_string_lossy());
    let exe_path = esc(&exe.to_string_lossy());
    let temp_root = esc(&update_temp_dir().to_string_lossy());
    let ps = format!(
        r#"$ErrorActionPreference = 'Continue'
$appDir  = '{app_dir}'
$srcDir  = '{src_dir}'
$exePath = '{exe_path}'
$logPath = Join-Path $env:TEMP 'WinWhisperFlow-Updater.log'
function Write-Log($message) {{
    try {{ Add-Content -LiteralPath $logPath -Value ("[" + (Get-Date -Format 'HH:mm:ss') + "] " + $message) }} catch {{ }}
}}
Write-Log "Updater started"
Write-Log "Install dir: $appDir"
$deadline = (Get-Date).AddSeconds(30)
while ((Get-Date) -lt $deadline) {{
    if (-not (Get-Process -Name 'WinWhisperFlow' -ErrorAction Ignore)) {{ break }}
    Start-Sleep -Milliseconds 500
}}
$copyOut = & robocopy $srcDir $appDir /MIR /NFL /NDL /NJH /NJS /NC /NS /R:2 /W:1 2>&1
$copyCode = $LASTEXITCODE
Write-Log "robocopy exit $copyCode"
if ($copyCode -ge 8) {{
    Write-Log ("robocopy output: " + (($copyOut | Out-String).Trim()))
    try {{
        Add-Type -AssemblyName PresentationFramework
        [System.Windows.MessageBox]::Show("Update failed during file copy (robocopy exit $copyCode).`nPlease reinstall manually.", "WinWhisper Flow Updater", 0, 48) | Out-Null
    }} catch {{ Write-Log "Message box failed: $_" }}
    exit 1
}}
Remove-Item -Recurse -Force '{temp_root}' -ErrorAction SilentlyContinue
try {{
    Start-Process -FilePath $exePath -WorkingDirectory $appDir
    Write-Log "Restarted $exePath"
}} catch {{
    Write-Log "Restart failed: $_"
}}
Remove-Item -LiteralPath $PSCommandPath -Force -ErrorAction SilentlyContinue
"#
    );
    fs::write(&script_path, ps).map_err(|e| format!("Could not write updater script: {e}"))?;
    Ok(script_path)
}

#[cfg(not(target_os = "windows"))]
pub fn write_updater_script(install_dir: &Path, update_dir: &Path) -> Result<PathBuf, String> {
    let exe = install_dir.join("WinWhisperFlow");
    let script_path = std::env::temp_dir().join("WinWhisperFlow-Updater.sh");
    let sq = |s: &str| s.replace('\'', "'\\''");
    let app_dir = sq(&install_dir.to_string_lossy());
    let src_dir = sq(&update_dir.to_string_lossy());
    let exe_path = sq(&exe.to_string_lossy());
    let temp_root = sq(&update_temp_dir().to_string_lossy());
    let pid = std::process::id();
    let sh = format!(
        "#!/bin/sh\n\
APP='{app_dir}'\nSRC='{src_dir}'\nEXE='{exe_path}'\nTEMP='{temp_root}'\n\
i=0\nwhile kill -0 {pid} 2>/dev/null && [ $i -lt 60 ]; do sleep 0.5; i=$((i+1)); done\n\
cp -R \"$SRC\"/. \"$APP\"/ || exit 1\n\
rm -rf \"$TEMP\"\n\
chmod +x \"$EXE\" 2>/dev/null\n\
nohup \"$EXE\" >/dev/null 2>&1 &\n\
rm -f \"$0\"\n"
    );
    fs::write(&script_path, sh).map_err(|e| format!("Could not write updater script: {e}"))?;
    Ok(script_path)
}

#[cfg(target_os = "windows")]
pub fn launch_updater(script_path: &Path, elevate: bool) -> Result<(), String> {
    let arg = format!(
        "-NoProfile -ExecutionPolicy Bypass -File \"{}\"",
        script_path.to_string_lossy()
    );
    if elevate {
        let ps = format!(
            "Start-Process -FilePath 'powershell.exe' -ArgumentList '{}' -Verb RunAs",
            arg.replace('\'', "''")
        );
        let status = hidden_command("powershell.exe")
            .args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-Command", &ps])
            .output()
            .map_err(|e| format!("Could not launch updater: {e}"))?;
        if !status.status.success() {
            return Err("Administrator permission is needed to update this install.".into());
        }
    } else {
        hidden_command("powershell.exe")
            .arg("-NoProfile")
            .arg("-NonInteractive")
            .arg("-ExecutionPolicy")
            .arg("Bypass")
            .arg("-File")
            .arg(script_path)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| format!("Could not launch updater: {e}"))?;
    }
    Ok(())
}

#[cfg(not(target_os = "windows"))]
pub fn launch_updater(script_path: &Path, _elevate: bool) -> Result<(), String> {
    Command::new("sh")
        .arg(script_path)
        .spawn()
        .map_err(|e| format!("Could not launch updater: {e}"))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_comparison() {
        assert!(is_newer("1.2.0", "1.1.9"));
        assert!(is_newer("v2.0.0", "1.9.9"));
        assert!(!is_newer("1.0.0", "1.0.0"));
        assert!(!is_newer("0.9.0", "1.0.0"));
        assert!(!is_newer("garbage", "1.0.0"));
        assert_eq!(parse_version("v1.2.3-beta"), Some((1, 2, 3)));
        assert_eq!(parse_version("1.4"), Some((1, 4, 0)));
        assert_eq!(parse_version("1.2.3.4"), Some((1, 2, 3)));
        assert_eq!(parse_version(""), None);
    }

    #[test]
    fn release_parsing() {
        let json = r#"{
            "tag_name": "v1.5.0",
            "body": "Notes here",
            "assets": [
                {"name": "other.zip", "browser_download_url": "https://x/other.zip"},
                {"name": "WinWhisperFlow-portable.zip", "browser_download_url": "https://x/portable.zip"}
            ]
        }"#;
        let info = parse_release(json).unwrap();
        assert_eq!(info.version, "1.5.0");
        assert_eq!(info.download_url, "https://x/portable.zip");
        assert_eq!(info.notes, "Notes here");
        assert!(parse_release(r#"{"tag_name":"v1.0.0","assets":[]}"#).is_none());
        assert!(parse_release("not json").is_none());
        let no_body = parse_release(
            r#"{"tag_name":"v1.0.0","assets":[{"name":"WinWhisperFlow-portable.zip","browser_download_url":"https://x/a.zip"}]}"#,
        )
        .unwrap();
        assert_eq!(no_body.notes, "");
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn registry_output_parsing() {
        let text = "\r\nHKEY_CURRENT_USER\\Software\\WinWhisperFlow\r\n    InstallDir    REG_SZ    C:\\Apps\\WinWhisperFlow\r\n";
        assert_eq!(
            parse_reg_install_dir(text).as_deref(),
            Some("C:\\Apps\\WinWhisperFlow")
        );
        assert!(parse_reg_install_dir("nothing").is_none());
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn updater_script_escapes_quotes() {
        let dir = std::env::temp_dir().join("wwf upd'ate");
        let script = write_updater_script(&dir, &dir).unwrap();
        let body = fs::read_to_string(&script).unwrap();
        assert!(body.contains("wwf upd''ate"));
        assert!(body.contains("robocopy"));
        let _ = fs::remove_file(script);
    }
}
