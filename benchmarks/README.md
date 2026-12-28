# CSU Pulse 离线 Benchmark

[对比报告与 P95](results-0.1.0-rc0/report.md) · [原始样本](results-0.1.0-rc0/samples.csv) · [测试环境与 SHA-256](results-0.1.0-rc0/environment.json) · [返回项目首页](../README.md)

这里提供两种检查方式：从原始样本复算已发布的对比结果，或在自己的 Windows 电脑上重新测量 Rust 程序。两者都不需要 Go 工具链或学校账号。以下命令均在仓库根目录运行。

## 复核已发布的对比数据

只需 Python 3.10 或更高版本的标准库，不启动客户端，也不写入文件：

```sh
python benchmarks/run.py --replay
```

脚本读取 3,840 条原始记录，按场景和实现输出样本数、中位数、最近秩 P95 以及进程峰值工作集。原报告对比 [Sunshine-oneday/CSU-PingAn](https://github.com/Sunshine-oneday/CSU-PingAn) 桌面版 `1.0.0` 与 Rust `0.1.0-rc0`，不是把两台机器或两次独立测量的数据拼接在一起。

- **进程测试**：5 个场景 × 2 种实现 × 360 次，共 3,600 条。各场景每版预热 6 次，正式测量时按固定随机种子均衡打乱两版的执行顺序，不剔除慢样本。
- **核心函数**：4 项 × 2 种实现 × 30 批，共 240 条。Go 使用 QueryPerformanceCounter，Rust 使用 Instant。每批校准到约 25 ms，最多 50 万次。先计算批内单次平均耗时，再跨批统计。
- **CSV 口径**：`case` 和 `lang` 表示场景及实现，`pair` 和 `order` 表示组号及组内顺序，`iterations` 为批内次数。`ns_per_op` 是单次进程耗时或批内单次平均耗时（纳秒），`peak_ws_bytes` 是进程峰值工作集（字节）。变化率按 `Rust 中位数 / Go 中位数 − 1` 计算。

## 本机复测 Rust

环境为 Windows x64、Rust MSVC、CPython 3.10+ 和 pywin32。先按[编译说明](../README.md#编译与打包)准备好构建环境。首次安装依赖和构建可能需要联网；测量阶段不访问学校服务。

```powershell
python -m pip install pywin32
cargo build --release --locked
python .\benchmarks\run.py --runs 360 --batches 30 --warmup 6
```

进程测试固定使用 `target/release/csu-pulse.exe`，不会自动选择下载的安装包或其他可执行文件。每次改动源码后请重新构建。函数测试在 `target/bench/` 下创建临时源码副本，加入 [Rust 测量入口](rust_main.txt)，再用已缓存的依赖离线编译，不改动工作区源码。

默认输出到 `benchmarks/local-results/`，可用 `--out` 指定其他目录。每次生成 `samples.csv`、`environment.json` 和 `report.md`。为避免覆盖原始样本，脚本拒绝将发布数据目录用作输出目录。**新测量只包含 Rust**，不能用它与归档数据计算同轮配对胜率。

## 计时边界

| 项目 | 计入 | 不计入 |
|---|---|---|
| 新进程 | 创建进程前到 Windows 报告退出，含管道建立、程序读写文件和退出 | 准备输入数据、验证结果、操作系统调度 |
| 峰值工作集 | Windows `PeakWorkingSetSize`，包括主进程的共享页 | WebView、调度器和其他进程 |
| 核心函数 | 进程内循环、函数调用、返回值处理 | 编译、进程启动、读取输入文件和静态输入准备 |

进程测试使用隔离的 `CSU_PULSE_HOME`，每次重置虚构配置、当天状态和空日志。`version` 测量启动基线，`info` 测量状态读取，`punch --auto` 分别覆盖已完成、已暂停和到期写回。每次都检查退出码、输出或状态变化，不使用真实凭据、不注册任务、不发送通知。请避免在北京时间跨日时运行。

这些测试只反映本机热缓存下的离线开销，不包括界面启动、实际认证、学校服务器响应或推送送达时间。测试工具和数据适用[项目许可](../LICENSE)。
