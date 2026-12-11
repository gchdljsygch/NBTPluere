# NBTPluere：架构与行为一致性

本仓库是 NBTPluere，一个 [NBTExplorer](https://github.com/jaquadro/NBTExplorer) 的完整 Rust 重写，**Rust 版是主项目**：仓库根目录就是 Cargo 工作区，`cargo build` / `cargo test` 直接可用。行为以原 C#/Substrate 实现为准；该实现原样保留在 [`reference/csharp/`](../reference/csharp/README.md)，仅作参考，不参与构建。

## 支持的格式

* 标准 NBT 文件（`level.dat` 等，gzip / zlib / deflate / 未压缩）
* Schematic 文件（`*.schematic`）
* 未压缩 NBT（`idcounts.dat` 等）
* Minecraft region 文件（`*.mcr`）
* Minecraft anvil 文件（`*.mca`）
* Cubic Chunks region 文件（`r2.*.mcr` / `r2.*.mca`，256 字节扇区）
* 目录树浏览、搜索、查找替换、区块查找、十六进制/文本数组编辑

## 工作区结构

每个 crate 的源码位于根目录的 `crates/<name>/` 下；“对应 C#”一列是 `reference/csharp/` 中的参考实现。

| crate | 目录 | 作用 | 对应 C# |
|---|---|---|---|
| `nbt-format` | `crates/nbt-format` | NBT 标签模型、`NbtTree` 读写、压缩、region 文件、JSON 导出、.NET 数字格式化 | Substrate (`Substrate.dll`) |
| `nbt-model` | `crates/nbt-model` | 节点树（`DataNode`）、容器、能力位、路径、搜索规则、文件类型注册表、自然排序 | `NBTModel` |
| `nbt-util` | `crates/nbt-util` | 命令行工具 `nbtutil` | `NBTUtil` |
| `nbt-pluere` | `crates/nbt-pluere` | GUI `nbtpluere`（eframe/egui） | `NBTExplorer`（WinForms）+ `NBTExplorer.Mac` |
| `xtask` | `crates/xtask` | 跨平台 Release 构建、安装器打包与校验和生成 | 无 |

## 构建与运行

```powershell
# 在仓库根目录执行
cargo build --release

# GUI
.\target\release\nbtpluere.exe [文件或目录 ...]

# 命令行
.\target\release\nbtutil.exe --path "E:\world\level.dat" --print
.\target\release\nbtutil.exe --path "E:\world\level.dat" --printtree --types
.\target\release\nbtutil.exe --path "E:\world\level.dat/Data/Player/Health" --setvalue 20
.\target\release\nbtutil.exe --path "E:\world\level.dat" --json out.json
.\target\release\nbtutil.exe --path level.dat --tag-path '$.Data.Player.Health' --set '20s'
.\target\release\nbtutil.exe --path level.dat --tag-path '$.Data.Player.Health' --print --machine-json
.\target\release\nbtutil.exe --path level.dat --tag-path '$.Data.Player.Health' --set '20s' --backup timestamp
```

`nbtutil` 的选项、文本输出与退出码尽量与原版一致：

* `-path=...`、`--path ...`、`/path:...` 等 NDesk 风格写法
* `-print`、`-printtree`、`-types`、`-json=PATH`、`-setvalue=VALUE`、`-setlist=VALUE ...`、`-help`
* 命令不适用或操作失败时只记录失败，不再继续保存或打印 `OK`；这是为避免把失败伪装成成功而做的安全性修正
* 汇总行固定为 `Operation complete.  Nodes succeeded: N  Nodes failed: M`（两个空格）
* Windows 控制台换行使用 CRLF，与原版 `Console.WriteLine` 一致
* 成功退出码为 0；参数、读取、路径和操作失败退出码为 1，选项解析、标签路径或保存失败退出码为 2。这是为修复“失败伪装成成功”而做的兼容性调整

新增功能尽量保持旧行为兼容，完整语法见 [`cli.md`](cli.md)：

* `--tag-path` 使用独立标签路径语法（`$`、点号、引号键、正/负列表与数组下标、`[+]`），不改变 `--path`；对 `--print`、`--printtree`、`--setvalue` 和 SNBT 编辑命令都生效，支持直接修改 `LongArray[5]`
* `--set`、`--remove`、`--create`、`--merge` 接收/操作 SNBT；`set/merge` 自动创建缺失中间 compound，SNBT 可用 `@文件` 或 `-` 读取
* `--create` 支持 `--compression=gzip|zlib|deflate|none`、`--root-name` 和显式 `--overwrite`
* `--machine-json` 只输出一条机器可读 JSON，并返回非零退出码表示失败
* `--agent` 返回类型化整树和绝对路径，int64 使用字符串避免 JS 精度丢失；`--max-tree-bytes` 限制树/选中值输出，`*.nbt` 与 `**` 只枚举文档目标
* `--max-output` 限制文本总字符数或机器 JSON 总字节数；agent 树预算超限时保留部分树；`--friendly-errors` 只切换为简洁错误文案，所有模式的失败都返回非零退出码
* 编辑命令通过 sidecar 文件锁串行化同一文件的跨进程读取—修改—保存，避免丢失并发更新
* `--backup=bak|timestamp|never` 与 `--backup-dir` 配置备份，默认仍为 `.bak`
* `--delete-file` 按备份策略备份后删除单个普通文件，拒绝通配符、目录和不存在的路径
* `--byte-order=auto|big|little` 选择独立 NBT 载荷字节序，默认自动识别并保留小端；不会解析 Bedrock `level.dat` 头部或 LevelDB 容器
* 单文件或 region chunk 编辑在原子保存前执行序列化/重新解析校验，失败时不写盘；机器 JSON 通过 `validated:true` 报告成功
* SNBT 明确拒绝非标准的 `[F;...]`/`[D;...]` 数组语法，避免静默生成字符串列表

平台说明：在部分 Windows/国内网络下 crates.io 的证书吊销查询会失败，仓库根目录的 `.cargo/config.toml` 已关闭 Cargo 的吊销检查（见该文件注释）。

## 行为一致性要点

以下行为经过逐行对照实现并有测试覆盖：

* **NBT 二进制格式**：保留对非标准 `TAG_SHORT_ARRAY`(13) 的读取，但写出时转换为标准 `TAG_LIST`/`TAG_SHORT`；字符串为 UTF-8 + 无符号 16 位长度（超过 65535 字节时拒绝写入）；`TAG_END` 空列表保留原元素类型，避免无实质编辑时产生字节差异；根标签必须是 `TAG_COMPOUND`。
* **.NET `Dictionary` 枚举顺序**：compound 使用插入顺序 + LIFO 空闲槽复用。重命名 = `Remove` + `Add`，可能把条目移动到更早的槽位；保存输出逐字节复刻该顺序。共享模型（`nbt-model::shared`）使用同一套槽位语义，因此 GUI 操作后的存盘顺序与 C# 版一致。
* **字节显示/解析的不对称**：Substrate 的 `TagNodeByte` 内部是无符号 byte。树中显示为有符号（`255` → `-1`），CLI `--setvalue` 按 `byte.TryParse` 解析（0..255），而 GUI 的 Edit Value 按 `sbyte.Parse` 解析（-128..127）——三种行为均按原版实现。
* **浮点显示**：使用 .NET Framework 的 G7/G15 格式（7/15 位有效数字、去尾零、按指数切换科学计数法），与原版 Windows 构建一致。
* **Region 分配算法**：偏移/时间戳表、扇区寻找与增长、`(length+5)/sector+1` 扇区数、256 扇区上限、删除时清零旧扇区、zlib version 2 写入、version 1(gzip) 读取，全部按原版移植。
* **节点能力位**：每种节点的 Copy/Cut/PasteInto/Rename/Edit/Delete/CreateTag/Search/Reorder/Refresh 与 `NodeCapabilities` 一致；`RegionChunkDataNode` 声明 CreateTag 但未实现 `CanCreateTag` 的特例也保留（按钮可用但操作无效）。
* **显示文本**：`NodeDisplay`/`NodeName`/`NodePathName`/`NodePath`、`# entries`/`bytes`/`integers`/`long integers`、`Chunk [x, z]        in world at (...) `、区域文件名解析、目录路径命名等。
* **JSON 导出**：`NBTUtil --json` 使用 Substrate `JSONSerializer` 的精确格式（非空容器前的换行、制表符缩进、`{ }`/`[ ]`、只转义引号与控制字符、不转义反斜杠、字节数组不分组缩进），并保留 `File.OpenWrite` 不截断旧文件的怪癖。
* **搜索规则**：Numeric/String/Wildcard 操作符、大小写不敏感的名称/值搜索（仅按原版 `SearchWorker` 遍历 `TagDataNode`）、分区规则的短路语义、`matchedNodes` 记录、替换时先删除再添加，同时更新已展开的子节点。
* **GUI 流程**：菜单/工具栏文本、快捷键、未保存修改确认串（`You currently have unsaved changes.  ...`，含两个空格）、校验提示（`You must provide a nonempty name.`、`Duplicate name provided.`、`Size must be a valid integer value.`、`The value is formatted incorrectly for the given type.`、`The value is outside the acceptable range for the given type.`、`End of results`/`End of Results`、`Chunk not found.`）、最近文件/目录（最多 5 条、去重、最新在前）、启动时打开 Minecraft 存档目录、拖放文件打开等。
* **十六进制编辑器**：`Text View`/`Hex View` 双标签、`RawToText`/`TextToRaw` 的小端有符号转换与每行 16/8/4/2 个元素、状态栏 `0x%04X`/`Element N`/`Insert|Overwrite`、Import/Export 的文件类型判断与错误提示。

## 有意差异（平台/实现层）

这些差异不影响 NBT 数据或主要工作流，但已知且刻意：

1. **GUI 框架**：原版为 WinForms（Windows）与 MonoMac（macOS）两套原生 UI；Rust 版是单一跨平台 egui 应用。窗口布局、菜单/工具栏顺序、功能与字符串保持一致，但控件外观、图标渲染、对话框为 egui 模态窗口。规则/替换工具条用带 tooltip 的文字按钮代替原版图标按钮。
2. **剪贴板**：原版把 `NbtClipboardDataWin` 通过 .NET `BinaryFormatter` 放入 Windows 自定义剪贴板格式（`NBTExplorer.Windows.NbtClipboardDataWin`），跨进程/跨版本不可移植。Rust 版使用文本格式
   `NBTPluere1:<base64(name)>:<base64(NBT 字节)>`，可与 NBTPluere 互相复制粘贴，但**不能**与原版 NBTExplorer 的剪贴板互通。
3. **设置存储**：原版用 .NET user.config；NBTPluere 写 `%APPDATA%\NBTPluere\settings.ini`（非 Windows 为 `$XDG_CONFIG_HOME/nbtpluere/settings.ini`）。持久化 `RecentFiles`/`RecentDirectories` 两个列表（与原版 `Settings.settings` 相同），另加一个 `[ui] scale` 保存界面缩放。
4. **后台操作**。打开、保存、树展开、搜索和替换在后台处理当前文档，包括尚未保存的修改。执行期间可以滚动查看上一次生成的树。操作完成后恢复编辑，并按模型版本更新可见行。
5. **排序/大小写折叠**：原版使用 .NET 区域性比较（`String.Compare`/`CompareInfo.IndexOf(IgnoreCase)`）。Rust 版用 Unicode 码位排序与 `to_lowercase()` 子串匹配作为近似；ASCII NBT 键完全一致，极端非 ASCII 键的排序可能与特定系统区域设置不同。`NaturalComparer` 的数字分段与空格去除逻辑完整复刻。
6. **数值解析**：实现了 `NumberStyles.Float | AllowThousands` 的常用子集（前后空白、前导/后置小数点、指数、千位分隔符、NaN/Infinity、溢出视为失败）。极小众格式（如区域设置特有的负号）未覆盖。
7. **Cubic Chunks 时间戳表**：上游 Substrate 源码读取时间戳表位置为 4096 字节，但写入时使用 `SectorBytes`（256），会覆盖偏移表；Rust 版读写都使用 4096，保证 cubic 文件自洽。经典/anvil 文件二者完全相同。
8. **十六进制编辑器**：选中、拖拽、Shift 扩选、方向键/Home/End/PgUp/PgDn、Delete、Insert 模式、Ctrl+X/C/V/A、右键 Cut/Copy/Paste/SelectAll、ASCII 列编辑、十六进制 nibble 输入、十六进制/文本导入导出均已实现；原版 HexBox 的撤销、查找、分组大小等次要选项未移植。
9. **Mac 原生界面**：未单独移植 MonoMac 版本；统一 GUI 可在 macOS 构建运行。
10. **异常表现**：原版很多错误路径会以未捕获异常结束（打印 .NET 堆栈）。Rust 版在 CLI 中打印 `Unhandled exception: ...` 并以 2 退出，在 GUI 中弹出消息框或 `eprintln!`。
11. **`nbtutil` 未知选项**：原版 NDesk 抛出未捕获异常；Rust 版打印 `No option found for: ...` 并退出 2。
12. **界面缩放**：原版按系统 DPI 与字号自动缩放，没有手动入口。Rust 版默认以 125% 绘制（`settings::DEFAULT_UI_SCALE`，文字、图标、行高与点击区域一起放大，窗口初始尺寸同步预乘），并新增 `View` 菜单：`Zoom In`/`Zoom Out`/`Reset Zoom`（`Ctrl +`、`Ctrl -`、`Ctrl 0`）与 100%–200% 预设，选择写入 `settings.ini`。`Ctrl 0` 恢复到默认 125% 而非 100%。

保存普通 NBT、Anvil、经典和 Cubic 区域文件时，编辑器与 CLI 会在同一目录写入临时文件，再原子替换目标。默认覆盖时，`原文件名.bak` 保留上一版的原始字节；CLI 可通过 `--backup=timestamp|never` 和 `--backup-dir` 改变策略。备份失败时不会发布新文件。区域文件的一次保存包含全部已修改区块和待删除区块。目录浏览仅探测 NBT 文件头，展开文件时才解析内容。

NBT 读写最多支持 128 层容器。根 Compound 算一层，每嵌套一个 List 或 Compound 再算一层。数组读取按实际收到的数据增长，遇到截断会返回错误。

普通和 Cubic region 的区块删除都在保存时写入磁盘。批量删除中途失败时，错误消息会指出文件和区块坐标，剩余删除可再次保存。刷新 region 会放弃该 region 尚未保存的删除。通过最近文件、最近文件夹或拖放替换当前文档时，若有未保存修改，界面会先请求确认。

## 测试

```powershell
# 在仓库根目录执行
cargo test                 # 全部单元/集成测试
cargo test -p nbt-format   # NBT 读写、.NET 顺序、压缩、region、JSON、数字格式
cargo test -p nbt-model    # 节点模型、编辑/保存、region chunk、搜索、替换
cargo test -p nbt-util     # CLI 端到端（旧命令、SNBT、标签路径、机器 JSON、备份与输出策略）
cargo test -p nbt-pluere # 十六进制/文本转换
```

测试覆盖以下行为：

* NBT 往返与二进制稳定、超长字符串回绕、`TAG_END` 列表、重复键覆盖、.NET 字典槽位复用顺序
* gzip/zlib/deflate/未压缩读写、自动探测，以及可识别的 Bedrock/小端格式拒绝
* region 头初始化、chunk 写入/读取/删除、cubic 256 字节扇区、区域文件名解析
* 模型层新建/重命名/删除/移动/数组大小、修改标记传播、保存后重读、refresh 展开状态
* region chunk 编辑与延迟删除
* 搜索规则/名称-值搜索/替换添加与 `SyncTag`
* CLI 输出文本、类型前缀、JSON 内容与不截断行为、通配符路径、标签路径打印与负索引
* SNBT 标量/数组/列表/复合解析、独立标签路径、`set/remove/create/merge` 端到端编辑
* 机器 JSON 结构与纯 stdout 行为、输出截断、友好错误退出码、读取错误详情、新建文件、三种备份模式与备份目录
* 界面缩放的默认值、`settings.ini` 中 `[ui] scale` 的解析/回写/越界与非法值处理、缩放步进

`crates/nbt-util/examples/make_fixture.rs` 可快速生成一个测试用 `level.dat`，`make_region.rs` 生成含三个区块的 `r.0.0.mca`：

```powershell
cargo run -p nbt-util --example make_fixture -- C:\temp\level.dat
cargo run -p nbt-util --example make_region  -- C:\temp\r.0.0.mca
.\target\debug\nbtpluere.exe C:\temp\level.dat
.\target\debug\nbtpluere.exe C:\temp\r.0.0.mca
```

## 已知限制

* 没有原版的树内拖拽重排（原版本身也没有），也没有撤销/重做。
* 规则/替换窗口的“搜索根”面包屑用文字按钮实现，点击可切换搜索根。
* GUI 的规则树不显示原版图标；功能与层级一致。
* 替换标签树支持值编辑、数组十六进制编辑、重命名、删除；不支持把 compound/list 作为替换目标值的深层编辑（与原版 Replacement 树的新建方式一致，新建值均为默认值，可再编辑标量/数组）。
* 暂不支持 Bedrock 小端 NBT、`level.dat` 的 8 字节头部或 LevelDB 世界存档；评估与实施建议见 [`bedrock-nbt-assessment.md`](bedrock-nbt-assessment.md)。

## 相关文档

* [`../README.md`](../README.md)：项目总览、目录结构与快速开始
* [`gui-behavior-spec.md`](gui-behavior-spec.md)：WinForms 版 GUI 行为规格（Rust GUI 的复刻依据）
* [`cli.md`](cli.md)：`nbtutil` CLI、SNBT、标签路径、机器 JSON、备份与输出策略
* [`bedrock-nbt-assessment.md`](bedrock-nbt-assessment.md)：Bedrock 小端 NBT/LevelDB 支持评估
* [`../reference/README.md`](../reference/README.md)：C# 参考实现的定位与目录说明
