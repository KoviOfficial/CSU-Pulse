#![cfg_attr(windows, windows_subsystem = "windows")]
use anyhow::{bail, ensure, Context, Result};
use pulse_core::{now, Decision, Journal, Notice, Portal, Profile, Vault};
use serde::{de::DeserializeOwned, Serialize};
use serde_json::{json, Value};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
};
#[cfg(windows)]
mod windows;
#[cfg(windows)]
use windows as os;
#[cfg(any(target_os = "macos", test))]
#[allow(dead_code)]
mod macos;
#[cfg(target_os = "macos")]
use macos as os;

fn escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}
fn atomic(path: &Path, data: &[u8]) -> Result<()> {
    let mut tmp = tempfile::NamedTempFile::new_in(path.parent().context("无父目录")?)?;
    tmp.write_all(data)?;
    tmp.as_file().sync_all()?;
    tmp.persist(path)?;
    Ok(())
}
fn stamp() -> String {
    now().format("%Y-%m-%d %H:%M:%S").to_string()
}
mod storage;
use storage::Store;
mod schedule;
use schedule::Status;
mod commands;
use commands::Operation;
fn dispatch(op: Operation, input: Value) -> Result<Value> {
    let store = Store::open()?;
    let result = store.run(op, input);
    if let Err(e) = &result {
        store.log(&format!("[ERR] {e}"))
    }
    result
}
#[tauri::command]
async fn execute(op: Operation, input: Value) -> Result<Value, String> {
    if op == Operation::Auto {
        return Err("仅限系统任务".into());
    }
    tauri::async_runtime::spawn_blocking(move || dispatch(op, input).map_err(|e| e.to_string()))
        .await
        .map_err(|e| e.to_string())?
}
#[tauri::command]
fn close_window(window: tauri::Window) {
    let _ = window.close();
}
fn main() {
    #[cfg(all(windows, target_env = "msvc"))]
    {
        use windows_sys::Win32::System::LibraryLoader::{
            SetDefaultDllDirectories, LOAD_LIBRARY_SEARCH_SYSTEM32,
        };
        // Delayed imports are system components. Never resolve them from the working directory.
        if unsafe { SetDefaultDllDirectories(LOAD_LIBRARY_SEARCH_SYSTEM32) } == 0 {
            eprintln!("无法设置系统组件加载路径");
            std::process::exit(1);
        }
    }
    let args: Vec<_> = std::env::args().skip(1).collect();
    if args.is_empty() || args == ["ui"] || args == ["console"] {
        tauri::Builder::default()
            .invoke_handler(tauri::generate_handler![execute, close_window])
            .run(tauri::generate_context!())
            .expect("桌面窗口启动失败");
        return;
    }
    let auto = args == ["punch", "--auto"];
    #[cfg(windows)]
    if !auto {
        unsafe {
            windows_sys::Win32::System::Console::AttachConsole(u32::MAX);
        }
    }
    if args.len() > 1 && !auto {
        eprintln!("参数无效");
        std::process::exit(2)
    }
    let op = match args[0].as_str() {
        "license" | "--license" => {
            println!("{}", include_str!("../LICENSE"));
            return;
        }
        "punch" if auto => Operation::Auto,
        "punch" if args.len() == 1 => Operation::Punch,
        "info" => Operation::Info,
        "arm" => Operation::Arm,
        "disarm" => Operation::Disarm,
        "check" => Operation::Verify,
        "notify-test" => Operation::TestAlerts,
        "version" | "-v" | "--version" => {
            println!("csu-pulse {}", env!("CARGO_PKG_VERSION"));
            return;
        }
        _ => {
            println!("csu-pulse [ui | punch [--auto] | info | arm | disarm | check | notify-test | version | license]");
            if args != ["--help"] {
                std::process::exit(2)
            }
            return;
        }
    };
    match dispatch(op, Value::Null) {
        Ok(v) if !auto => {
            if op == Operation::Info {
                println!("{v:#}")
            } else {
                println!("{}", v["message"].as_str().unwrap_or_default())
            }
        }
        Err(e) => {
            if !auto {
                eprintln!("{e:#}")
            }
            std::process::exit(1)
        }
        _ => {}
    }
}
#[test]
fn isolated_lifecycle() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let s = Store {
        dir: temp.path().into(),
        isolated: true,
    };
    let snap = s.run(Operation::Snapshot, Value::Null)?;
    assert_eq!(snap["profile"]["hour"], 20);
    let lock = s.lock()?;
    assert!(s.lock().is_err());
    drop(lock);
    s.run(
        Operation::Profile,
        json!({"profile":{"until_date":"2000-01-01"}}),
    )?;
    s.run(Operation::Auto, Value::Null)?;
    assert!(s.read::<Journal>("journal.json")?.retired);
    s.run(Operation::Profile, json!({"profile":{"until_date":""}}))?;
    s.write(
        "journal.json",
        &json!({"completed_day":now().date_naive().to_string()}),
    )?;
    assert_eq!(
        s.run(Operation::Auto, Value::Null)?["message"],
        "今日已完成"
    );
    assert!(s.run(Operation::Arm, Value::Null).is_err());

    assert!(!s.dir.join("vault.dpapi").exists());
    Ok(())
}
