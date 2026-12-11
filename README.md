# NBTPluere

NBTPluere 是一个开源的 NBT 编辑器，用于查看和编辑 Minecraft 游戏数据（存档、区块、schematic 等）。

本项目是 **NBTExplorer 的 Rust 重写**，使用独立名称 `NBTPluere` 与原项目区分。仓库根目录就是 Cargo 工作区，`cargo build` / `cargo test` 直接可用。
最初的 C#/.NET 实现原样保留在 [`reference/csharp/`](reference/csharp/README.md)，仅用于对照行为与字符串，不参与构建。

* 单一可执行文件、跨平台（Windows / Linux / macOS）
* 读写行为与原版逐字节一致（详见 [docs/rust-port.md](docs/rust-port.md)）
* 提供 GUI（`nbtpluere`，eframe/egui）与命令行（`nbtutil`）

## 支持的格式

* 标准 NBT 文件（`level.dat` 等，gzip / zlib / deflate / 未压缩）
* Schematic 文件（`*.schematic`）
* 未压缩 NBT（`idcounts.dat` 等）
* Minecraft region 文件（`*.mcr`）
* Minecraft anvil 文件（`*.mca`）
* Cubic Chunks region 文件（`r2.*.mcr` / `r2.*.mca`，256 字节扇区）
* 目录树浏览、搜索、查找替换、区块查找、十六进制/文本数组编辑
* `Options → Settings`（选项 → 设置）可切换英语或简体中文并调整缩放。点击确定后立即生效，重启时恢复。命令行工具默认使用英语。
* 界面缩放：默认 125%，`View` 菜单或 `Ctrl +` / `Ctrl -` / `Ctrl 0` 可把文字与图标整体调大或调小，设置会记住

## 目录结构

```text
.
├── Cargo.toml               # Cargo 工作区（仓库根即工作区）
├── Cargo.lock
├── .cargo/config.toml       # 关闭 Cargo 证书吊销检查，见文件注释
├── crates/
│   ├── nbt-format/          # NBT 标签模型、读写、压缩、region、JSON（对应 Substrate）
│   ├── nbt-model/           # 节点树、容器、能力位、搜索规则、文件类型注册表（对应 NBTModel）
│   ├── nbt-util/            # 命令行工具 nbtutil（对应 NBTUtil）
│   ├── nbt-pluere/          # GUI nbtpluere（eframe/egui，对应 NBTExplorer WinForms/Mac）
│   └── xtask/               # 跨平台 Release 构建与安装器打包工具
├── docs/
│   ├── rust-port.md         # 架构、行为一致性要点、有意差异、测试说明
│   ├── gui-behavior-spec.md # WinForms 版 GUI 行为规格（Rust GUI 的复刻依据）
│   ├── cli.md               # nbtutil 完整 CLI、SNBT、标签路径与机器 JSON 参考
│   ├── bedrock-nbt-assessment.md # Bedrock 小端 NBT/LevelDB 支持评估
│   ├── cross-platform-installers.md # 统一跨平台构建、产物矩阵与安装说明
│   └── windows-installer.md # Windows 安装包生成、覆盖升级与卸载
├── installer/               # 跨平台打包入口、Inno Setup 与 Linux 桌面集成
├── reference/               # 参考实现，不参与构建
│   ├── README.md            # 参考实现说明与本仓库布局差异
│   └── csharp/              # 原 C# 解决方案（NBTExplorer / NBTModel / NBTUtil / WiX 安装器）
├── target/                  # 构建产物（已忽略）
├── LICENSE.txt             # GNU GPL v3.0（Rust 主项目）
├── LICENSE-MIT.txt         # 原 NBTExplorer / 旧代码的 MIT 协议
└── README.md
```

## 构建与运行

需要 Rust 1.80 或更高版本（edition 2021）。在仓库根目录执行：

