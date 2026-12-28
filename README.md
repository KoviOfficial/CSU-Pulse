# CSU Pulse · 中南大学平安打卡

[![CI](https://github.com/KoviOfficial/CSU-Pulse/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/KoviOfficial/CSU-Pulse/actions/workflows/ci.yml)
[![预发布版本](https://img.shields.io/badge/pre--release-v0.1.0--rc1-orange)](https://github.com/KoviOfficial/CSU-Pulse/releases/tag/v0.1.0-rc1)
[![Windows x64](https://img.shields.io/badge/Windows-x64-0078D4)](#快速上手)
[![macOS Universal 2](https://img.shields.io/badge/macOS-Universal_2-24292f)](#macos-安装)
[![Rust + Tauri](https://img.shields.io/badge/Rust-Tauri-24292f?logo=rust)](#编译与打包)

CSU Pulse 是中南大学智慧学工「平安打卡」的非官方客户端。设置好每天的开始时间后，就可以关闭窗口。到点由操作系统启动一次命令行任务，先查询学校记录，只有当天需要打卡且允许提交时才发送请求，提交后再回查结果。

**[Windows 安装版](https://github.com/KoviOfficial/CSU-Pulse/releases/download/v0.1.0-rc1/CSU-Pulse-0.1.0-rc1-Windows-x64-Setup.exe)** · [Windows 免安装版](https://github.com/KoviOfficial/CSU-Pulse/releases/download/v0.1.0-rc1/csu-pulse.exe) · **[macOS 通用版](https://github.com/KoviOfficial/CSU-Pulse/releases/download/v0.1.0-rc1/CSU-Pulse-0.1.0-rc1-macOS-Universal.dmg)** · [所有版本](https://github.com/KoviOfficial/CSU-Pulse/releases)

[快速上手](#快速上手) · [工作原理](#工作原理) · [项目架构](#项目架构) · [编译与打包](#编译与打包) · [命令行](#命令行) · [Benchmark](#benchmark) · [致谢与许可](#致谢与许可)

> 请只使用本人账号，按学校要求如实填写位置和其他信息。**「立即打卡」会尝试真实提交，不是连接测试。** 设备关机、休眠、断网或认证失效都可能影响执行，请以智慧学工当天的记录为准。

## 快速上手

当前候选版 [v0.1.0-rc1](https://github.com/KoviOfficial/CSU-Pulse/releases/tag/v0.1.0-rc1) 提供 Windows x64 和 [macOS 通用版](#macos-安装)。

### Windows 安装

需要 [Microsoft Edge WebView2 Runtime](https://developer.microsoft.com/microsoft-edge/webview2/)。安装版和单文件版任选其一。

| Windows 发布文件 | 用途 |
|---|---|
| [CSU-Pulse-0.1.0-rc1-Windows-x64-Setup.exe](https://github.com/KoviOfficial/CSU-Pulse/releases/download/v0.1.0-rc1/CSU-Pulse-0.1.0-rc1-Windows-x64-Setup.exe) | 安装版，按向导安装后启动 |
| [csu-pulse.exe](https://github.com/KoviOfficial/CSU-Pulse/releases/download/v0.1.0-rc1/csu-pulse.exe) | 单文件版，双击运行，无需安装 |
| [SHA256SUMS.txt](https://github.com/KoviOfficial/CSU-Pulse/releases/download/v0.1.0-rc1/SHA256SUMS.txt) | 两个发布文件的 SHA-256 校验值。可用 `Get-FileHash .\csu-pulse.exe` 核对单文件版 |

两个 Windows 程序均未签名。安装版和单文件版共用同一 Windows 用户的数据目录，单文件版不会把账号和配置放在程序旁边。

### macOS 安装

Apple Silicon 和 Intel Mac 使用同一个 Universal 2 安装包。

1. 下载 [磁盘映像（DMG）](https://github.com/KoviOfficial/CSU-Pulse/releases/download/v0.1.0-rc1/CSU-Pulse-0.1.0-rc1-macOS-Universal.dmg)，打开后将 **CSU Pulse** 拖入「应用程序」，然后推出磁盘映像。也可以下载 [应用压缩包（ZIP）](https://github.com/KoviOfficial/CSU-Pulse/releases/download/v0.1.0-rc1/CSU-Pulse-0.1.0-rc1-macOS-Universal.app.zip)，解压后将应用移到「应用程序」。
2. 可在下载目录运行 `shasum -a 256 CSU-Pulse-0.1.0-rc1-macOS-Universal.dmg`，与 [macOS 校验文件](https://github.com/KoviOfficial/CSU-Pulse/releases/download/v0.1.0-rc1/SHA256SUMS-macOS.txt) 中对应的值比较。使用 ZIP 时请替换文件名。
3. 从「应用程序」启动。此版本仅有本地临时签名（ad hoc），没有 Apple Developer ID 签名，也未经 Apple 公证。若 macOS 提示无法验证开发者，请先确认下载来源和校验值，再决定是否在「系统设置 → 隐私与安全性」中允许打开。

macOS 版已经过自动构建和命令行启动检查，尚未在两种芯片的 Mac 上完整验证登录、钥匙串和定时任务。首次开启后请核对运行日志和学校系统记录。

### 第一次使用

1. **填写账号和位置。** 在「基础设置」中输入学号和统一身份认证密码。校区预设只是参考点，请核对实际位置。自定义坐标使用 GCJ-02；如需按填写的坐标原样提交，将「偏移（米）」设为 `0`。
2. **设置计划。** 按北京时间填写开始时、分和停止日期。停止日期当天仍执行，留空表示不设截止日期。点击「验证登录」会保存当前设置并验证账号，不会打卡。
3. **开启定时。** 登录验证成功后点击「开启定时」，确认顶部显示「已启用」再关闭窗口。只保存设置不会新建系统任务。
4. **按需开通提醒。** 在「通知推送」启用桌面通知，或填写飞书、Bark、钉钉、企业微信、Server 酱或通用 JSON Webhook 地址。点击「发送测试」确认能收到消息，再点击「保存」。

### 日常使用与排查

| 现象 | 处理方法 |
|---|---|
| 到了设定时间仍未完成 | 查看「运行日志」和系统任务状态，确认设备已开机、当前用户已登录且网络正常。开始时间不等于学校开放时间。 |
| 提示需要验证码或今日已暂停 | 到学校官方页面处理验证，核对密码后回到应用点击「验证登录」。验证成功会解除当天的暂停。 |
| 提示「已提交，等待服务端确认」 | 先查看智慧学工记录。客户端尚未回查到成功状态，下次执行会先查记录，不必反复点击提交。 |
| 显示「计划待同步」 | 点击「重新同步」，刷新系统任务和后台执行副本。仅重新打开窗口不会替换该副本。 |
| 想停止运行或卸载 | 先点击「停用」。关闭窗口、删除单文件版或清空凭据都不等于移除系统任务。 |

## 工作原理

### 系统调度，而非常驻轮询

开启定时后，程序将自身复制到用户数据目录的 `runtime-rs/`，并注册运行 `punch --auto` 的系统任务。任务使用独立副本，所以不需要保持设置窗口打开。每次启动只执行一轮，完成后退出。

- **Windows** 使用任务计划程序，默认从北京时间 20:00 到 23:55 每 5 分钟触发一次，在当前用户的登录会话下运行。
- **macOS** 使用用户级 LaunchAgent，每 5 分钟触发一次，由程序按北京时间判断是否已到开始时间。
- **本地判断**先检查停止日期。过期后记录计划结束并尝试注销任务。未到开始时间、当天已完成或已暂停时直接退出，不向学校发起打卡请求。

### 一次打卡如何判定成功

```text
检查本地计划（仅自动模式）
    ↓
检查账号与会话，必要时通过统一身份认证更新会话
    ↓
查询学校当天记录 ── 已完成或免打卡 ──→ 记录完成，退出
    │
    ├─ 未开放或批次未就绪 ───────────→ 等待后续触发
    ↓
提交当前批次 → 回查学校记录 → 确认完成后写入本地状态
```

提交请求返回并不代表打卡成功。程序还要从学校系统查到当天已打卡，才会把这次提交记为成功。网络故障和临时服务异常会留待下一次触发处理；自动执行遇到凭据不匹配、验证码等认证问题时，会暂停当天的重试。手动打卡不受本地计划时间或暂停状态限制，仍会先查询学校记录。

## 项目架构

桌面窗口、命令行和定时任务共用一个可执行文件。无参数时启动 Tauri，加载内嵌的本地网页；带命令时直接调用 Rust 后端，不创建 WebView。前端通过 Tauri IPC 调用后端，系统任务专用的自动执行入口不对网页开放。

| 模块 | 职责 |
|---|---|
| [web/](web/) | HTML、CSS 和原生 JavaScript，实现设置、通知和日志界面，无需单独启动前端服务 |
| [src/main.rs](src/main.rs)、[src/commands.rs](src/commands.rs) | 分派命令行与界面操作，串联配置、认证、执行与通知 |
| [core/src/lib.rs](core/src/lib.rs)、[core/src/engine.rs](core/src/engine.rs) | 校验配置、按北京时间判断执行条件，记录结果并决定何时暂停或提醒 |
| [core/src/portal.rs](core/src/portal.rs) | 对接统一身份认证和智慧学工，处理会话、查询、提交及回查 |
| [src/storage.rs](src/storage.rs)、[src/schedule.rs](src/schedule.rs) | 管理文件锁、原子写入、损坏状态备份、执行副本和计划同步 |
| [src/windows.rs](src/windows.rs)、[src/macos.rs](src/macos.rs) | 对接系统凭据存储、任务调度和桌面通知 |
| [benchmarks/](benchmarks/) | 离线测量脚本、原始样本、环境信息及对比报告 |

### 数据与隐私

| 系统 | 用户数据目录 | 系统任务名 | 密码、会话和 Webhook 地址 |
|---|---|---|---|
| Windows | `%APPDATA%\csu-pulse` | `CSUPulseAgent` | 当前用户的 DPAPI |
| macOS | `~/Library/Application Support/csu-pulse` | `io.github.csupulse.agent` | 登录钥匙串（Keychain） |

`profile.json` 保存学号、坐标、计划和通知偏好，`journal.json` 保存每日执行状态，`pulse.log` 记录运行过程。**这些文件不等同于加密凭据库**，请勿公开上传。反馈问题前，请隐去日志、截图和 `info` 输出中的个人信息。

「清空凭据」会清除账号密码和会话，保留通知地址。如需删除地址，在「通知推送」勾选「保存时移除已存地址」并保存。移除任务和凭据后，如不再需要配置和日志，可退出程序并删除对应用户数据目录。

## 编译与打包

仓库根目录就是 Cargo 工作区，包含桌面程序 `csu-pulse` 和核心库 `pulse-core`。请使用随附的 [Cargo.lock](Cargo.lock)。普通构建不需要 Go、Node.js 或单独的前端构建工具。

- **Windows x64**：安装 [Rust 稳定版](https://rustup.rs/)（`x86_64-pc-windows-msvc`）、Visual Studio Build Tools 中的「使用 C++ 的桌面开发」及 Windows SDK，并安装 WebView2 Runtime。
- **macOS**：安装 Rust 稳定版和 Xcode 命令行工具（`xcode-select --install`）。

获取源码并在仓库根目录执行（已下载源码包的用户可解压后跳过前两行）：

```sh
git clone https://github.com/KoviOfficial/CSU-Pulse.git
cd CSU-Pulse
cargo test --workspace --locked
cargo build --release --locked
```

Windows 下可先检查版本，再打开桌面窗口：

```powershell
.\target\release\csu-pulse.exe version
.\target\release\csu-pulse.exe
```

macOS 下运行 `./target/release/csu-pulse`。开发时可用 `cargo run --locked` 启动窗口。提交改动前的格式和静态检查：

```sh
rustup component add rustfmt clippy
cargo fmt --all --check
cargo clippy --workspace --locked --all-targets -- -D warnings
```

### 生成安装包（可选）

打包需要 Node.js 和 npm。下列命令通过 `npx` 调用 Tauri CLI，请只运行当前平台对应的命令。Windows 的 `bundle` 使用上一步生成的发布版程序，macOS 的 `build` 会先编译再打包。

```sh
# Windows x64：NSIS 安装程序
npx --yes --package @tauri-apps/cli@2 tauri bundle --bundles nsis

# macOS：Universal 2 应用与磁盘映像
rustup target add aarch64-apple-darwin x86_64-apple-darwin
npx --yes --package @tauri-apps/cli@2.13.1 tauri build --target universal-apple-darwin --bundles app,dmg -- --locked
```

Windows 产物位于 `target/release/bundle/`，macOS 通用版位于 `target/universal-apple-darwin/release/bundle/`。自行构建的文件可能与发布附件的 SHA-256 不同，分发时请为实际文件重新计算校验值，并附带完整许可声明。

推送与项目版本一致的 `v` 开头的版本标签时，[Desktop release](.github/workflows/release.yml) 会测试并打包两个平台，分别生成 SHA-256 校验文件。带预发布后缀的版本会标为预发布。补发旧版 macOS 包时，可在 Actions 中手动选择已有标签并勾选 `mac_only`，不会覆盖同名附件。

## 命令行

下表使用程序名 `csu-pulse`。在 Windows PowerShell 中，从程序所在目录调用时请写成 `.\csu-pulse.exe`。

| 命令 | 行为 |
|---|---|
| `csu-pulse` 或 `csu-pulse ui` | 打开桌面窗口 |
| `csu-pulse info` | 以 JSON 输出配置、计划状态和近期日志，不显示密码及 Webhook 地址 |
| `csu-pulse check` | 用已保存的账号验证登录并更新会话，不提交打卡 |
| `csu-pulse punch` | 手动查询，符合条件时真实提交并回查 |
| `csu-pulse punch --auto` | 系统任务入口，先检查本地计划与当日状态 |
| `csu-pulse arm` / `csu-pulse disarm` | 注册或刷新计划 / 移除计划 |
| `csu-pulse notify-test` | 使用已保存的渠道发送测试通知 |
| `csu-pulse version` / `csu-pulse license` / `csu-pulse --help` | 显示版本、完整许可或命令列表 |

开发和离线测试时，可将环境变量 `CSU_PULSE_HOME` 设为**新建的临时目录**。非空值会启用隔离模式：不读取真实凭据、不更改系统任务、不发送通知。不要指向日常数据目录；测试结束后取消该变量再正常使用。

## Benchmark

以下数据来自同一台 Windows 11 x64 机器（Intel Core i9-13980HX），对比 [上游 Go 桌面版](https://github.com/Sunshine-oneday/CSU-PingAn) `1.0.0` 与 Rust `0.1.0-rc0`，工具链为 Go 1.27.0 和 Rust 1.94.1。未压缩的单文件 EXE 从 **8.09 MiB** 减至 **5.73 MiB**，缩小 **29.2%**。

### 进程启动到退出

每个场景每版预热 6 次，再各测 360 次，均衡打乱运行顺序。表中为耗时和主进程峰值工作集的中位数。例如，任务发现「今日已完成」后直接退出，Rust 用时 **5.369 ms**，比对照少 **2.780 ms**。

| 场景 | Go 耗时 | Rust 耗时 | 耗时变化 | Go 峰值工作集 | Rust 峰值工作集 |
|---|---:|---:|---:|---:|---:|
| 版本查询 | 7.413 ms | 5.150 ms | −30.5% | 8.18 MiB | 4.85 MiB |
| 状态查询 | 8.154 ms | 5.590 ms | −31.5% | 8.91 MiB | 5.13 MiB |
| 今日已完成 | 8.149 ms | 5.369 ms | −34.1% | 8.68 MiB | 5.04 MiB |
| 今日已暂停 | 7.718 ms | 5.123 ms | −33.6% | 8.68 MiB | 5.04 MiB |
| 到期写回 | 8.350 ms | 6.568 ms | −21.3% | 8.82 MiB | 5.20 MiB |

### 进程内核心函数

每项每版测量 30 批，先计算批内每次调用的平均耗时，再取各批中位数。输入和期望输出一致，不计进程启动时间。

| 操作 | Go | Rust |
|---|---:|---:|
| 配置解析与校验 | 1.229 µs | 0.571 µs |
| 会话过期检查 | 0.302 µs | 0.095 µs |
| 回调脚本解析 | 1.393 µs | 0.167 µs |
| 查询体序列化与加密 | 1.476 µs | 1.066 µs |

这些数字衡量的是**热缓存下的本机离线开销**。两版状态查询返回的字段不同；测试不含 GUI、系统唤醒、网络登录或学校服务器响应，不能用来推算实际打卡耗时或成功率。

[完整报告与 P95](benchmarks/results-0.1.0-rc0/report.md) · [3,840 条原始样本](benchmarks/results-0.1.0-rc0/samples.csv) · [环境与文件指纹](benchmarks/results-0.1.0-rc0/environment.json) · [复核数据与复测 Rust](benchmarks/README.md)

## 致谢与许可

本项目基于 [Sunshine-oneday/CSU-PingAn](https://github.com/Sunshine-oneday/CSU-PingAn) 的桌面端重写，沿用了原项目的界面设计、图标、配置格式和系统调度思路。上游的接口分析参考了 [Hazenix/csu-zhxg-checkin](https://github.com/Hazenix/csu-zhxg-checkin)。感谢两位作者公开代码与分析。

- 原项目代码及改编素材：**Copyright (c) 2026 Sunshine-oneday**，保留[原始 MIT 许可](LICENSE-UPSTREAM)。
- Rust 桌面版新增贡献：**Copyright (c) 2026 CSU Pulse Desktop contributors**，采用 **MITNC-1.0（MIT + NO CLAUDE）**，含额外使用及再分发限制，并非标准 MIT 许可。

分发源码、程序或相关材料时，请阅读并附带[完整许可与版权声明](LICENSE)。第三方依赖遵循各自的许可。
