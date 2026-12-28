use super::*;
use base64::{engine::general_purpose::STANDARD, Engine};

use std::process::{Command, Stdio};
pub const BACKEND: &str = "macOS Keychain";
pub const TASK: &str = "io.github.csupulse.agent";
const SERVICE: &str = "io.github.csupulse.vault";
const ACCOUNT: &str = "csu-pulse";
fn user() -> Result<PathBuf> {
    Ok(PathBuf::from(std::env::var("HOME")?))
}
pub fn home() -> Result<PathBuf> {
    Ok(user()?.join("Library/Application Support/csu-pulse"))
}
pub fn load(_: &Path) -> Result<Vault> {
    let r = Command::new("/usr/bin/security")
        .args(["find-generic-password", "-a", ACCOUNT, "-s", SERVICE, "-w"])
        .output()?;
    if r.status.code() == Some(44) {
        return Ok(Vault::default());
    }
    ensure!(r.status.success(), "钥匙串读取失败");
    Ok(serde_json::from_slice(
        &STANDARD.decode(std::str::from_utf8(&r.stdout)?.trim())?,
    )?)
}
pub fn save(_: &Path, v: &Vault) -> Result<()> {
    let mut child = Command::new("/usr/bin/security")
        .arg("-i")
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    let b64 = STANDARD.encode(serde_json::to_vec(v)?);
    writeln!(
        child.stdin.take().context("钥匙串输入失败")?,
        "add-generic-password -U -a {ACCOUNT} -s {SERVICE} -w {b64}"
    )?;
    ensure!(
        child.wait()?.success() && load(Path::new(""))? == *v,
        "钥匙串保存失败"
    );
    Ok(())
}
pub fn clear(_: &Path) -> Result<()> {
    let r = Command::new("/usr/bin/security")
        .args(["delete-generic-password", "-a", ACCOUNT, "-s", SERVICE])
        .output()?;
    ensure!(
        r.status.success() || r.status.code() == Some(44),
        "钥匙串清除失败"
    );
    Ok(())
}
fn plist() -> Result<PathBuf> {
    Ok(user()?.join(format!("Library/LaunchAgents/{TASK}.plist")))
}
fn domain() -> Result<String> {
    let r = Command::new("/usr/bin/id").arg("-u").output()?;
    ensure!(r.status.success(), "无法取得用户 ID");
    Ok(format!("gui/{}", std::str::from_utf8(&r.stdout)?.trim()))
}
fn launch(action: &str, target: &str) -> Result<()> {
    let r = Command::new("/bin/launchctl")
        .arg(action)
        .arg(target)
        .output()?;
    ensure!(
        r.status.success(),
        "launchctl {action} 失败 {}",
        String::from_utf8_lossy(&r.stderr)
    );
    Ok(())
}
pub fn armed() -> bool {
    domain().is_ok_and(|d| launch("print", &format!("{d}/{TASK}")).is_ok())
}
pub fn disarm() -> Result<()> {
    let path = plist()?;
    if path.try_exists()? {
        fs::remove_file(path)?
    }
    if armed() {
        launch("bootout", &format!("{}/{TASK}", domain()?))?
    }
    Ok(())
}
// Minute-only triggers remain aligned across UTC offsets divisible by five minutes.
// The core checks Beijing time on every wake, including after DST changes.
fn definition(p: &Profile, exe: &Path) -> String {
    let mut slots = String::new();
    for minute in (p.minute % 5..60).step_by(5) {
        slots.push_str(&format!(
            "<dict><key>Minute</key><integer>{minute}</integer></dict>"
        ));
    }
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0"><dict><key>Label</key><string>{TASK}</string>
<key>ProgramArguments</key><array><string>{}</string><string>punch</string><string>--auto</string></array>
<key>StartCalendarInterval</key><array>{slots}</array></dict></plist>"#,
        escape(&exe.to_string_lossy())
    )
}
pub fn inspect(p: &Profile, exe: &Path) -> Result<Status> {
    let path = plist()?;
    let d = domain()?;
    let r = Command::new("/bin/launchctl")
        .args(["print", &format!("{d}/{TASK}")])
        .output()?;
    if !r.status.success() {
        if !path.try_exists()? && r.status.code() == Some(113) {
            return Ok(Status::Missing);
        }
        if path.try_exists()? && r.status.code() == Some(113) {
            return Ok(Status::Disabled);
        }
        return Ok(Status::Unknown);
    }
    if !path.try_exists()?
        || fs::read_to_string(path)? != definition(p, exe)
        || !String::from_utf8_lossy(&r.stdout).contains(exe.to_string_lossy().as_ref())
    {
        return Ok(Status::Mismatch);
    }
    Ok(Status::Ready)
}
pub fn arm(p: &Profile, exe: &Path) -> Result<()> {
    let path = plist()?;
    fs::create_dir_all(path.parent().unwrap())?;
    let text = definition(p, exe);
    let d = domain()?;
    atomic(&path, text.as_bytes())?;
    if armed() {
        launch("bootout", &format!("{d}/{TASK}"))?
    }
    let r = Command::new("/bin/launchctl")
        .args(["bootstrap", &d])
        .arg(path)
        .output()?;
    ensure!(
        r.status.success(),
        "launchd 注册失败 {}",
        String::from_utf8_lossy(&r.stderr)
    );
    Ok(())
}
pub fn notify(title: &str, body: &str) -> Result<()> {
    let r = Command::new("/usr/bin/osascript")
        .args([
            "-e",
            "on run argv",
            "-e",
            "display notification (item 2 of argv) with title (item 1 of argv)",
            "-e",
            "end run",
            title,
            body,
        ])
        .output()?;
    ensure!(r.status.success(), "系统通知失败");
    Ok(())
}

#[test]
fn timezone_independent() {
    let text = definition(
        &Profile {
            minute: 17,
            ..Default::default()
        },
        Path::new("/a/app"),
    );
    assert!(!text.contains("<key>Hour"));
    assert_eq!(text.matches("<key>Minute").count(), 12);
    assert!(text.contains("<integer>17</integer>"));
}