```powershell
cargo build --release

# GUI
.\target\release\nbtpluere.exe [文件或目录 ...]

# 命令行
.\target\release\nbtutil.exe --path "E:\world\level.dat" --print
.\target\release\nbtutil.exe --path "E:\world\level.dat" --printtree --types
.\target\release\nbtutil.exe --path "E:\world\level.dat/Data/Player/Health" --setvalue 20
.\target\release\nbtutil.exe --path "E:\world\level.dat" --json out.json

# 新增：独立标签路径 + SNBT 编辑
.\target\release\nbtutil.exe --path level.dat --tag-path '$.Data.Player.Health' --set '20s'
.\target\release\nbtutil.exe --path level.dat --tag-path '$.Data.Player.Inventory[+]' --create '{id:"minecraft:stone",Count:1b}'
.\target\release\nbtutil.exe --path level.dat --tag-path '$.Data' --merge '{GameRules:{doDaylightCycle:0b}}'
.\target\release\nbtutil.exe --path level.dat --tag-path '$.Data.Player.OldTag' --remove
.\target\release\nbtutil.exe --path level.dat --tag-path '$.Data.Player.Inventory[-1].Count' --print
.\target\release\nbtutil.exe --path level.dat --tag-path '$.Data.Longs[5]' --set '42L'
.\target\release\nbtutil.exe --path level.dat --tag-path '$.Data.Longs[-1]' --setvalue '99'
.\target\release\nbtutil.exe --path new.dat --create '{LevelName:"New World"}'
.\target\release\nbtutil.exe --path raw.nbt --create '{Value:42}' --compression none --root-name custom
.\target\release\nbtutil.exe --path level.dat --tag-path '$.Data.Blob' --set '@payload.snbt'

# 新增：内容预演（在内存中编辑并校验，不保存、不备份、不创建锁文件）
.\target\release\nbtutil.exe --path level.dat --tag-path '$.Data.Player.Health' --set '42s' --simulate
.\target\release\nbtutil.exe --path new.dat --create '{LevelName:"New World"}' --simulate
.\target\release\nbtutil.exe --path level.dat --tag-path '$.Data.Player.Health' --set '42s' --simulate --agent

# 新增：机器 JSON、输出截断、友好错误和备份策略
.\target\release\nbtutil.exe --path level.dat --tag-path '$.Data.Player.Health' --print --machine-json
.\target\release\nbtutil.exe --path level.dat/Data/Player/Health --setvalue 20 --agent
.\target\release\nbtutil.exe --path level.dat --print --agent --max-tree-bytes 1048576
.\target\release\nbtutil.exe --path level.dat --printtree --max-output 120 --friendly-errors
.\target\release\nbtutil.exe --path level.dat --tag-path '$.Data.Player.Health' --set '20s' --backup timestamp

# 新增：自动/显式小端 NBT、安全删除文件；所有失败均返回非零退出码
.\target\release\nbtutil.exe --path little.nbt --tag-path '$.Data.Value' --set '42'
.\target\release\nbtutil.exe --path little.nbt --tag-path '$.Data.Value' --set '42' --byte-order little
.\target\release\nbtutil.exe --path old.dat --delete-file --backup timestamp
```

`nbtutil` 默认保留原 NDesk 风格选项和输出文本；备份和输出策略为显式 opt-in，字节序默认自动识别。文件不存在、路径未匹配和编辑失败在默认模式下也会返回非零退出码。完整 CLI 参考见 [docs/cli.md](docs/cli.md)，行为一致性说明见 [docs/rust-port.md](docs/rust-port.md)。独立小端 NBT 默认自动识别，也可通过 `--byte-order little` 显式读写；列表和数组支持负索引，`LongArray[5]` 可直接编辑，每次单文件修改保存前都会执行即时校验。Bedrock `level.dat` 头部和 LevelDB 世界存档仍不受支持，评估见 [docs/bedrock-nbt-assessment.md](docs/bedrock-nbt-assessment.md)。

## 跨平台安装包

统一使用 `cargo xtask dist` 构建 Release 二进制并生成当前平台的安装/分发产物：

