# Faro

Faro 是一个本机 Bot 工作台。AI 任务和定时脚本共用一套创建、运行和查看结果的流程。每次运行都有自己的记录，发现异常或想进一步理解内容时，可以打开那次记录，用 AI 继续追问。

## 开始使用

| 任务类型 | 新建时填写 | 运行后查看 |
| --- | --- | --- |
| AI 任务 | 名称、任务指令、本机 CLI 和模型 | AI 生成的简报、分析或其他文本 |
| 脚本任务 | 名称、命令或可执行脚本、可选参数 | 运行状态、退出码、标准输出和错误输出 |

1. 点击「新建 Bot」，选任务类型并填写任务内容。运行方式可选手动或每天定时，定时时间使用北京时间（UTC+8）。
2. 打开 Bot，点「立即运行」试跑，或在 Bot 页面调整运行时间。页面默认展示最近一次结果，从「运行历史」可打开较早的记录。
3. 在一条运行结果上点「用 AI 探索」，可继续该次运行的原会话，或带着保存的记录打开一个本机 CLI 终端。在终端里输入问题，并按该 CLI 的提示处理权限请求。

AI 任务的 CLI 和模型随 Bot 保存。后台 AI 任务复用 CLI 登录态，在受限模式下生成文本，默认超时 5 分钟。需要交互工具时，可在「用 AI 探索」中按所选 CLI 的权限设置继续。脚本参数每行一个，按原样传给可执行文件。

桌面应用关闭窗口后继续在菜单栏或系统托盘运行。定时由正在运行的 Faro 桌面进程或命令行守护进程负责。

## 从源码运行

桌面端使用 Tauri 和 Rust，构建前端需要 Node.js 与 npm。模型探测、内置 AI 任务和结果探索均由 Rust 直接启动本机 CLI。

```bash
npm --prefix apps/gui ci
npm --prefix apps/gui run build
cargo run -p faro-gui
```

命令行管理和桌面端共用 Rust Core。可以从已有的数据目录查看或运行 Bot。

```bash
cargo build --release -p faro-cli
./target/release/faro bots list
./target/release/faro bots run vuln_daily_radar
./target/release/faro schedules list
./target/release/faro daemon
```

用 `--data-dir` 指定独立的工作目录，可用于试跑或服务端部署。Bot 执行失败时，`faro bots run` 会输出运行记录并返回非零退出码。

## 文档

- [产品方向与使用流程](docs/product-direction.md)
- [架构与实现边界](docs/10-architecture-overview.md)
