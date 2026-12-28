"""Offline Windows Rust benchmarks and portable analysis of archived samples."""

import argparse
import base64
import csv
import datetime as dt
import hashlib
import json
import math
import os
from pathlib import Path
import platform
import shutil
import statistics
import subprocess as sp
import tempfile
import time

HERE = Path(__file__).resolve().parent
ROOT = HERE.parent
BUILD = ROOT / "target" / "bench"
ARCHIVE = HERE / "results-0.1.0-rc0"
VERSION = json.loads((ROOT / "tauri.conf.json").read_text(encoding="utf8"))["version"]
EXE = ROOT / "target" / "release" / "csu-pulse.exe"
BEIJING = dt.timezone(dt.timedelta(hours=8))
PROFILE = dict(
    username="fixture", lon=112.9362, lat=28.1615, place_name="测试校区",
    scatter_radius_m=15, hour=20, minute=0, until_date="2099-06-30",
    desktop_alert=False, alert_on_success=False, webhook_url="", webhook_driver="auto",
)
CLI = {
    "version": ["version"],
    "info": ["info"],
    "done": ["punch", "--auto"],
    "paused": ["punch", "--auto"],
    "retire": ["punch", "--auto"],
}
CASES = {
    "profile": (json.dumps(PROFILE, ensure_ascii=False), "fixture"),
    "session": (
        "e30." + base64.urlsafe_b64encode(b'{"exp":4102444800}').decode().rstrip("=") + ".sig",
        "true",
    ),
    "callback": (
        "<script>var uid = '20260001'; var lzc='tk+9=';</script>",
        "https://zhxg.csu.edu.cn/znzhxgpt_h5/?uid=20260001&lzc=tk%2B9%3D",
    ),
    "payload": (
        '{"paramsData":{"dklb":"PA"}}',
        "d60b94d945c69151042e9de9b8daf39fdb7b91a88f399ab936ee2b6d0baa7d7b",
    ),
}
LABELS = dict(
    version="版本查询", info="状态查询", done="今日已完成", paused="今日已暂停",
    retire="到期写回", profile="配置解析与校验", session="会话过期检查",
    callback="回调脚本解析", payload="查询体序列化与加密",
)


def check(condition, message):
    if not condition:
        raise RuntimeError(message)


def build_driver(tmp):
    # Only the temporary copy exposes private helpers to the timing driver.
    shutil.copytree(ROOT / "core", tmp / "core")
    for name in ("LICENSE", "Cargo.lock"):
        shutil.copy(ROOT / name, tmp)
    release = (ROOT / "Cargo.toml").read_text(encoding="utf8").split("[profile.release]", 1)[1]
    (tmp / "Cargo.toml").write_text(
        '[workspace]\nmembers=["core"]\nresolver="2"\n[profile.release]\n' + release,
        encoding="utf8",
    )
    src = tmp / "core" / "src"
    with (src / "portal.rs").open("a", encoding="utf8") as f:
        f.write(
            "\npub fn bench_script(s:&str)->Option<String>{script(s)}\n"
            "pub fn bench_payload(v:&Value,k:&str)->Result<String>{payload(v,k)}\n"
        )
    with (src / "lib.rs").open("a", encoding="utf8") as f:
        f.write("\npub use portal::{bench_script,bench_payload};\n")
    shutil.copy(HERE / "rust_main.txt", src / "main.rs")
    sp.run(
        ["cargo", "build", "--offline", "--release", "--bin", "pulse-core"],
        cwd=tmp, env=dict(os.environ, CARGO_TARGET_DIR=str(ROOT / "target")), check=True,
    )
    return ROOT / "target" / "release" / "pulse-core.exe"


def prepare(home, case):
    home.mkdir(exist_ok=True)
    day = dt.datetime.now(BEIJING).date().isoformat()
    journal = dict(
        completed_day=day if case == "done" else "",
        paused_day=day if case == "paused" else "",
        retired=False,
    )
    profile = PROFILE | ({"until_date": "2000-01-01"} if case == "retire" else {})
    (home / "profile.json").write_text(json.dumps(profile, ensure_ascii=False), encoding="utf8")
    (home / "journal.json").write_text(json.dumps(journal), encoding="utf8")
    (home / "pulse.log").write_bytes(b"")
    return day


def process(case, home):
    import win32event
    import win32process

    day = prepare(home, case)
    env = dict(os.environ, CSU_PULSE_HOME=str(home))
    cmd = [str(EXE), *CLI[case]]
    start = time.perf_counter_ns()
    with sp.Popen(cmd, env=env, cwd=home, stdout=sp.PIPE, stderr=sp.PIPE,
                  creationflags=sp.CREATE_NO_WINDOW) as p:
        # The fixtures emit less than 4 KiB; avoid timing reader threads.
        try:
            if win32event.WaitForSingleObject(int(p._handle), 10000) != 0:
                raise TimeoutError(case)
            elapsed = time.perf_counter_ns() - start
            peak = win32process.GetProcessMemoryInfo(int(p._handle))["PeakWorkingSetSize"]
        except BaseException:
            p.kill()
            raise
        output, error = p.stdout.read(), p.stderr.read()
    check(p.returncode == 0 and not error, (case, p.returncode, error))
    check(dt.datetime.now(BEIJING).date().isoformat() == day, "midnight; rerun")
    if case == "version":
        check(output.strip() == f"csu-pulse {VERSION}".encode(), output)
    elif case == "info":
        info = json.loads(output)
        check(info["today"] == day and info["profile"]["username"] == "fixture"
              and info["isolated"] and not info["schedule"]["armed"], "unexpected info")
    else:
        after = json.loads((home / "journal.json").read_text(encoding="utf8"))
        check(not output and after["retired"] == (case == "retire"), (case, after))
        if case != "retire":
            key = {"done": "completed_day", "paused": "paused_day"}[case]
            check(after[key] == day and (home / "pulse.log").stat().st_size == 0,
                  "unexpected execution")
    check(peak > 0, "no peak memory data")
    return dict(ns_per_op=elapsed, peak_ws_bytes=peak, iterations=1)


