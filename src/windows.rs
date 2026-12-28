use super::*;
use std::{
    os::windows::process::CommandExt,
    process::Command,
    ptr::{null, null_mut},
};
use windows_sys::Win32::{Foundation::LocalFree, Security::Cryptography::*};
pub const BACKEND: &str = "Windows DPAPI";
pub const TASK: &str = "CSUPulseAgent";
pub fn home() -> Result<PathBuf> {
    Ok(PathBuf::from(std::env::var("APPDATA")?).join("csu-pulse"))
}
fn crypt(raw: &[u8], save: bool) -> Result<Vec<u8>> {
    let input = CRYPT_INTEGER_BLOB {
        cbData: raw.len().try_into()?,
        pbData: raw.as_ptr().cast_mut(),
    };
    let mut out = CRYPT_INTEGER_BLOB {
        cbData: 0,
        pbData: null_mut(),
    };
    // DPAPI borrows input for this call and allocates output with LocalAlloc.
    unsafe {
        let result = if save {
            CryptProtectData(
                &input,
                null(),
                null(),
                null(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out,
            )
        } else {
            CryptUnprotectData(
                &input,
                null_mut(),
                null(),
                null(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out,
            )
        };
        if result == 0 {
            return Err(std::io::Error::last_os_error().into());
        }
        ensure!(!out.pbData.is_null(), "DPAPI 无输出");
        let data = std::slice::from_raw_parts(out.pbData, out.cbData as usize).to_vec();
        LocalFree(out.pbData.cast());
        Ok(data)
    }
}
pub fn load(dir: &Path) -> Result<Vault> {
    let path = dir.join("vault.dpapi");
    if !path.try_exists()? {
        return Ok(Vault::default());
    }
    Ok(serde_json::from_slice(&crypt(&fs::read(path)?, false)?)?)
}
pub fn save(dir: &Path, v: &Vault) -> Result<()> {
    atomic(
        &dir.join("vault.dpapi"),
        &crypt(&serde_json::to_vec(v)?, true)?,
    )
}
pub fn clear(dir: &Path) -> Result<()> {
    let path = dir.join("vault.dpapi");
    if path.try_exists()? {
        fs::remove_file(path)?
    }
    Ok(())
}
fn hidden(exe: &str) -> Command {
    let mut c = Command::new(
        PathBuf::from(std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into()))
            .join("System32")
            .join(exe),
    );
    c.creation_flags(0x08000000);
    c
}
fn task(args: &[&str]) -> Result<()> {
    let out = hidden("schtasks.exe").args(args).output()?;
    ensure!(
        out.status.success(),
        "任务计划操作失败 {} {}",
        out.status,
        String::from_utf8_lossy(&out.stderr)
    );
    Ok(())
}
// Read the registered definition, including disabled tasks. Never evaluate user text as script.
const INSPECT: &str = r#"
$ErrorActionPreference='Stop'
$s=New-Object -ComObject Schedule.Service
$s.Connect()
try {$task=$s.GetFolder('\').GetTask($env:PULSE_TASK)}
catch {if ($_.Exception.HResult -in -2147024894,-2147024893) {exit 10}; throw}
if (!$task.Enabled) {exit 11}
$d=$task.Definition
if ($d.Triggers.Count -ne 1 -or $d.Actions.Count -ne 1) {exit 12}
$t=$d.Triggers.Item(1)
$a=$d.Actions.Item(1)
if (!$t.Enabled) {exit 11}
if ($a.Path -ne $env:PULSE_EXE -or $a.Arguments -ne 'punch --auto' -or $t.Type -ne 2 -or $t.DaysInterval -ne 1 -or $t.EndBoundary) {exit 12}
if ($t.StartBoundary -notmatch '(Z|[+-]\d\d:\d\d)$') {exit 12}
$start=([DateTimeOffset]::Parse($t.StartBoundary)).ToOffset([TimeSpan]::FromHours(8))
if ($start.Hour*60+$start.Minute -ne [int]$env:PULSE_START) {exit 12}
if ([int]$env:PULSE_DURATION -gt 5) {
 if (!$t.Repetition.Interval -or !$t.Repetition.Duration) {exit 12}
 if ([Xml.XmlConvert]::ToTimeSpan($t.Repetition.Interval).TotalMinutes -ne 5 -or [Xml.XmlConvert]::ToTimeSpan($t.Repetition.Duration).TotalMinutes -ne [int]$env:PULSE_DURATION) {exit 12}
} elseif ($t.Repetition.Interval) {exit 12}
exit 0
"#;
pub fn inspect(p: &Profile, exe: &Path) -> Result<Status> {
    inspect_named(p, exe, TASK)
}
fn inspect_named(p: &Profile, exe: &Path, name: &str) -> Result<Status> {
    let r = hidden(r"WindowsPowerShell\v1.0\powershell.exe")
        .env("PULSE_TASK", name)
        .env("PULSE_EXE", exe)
        .env("PULSE_START", p.start().to_string())
        .env("PULSE_DURATION", (p.slots().count() * 5).to_string())
        .args(["-NoProfile", "-NonInteractive", "-Command", INSPECT])
        .output()?;
    Ok(match r.status.code() {
        Some(0) => Status::Ready,
        Some(10) => Status::Missing,
        Some(11) => Status::Disabled,
        Some(12) => Status::Mismatch,
        _ => Status::Unknown,
    })
}
pub fn disarm() -> Result<()> {
    task(&["/Delete", "/TN", TASK, "/F"])
}
fn xml(p: &Profile, exe: &Path) -> String {
    let date = now().date_naive();
    let minutes = p.slots().count() * 5;
    let repeat = if minutes > 5 {
        format!("<Repetition><Interval>PT5M</Interval><Duration>PT{minutes}M</Duration><StopAtDurationEnd>false</StopAtDurationEnd></Repetition>")
    } else {
        String::new()
    };
    let (h, m, path) = (p.hour, p.minute, escape(&exe.to_string_lossy()));
    format!(
        r#"<?xml version="1.0" encoding="UTF-16"?>
<Task version="1.2" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">
<Triggers><CalendarTrigger>{repeat}<StartBoundary>{date}T{h:02}:{m:02}:00+08:00</StartBoundary>
<Enabled>true</Enabled><ScheduleByDay><DaysInterval>1</DaysInterval></ScheduleByDay></CalendarTrigger></Triggers>
<Principals><Principal id="Author"><LogonType>InteractiveToken</LogonType><RunLevel>LeastPrivilege</RunLevel></Principal></Principals>
<Settings><MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy><DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries>
<StopIfGoingOnBatteries>false</StopIfGoingOnBatteries><StartWhenAvailable>true</StartWhenAvailable>
<Hidden>true</Hidden><ExecutionTimeLimit>PT3M</ExecutionTimeLimit></Settings>
<Actions Context="Author"><Exec><Command>{path}</Command><Arguments>punch --auto</Arguments></Exec></Actions></Task>"#
    )
}
fn task_xml(p: &Profile, exe: &Path) -> Result<tempfile::TempPath> {
    let mut tmp = tempfile::Builder::new()
        .suffix(".xml")
        .tempfile_in(exe.parent().unwrap())?;
    let bytes: Vec<_> = std::iter::once(0xfeff)
        .chain(xml(p, exe).encode_utf16())
        .flat_map(u16::to_le_bytes)
        .collect();
    tmp.write_all(&bytes)?;
    // Close the writer before schtasks opens the XML, but keep it until /Create returns.
    Ok(tmp.into_temp_path())
}
pub fn arm(p: &Profile, exe: &Path) -> Result<()> {
    let tmp = task_xml(p, exe)?;
    task(&[
        "/Create",
        "/TN",
        TASK,
        "/XML",
        tmp.to_str().context("路径编码无效")?,
        "/F",
    ])
}
pub fn notify(title: &str, body: &str) -> Result<()> {
    let out=hidden(r"WindowsPowerShell\v1.0\powershell.exe").env("PULSE_TITLE",title).env("PULSE_TEXT",body).args(["-NoProfile","-NonInteractive","-Command",r#"
$ErrorActionPreference='Stop'
[Windows.UI.Notifications.ToastNotificationManager,Windows.UI.Notifications,ContentType=WindowsRuntime] | Out-Null
$xml=[Windows.UI.Notifications.ToastNotificationManager]::GetTemplateContent([Windows.UI.Notifications.ToastTemplateType]::ToastText02)
$nodes=$xml.GetElementsByTagName('text')
$nodes.Item(0).InnerText=$env:PULSE_TITLE
$nodes.Item(1).InnerText=$env:PULSE_TEXT
[Windows.UI.Notifications.ToastNotificationManager]::CreateToastNotifier('Windows PowerShell').Show([Windows.UI.Notifications.ToastNotification]::new($xml))
"#]).output()?;
    ensure!(out.status.success(), "系统通知失败");
    Ok(())
}
#[test]
fn task_xml_allows_exclusive_read() -> Result<()> {
    use std::os::windows::fs::OpenOptionsExt;
    let dir = tempfile::tempdir()?;
    let exe = dir.path().join("fixture.exe");
    let tmp = task_xml(&Profile::default(), &exe)?;
    let path = tmp.to_path_buf();
    fs::OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(&path)?;
    drop(tmp);
    assert!(!path.try_exists()?);
    Ok(())
}
#[test]
fn task_format() {
    let s = xml(&Profile::default(), Path::new("中文 & App.exe"));
    assert!(
        s.contains("T20:00:00+08:00")
            && s.contains("PT240M")
            && s.contains("中文 &amp; App.exe")
            && s.contains("punch --auto")
    )
}
#[test]
fn dpapi_roundtrip() -> Result<()> {
    let d = tempfile::tempdir()?;
    let v = Vault {
        password: "fixture-password".into(),
        ..Default::default()
    };
    save(d.path(), &v)?;
    assert!(load(d.path())? == v);
    clear(d.path())?;
    assert!(!load(d.path())?.configured());
    Ok(())
}

#[test]
fn missing_task_is_not_query_failure() -> Result<()> {
    let name = format!("CSU-Pulse-Test-Missing-{}", std::process::id());
    assert_eq!(
        inspect_named(&Profile::default(), Path::new("fixture.exe"), &name)?,
        Status::Missing
    );
    Ok(())
}
#[test]
fn encrypted_migration() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let store = Store {
        dir: temp.path().into(),
        isolated: false,
    };
    let path = store.dir.join("profile.json");
    fs::write(
        &path,
        br#"{"webhook_url":"https://example.invalid/fixture-secret"}"#,
    )?;
    let mut p: Profile = store.read("profile.json")?;
    store.migrate(&mut p)?;
    assert!(!fs::read_to_string(path)?.contains("fixture-secret"));
    assert_eq!(
        store.vault()?.webhook_url,
        "https://example.invalid/fixture-secret"
    );
    assert!(!fs::read(store.dir.join("vault.dpapi"))?
        .windows(14)
        .any(|w| w == b"fixture-secret"));
    Ok(())
}

#[test]
fn read_only_task_inspection() -> Result<()> {
    // Validate against an in-memory Task Scheduler definition, never register it.
    let p = Profile::default();
    let path = Path::new(r"C:\CSU Pulse\csu-pulse.exe");
    let suffix = INSPECT.split_once("$d=$task.Definition").unwrap().1;
    let script=format!("$ErrorActionPreference='Stop'\n$s=New-Object -ComObject Schedule.Service\n$s.Connect()\n$d=$s.NewTask(0)\n$d.XmlText=$env:PULSE_XML\n{suffix}");
    for (start, expected) in [("1200", 0), ("1210", 12)] {
        let result = hidden(r"WindowsPowerShell\v1.0\powershell.exe")
            .env("PULSE_XML", xml(&p, path))
            .env("PULSE_EXE", path)
            .env("PULSE_START", start)
            .env("PULSE_DURATION", "240")
            .args(["-NoProfile", "-NonInteractive", "-Command", &script])
            .output()?;
        assert_eq!(
            result.status.code(),
            Some(expected),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
    }
    Ok(())
}