```sh
# 检查当前平台的打包工具
cargo xtask doctor

# 构建并生成当前平台全部默认格式
cargo xtask dist

# 复用已有 Release 二进制
cargo xtask dist --skip-build
```

默认产物矩阵：

* Windows x64：Inno Setup `NBTPluere-<版本>-win64-setup.exe`
* Linux x86_64 / aarch64：便携 `.tar.gz` 与 `.deb`
* macOS x86_64 / arm64：`.app.tar.gz` 与 `.dmg`

产物输出到 `dist/`，并为每个文件生成 `.sha256` 校验文件及汇总文件 `SHA256SUMS`。Windows 旧入口 `.\installer\build-windows.ps1` 保持兼容；Linux/macOS 也可使用 `sh installer/build.sh`。

Windows 安装器支持简体中文与英文界面，覆盖升级时保留 `%APPDATA%\NBTPluere` 用户设置。完整命令、平台依赖、安装步骤和 CI 发布说明见 [docs/cross-platform-installers.md](docs/cross-platform-installers.md)，Windows 细节见 [docs/windows-installer.md](docs/windows-installer.md)。

## 测试

```powershell
cargo test                 # 全部单元/集成测试
cargo test -p nbt-format   # NBT 读写、.NET 顺序、压缩、region、JSON、数字格式
cargo test -p nbt-model    # 节点模型、编辑/保存、region chunk、搜索、替换
cargo test -p nbt-util     # CLI 端到端（旧命令、SNBT、标签路径、机器 JSON、备份与输出策略）
cargo test -p nbt-pluere # 十六进制/文本转换
cargo test -p xtask         # 跨平台打包工具与产物元数据测试
```

用例清单与快速生成测试数据的示例程序（`crates/nbt-util/examples/`）见 [docs/rust-port.md](docs/rust-port.md#测试)。

## 文档

* [docs/rust-port.md](docs/rust-port.md) —— 工作区结构、行为一致性要点、有意差异、测试与已知限制
* [docs/gui-behavior-spec.md](docs/gui-behavior-spec.md) —— WinForms 版 GUI 行为规格
* [docs/cli.md](docs/cli.md) —— `nbtutil` CLI、SNBT、标签路径、机器 JSON、备份与输出策略
* [docs/bedrock-nbt-assessment.md](docs/bedrock-nbt-assessment.md) —— Bedrock 小端 NBT/LevelDB 支持评估
* [docs/cross-platform-installers.md](docs/cross-platform-installers.md) —— 统一跨平台构建、产物矩阵、安装与 CI 发布
* [docs/windows-installer.md](docs/windows-installer.md) —— Windows 安装包生成、覆盖升级与卸载
* [reference/README.md](reference/README.md) —— C# 参考实现的定位、目录说明与布局差异
* [reference/csharp/README.md](reference/csharp/README.md) —— 上游 README（格式支持与系统要求）

## 参考实现（C#）

原版 C# 解决方案（WinForms + MonoMac、`NBTModel`、`NBTUtil`、WiX 安装器）整体位于
[`reference/csharp/`](reference/csharp/README.md)。它只用于对照行为与字符串，不参与 Rust 构建；
该工程面向 .NET Framework 2.0，需要 Windows + Visual Studio（安装器另需 WiX）才能编译，本仓库不保证其可直接构建。

## 许可证

* 本项目独创的 Rust 实现、文档及构建/安装脚本采用 **GNU General Public License v3.0 only（GPL-3.0-only）**，见 [LICENSE.txt](LICENSE.txt)。
* 原 NBTExplorer C# 实现及沿用旧项目的代码保留原 **MIT** 协议，见 [LICENSE-MIT.txt](LICENSE-MIT.txt)。上游项目：[jaquadro/NBTExplorer](https://github.com/jaquadro/NBTExplorer)，原始版权归 Justin Aquadro 及贡献者所有。
* 第三方依赖、字体和图标等资源仍受各自许可证约束。