def micro(exe, case, path, n):
    out = sp.check_output([exe, case, str(n), path], timeout=30, text=True)
    ns, result = out.splitlines()
    check(int(ns) > 0, (case, "zero elapsed time"))
    check(result == CASES[case][1], (case, result))
    return dict(ns_per_op=int(ns) / n, peak_ws_bytes="", iterations=n)


def collect(tmp, args):
    driver = build_driver(tmp)
    rows = []
    for case in [*CASES, *CLI]:
        print(case, flush=True)
        if case in CASES:
            path = tmp / (case + ".txt")
            path.write_text(CASES[case][0], encoding="utf8")
            pilot = micro(driver, case, path, 100)["ns_per_op"]
            count = max(20, min(500000, round(25_000_000 / pilot)))
        repeats = args.runs if case in CLI else args.batches
        for i in range(-args.warmup, repeats):
            if case in CLI:
                data = process(case, tmp / case)
            else:
                data = micro(driver, case, path, count)
            if i >= 0:
                rows.append(dict(case=case, lang="Rust", pair=i, order=0, **data))
    return rows


def summarize(rows):
    def stats(values, scale, digits):
        xs = sorted(float(v) / scale for v in values)
        median = statistics.median(xs)
        p95 = xs[math.ceil(0.95 * len(xs)) - 1]
        return f"{median:.{digits}f} | {p95:.{digits}f}"

    lines = [
        "| 场景 | 实现 | 次数或批数 | 单位 | 中位数 | P95 | 峰值工作集中位数 (MiB) | 峰值工作集 P95 (MiB) |",
        "|---|---|---:|---|---:|---:|---:|---:|",
    ]
    for case, label in LABELS.items():
        for lang in sorted({r["lang"] for r in rows}):
            group = [r for r in rows if r["case"] == case and r["lang"] == lang]
            check(group, f"missing samples: {case} {lang}")
            scale, unit = (1e6, "ms") if case in CLI else (1e3, "µs")
            timing = stats((r["ns_per_op"] for r in group), scale, 3)
            memory = "— | —"
            if case in CLI:
                memory = stats((r["peak_ws_bytes"] for r in group), 2**20, 2)
            lines.append(f"| {label} | {lang} | {len(group)} | {unit} | {timing} | {memory} |")
    return "\n".join(lines) + "\n"


def main():
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--replay", action="store_true", help="summarize the archived CSV without running binaries")
    ap.add_argument("--runs", type=int, default=360)
    ap.add_argument("--batches", type=int, default=30)
    ap.add_argument("--warmup", type=int, default=6)
    ap.add_argument("--out", type=Path, default=HERE / "local-results")
    args = ap.parse_args()
    if args.replay:
        with (ARCHIVE / "samples.csv").open(encoding="utf8", newline="") as f:
            print(summarize(list(csv.DictReader(f))), end="")
        return
    if os.name != "nt" or not EXE.is_file():
        ap.error("Build the Windows release first: cargo build --release --locked")
    if min(args.runs, args.batches) < 2 or args.warmup < 1:
        ap.error("need >= 2 runs and batches and >= 1 warmup")
    if args.out.resolve().is_relative_to(ARCHIVE.resolve()):
        ap.error("the published benchmark directory is read-only")
    BUILD.mkdir(exist_ok=True, parents=True)
    args.out.mkdir(exist_ok=True, parents=True)
    with tempfile.TemporaryDirectory(dir=BUILD) as d:
        rows = collect(Path(d), args)
    with (args.out / "samples.csv").open("w", newline="", encoding="utf8") as f:
        writer = csv.DictWriter(f, fieldnames=rows[0])
        writer.writeheader()
        writer.writerows(rows)
    env = dict(
        cpu=platform.processor(), system=platform.platform(), python=platform.python_version(),
        rust=sp.check_output(["rustc", "-V"], text=True).strip(), version=VERSION,
        generated=dt.datetime.now(BEIJING).isoformat(), warmup=args.warmup,
        Rust=dict(bytes=EXE.stat().st_size, sha256=hashlib.sha256(EXE.read_bytes()).hexdigest()),
    )
    (args.out / "environment.json").write_text(json.dumps(env, indent=2), encoding="utf8")
    title = f"# CSU Pulse · Rust {VERSION} 本机离线复测\n\n"
    (args.out / "report.md").write_text(title + summarize(rows), encoding="utf8")
    print(args.out.resolve())


if __name__ == "__main__":
    main()
