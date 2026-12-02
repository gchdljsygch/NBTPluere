# NBTExplorer（Windows / WinForms 版）GUI 行为规格

本文档是对参考实现（`reference/csharp/`）中 C# WinForms 实现 GUI 层的**行为级**逆向规格，目标是让另一位工程师在不读 C# 源码的情况下，用 Rust + egui 1:1 复刻（或在明确记录差异的前提下有意偏离）。

- 所有英文 UI 字符串均以原文照抄，放在反引号中；**大小写、空格、省略号数量都是有意义的**（例如 `"You currently have unsaved changes.  Close anyway?"` 中句号后有**两个**空格）。
- 关键、非显然的行为都附 `文件:行号` 引用。
- 本文档只描述 Windows/WinForms 行为；平台差异集中在第 11 节。
- 下文所有 C# 源码路径均相对参考实现根目录 `reference/csharp/`（例如 `NBTExplorer/Program.cs` 实际位于 `reference/csharp/NBTExplorer/Program.cs`）；`文件:行号` 引用同样基于该目录。

## 0. 源文件缩写表

| 缩写 | 完整路径 | 说明 |
|---|---|---|
| `Program.cs` | `NBTExplorer/Program.cs` | WinForms 入口、全局异常处理 |
| `MainForm.cs` | `NBTExplorer/Windows/MainForm.cs` | 主窗口逻辑（912 行） |
| `MainForm.Designer.cs` | `NBTExplorer/Windows/MainForm.Designer.cs` | 主窗口布局、菜单/工具栏定义 |
| `FormHandlers.cs` | `NBTExplorer/Windows/FormHandlers.cs` | 表单回调注册（模型层 → UI 层） |
| `IconRegistry.cs` | `NBTExplorer/Windows/IconRegistry.cs` | 类型 → 图标索引映射 |
| `ClipboardWin.cs` | `NBTExplorer/Windows/NbtClipboardControllerWin.cs` | 剪贴板实现 |
| `SearchStateWin.cs` | `NBTExplorer/Windows/SearchStateWin.cs` | 搜索回调的 UI 线程封送 |
| `SearchWorker.cs` | `NBTExplorer/SearchWorker.cs` | 搜索遍历算法（后台线程） |
| `NodeTreeController.cs` | `NBTExplorer/Controllers/NodeTreeController.cs` | 树控制器：排序、能力、上下文菜单、节点操作 |
| `RuleTreeController.cs` | `NBTExplorer/Controllers/RuleTreeController.cs` | 查找规则树控制器 |
| `ExplorerBarController.cs` | `NBTExplorer/Controllers/ExplorerBarController.cs` | FindReplace 顶部的“路径面包屑” |
| `Find.cs` / `Find.Designer.cs` | `NBTExplorer/Windows/Find.cs` 等 | 简单查找对话框 |
| `FindReplace.cs` | `NBTExplorer/Windows/FindReplace.cs` | 查找&替换（规则树） |
| `FindBlock.cs` | `NBTExplorer/Windows/FindBlock.cs` | Chunk Finder 对话框 |
| `EditHex.cs` | `NBTExplorer/Windows/EditHex.cs` | 十六进制/文本数组编辑器（类名 `HexEditor`） |
| `EditName.cs` / `EditString.cs` / `EditValue.cs` / `CreateNode.cs` | 同目录 | 名称/字符串/标量值/新建标签对话框 |
| `About.cs` / `CancelSearchForm.cs` | 同目录 | 关于框、搜索进度/取消框 |
| `WildcardRuleForm.cs` / `StringRuleForm.cs` / `ValueRuleForm.cs` | `NBTExplorer/Windows/Search/` | 规则编辑对话框 |
| `WatermarkTextBox.cs` | `NBTExplorer/Windows/WatermarkTextBox.cs` | 占位符文本框 |
| `ToolStripExplorerRenderer.cs` | `NBTExplorer/Windows/ToolStripExplorerRenderer.cs` | 工具栏自绘（视觉细节） |
| `HexBox.cs` / `DataMap.cs` / `DynamicByteProvider.cs` / `DynamicFileByteProvider.cs` / `BuiltInContextMenu.cs` | `NBTExplorer/Vendor/Be.Windows.Forms.HexBox/` | 第三方十六进制控件 |
| `MultiSelectTreeview.cs` | `NBTExplorer/Vendor/MultiSelectTreeView/` | 多选 TreeView 控件 |
| `DataNode.cs`、`TagDataNode.cs`、`Tag*DataNode.cs`、`NodeCapabilities.cs`、`FileTypeRegistry.cs`、`NbtClipboardData.cs`、`SearchRule.cs` | `NBTModel/` | 模型层（显示文本、能力、搜索规则语义） |
| `Settings.Designer.cs` / `Settings.settings` | `NBTExplorer/Properties/` | 用户设置 |

---

## 1. 应用启动

### 1.1 入口与初始化顺序

```csharp
// Program.cs:16-27
[STAThread]
static void Main (string[] args) {
    Application.ThreadException += AppThreadFailureHandler;
    Application.SetUnhandledExceptionMode(UnhandledExceptionMode.CatchException);
    AppDomain.CurrentDomain.UnhandledException += AppDomainFailureHandler;
    Application.EnableVisualStyles();
    Application.SetCompatibleTextRenderingDefault(false);
    Application.Run(new MainForm());
}
```

1. 注册 UI 线程异常处理器与 AppDomain 未处理异常处理器（见 1.6）。
2. `Application.EnableVisualStyles()` —— 启用视觉样式（工具栏/按钮使用系统主题）。
3. 构造 `MainForm`，其构造函数（`MainForm.cs:50-121`）按**固定顺序**执行：
   1. `InitializeComponent()`：创建全部控件（此时控件事件**尚未**挂接，除 Designer 内联挂接的少数 Click 之外）。
   2. `InitializeIconRegistry()`：给 MainForm **自己的** `_iconRegistry` 赋值（`MainForm.cs:136-158`）。**注意：该字段后续从未被使用，是死代码**——真正生效的是 `NodeTreeController` 自己的注册表。
   3. `FormHandlers.Register()`：把 UI 实现注入模型层的静态钩子（`FormRegistry.*`）。
   4. `NbtClipboardController.Initialize(new NbtClipboardControllerWin())`。
   5. `new NodeTreeController(_nodeTree)`：设置排序器、初始化图标表、`ShowVirtualRoot = true`、`RefreshRootNodes()`（插入一个**虚拟根节点**）。
   6. 订阅控制器事件（`ConfirmAction`、`SelectionInvalidated`）与全部控件事件。
   7. 参数处理：`Environment.GetCommandLineArgs()`，`args.Length > 1` → `OpenPaths(args[1..])`；否则 `OpenMinecraftDirectory()`（见 1.3）。
   8. `UpdateOpenMenu()`：重建“Recent Files / Recent Folders”子菜单。

> 说明：`args` 参数并未被使用（用的是 `Environment.GetCommandLineArgs()`，第 0 项是 exe 路径）。

### 1.2 命令行参数

- 只接受**任意多个路径**（文件或目录），不做任何选项解析、不支持 `--help`、不区分顺序。
- 每个参数依次交给 `NodeTreeController.OpenPaths`：目录 → `DirectoryDataNode`；文件 → 按 `FileTypeRegistry` 的注册顺序匹配文件名模式（见 4.1）；无法识别的文件计为一次失败。
- 所有路径会被**整体替换**当前树（`OpenPaths` 先 `_nodeTree.Nodes.Clear()`）。
- 若任一参数打开失败：弹出 `"One or more selected files failed to open."`（`MainForm.cs:229-231`），无标题、无图标、仅 OK。
- 无参数 → 见 1.3。

### 1.3 无参数时的默认行为（Minecraft 存档目录解析）

`MainForm.OpenMinecraftDirectory()`（`MainForm.cs:254-289`）：

1. `ConfirmAction("Open Minecraft save folder anyway?")` —— 只有存在未保存修改时才会真正弹框（启动时不会）。
2. 目录解析（严格按此顺序）：
   1. `path = Environment.ExpandEnvironmentVariables("%APPDATA%")`（即 `%APPDATA%` 环境变量展开；典型值 `C:\Users\<user>\AppData\Roaming`）。
   2. 若 `!Directory.Exists(path)` → `path = Environment.GetFolderPath(SpecialFolder.ApplicationData)`。
   3. `path = <path>\.minecraft`，再 `path = <path>\saves`。
   4. 若 `!Directory.Exists(path)` → `path = Environment.GetFolderPath(SpecialFolder.MyComputer)`。在 Windows 上该值通常是**空字符串**。
3. `OpenPaths(new[] { path })`：
   - 目录存在 → 打开该目录作为根节点。
   - 路径不存在（例如 `""`）→ `Directory.Exists` 与 `File.Exists` 均为 false，循环体不计数（`NodeTreeController.OpenPaths` 只在“文件存在但无法创建节点”时 `failCount++`），因此**不会**弹出失败消息，树为空。
4. 若上一步抛异常 → 弹 `"Could not open default Minecraft save directory"`，然后尝试 `OpenPaths(new[] { Directory.GetCurrentDirectory() })`；再失败 → 弹 `"Could not open current directory, this tool is probably not compatible with your platform."` 并 `Application.Exit()`。

### 1.4 主窗口几何、标题、图标

来自 `MainForm.Designer.cs:750-762`：

| 属性 | 值 |
|---|---|
| `Text`（标题栏） | `NBTExplorer` |
| `ClientSize` | `619 × 423`（96 DPI 下的设计值） |
| `AutoScaleMode` | `Font`，`AutoScaleDimensions = 6F, 13F`（即随系统字号缩放，Rust 端口需自行决定是否做 DPI 缩放） |
| `Icon` | 内嵌图标资源（`dead_bush.ico` 的嵌入副本；项目文件 `<ApplicationIcon>dead_bush.ico`） |
| `AllowDrop` | `true`（窗口本身也接受文件拖放） |
| `MainMenuStrip` | `menuStrip1` |
| `FormBorderStyle` / `StartPosition` / `MinimumSize` / `MaximizeBox` | **均未设置** → 可调整大小、系统默认定位、无最小尺寸、可最大化 |
| `KeyPreview` | 未设置（false） |

**布局区域（自上而下，无状态栏）**：

| 区域 | 类型 | 位置 / 尺寸 | 备注 |
|---|---|---|---|
| 菜单栏 | `MenuStrip menuStrip1` | `(0,0)`，`619×24` | 4 个顶级菜单 |
| 工具栏 | `ToolStrip toolStrip1` | `(0,24)`，`619×25`，`Stretch = true` | 27 个条目（含 5 个分隔符） |
| 树 | `MultiSelectTreeView _nodeTree` | `(0,49)`，`619×374`，四边 Anchored | `ItemHeight = 18`，`ImageList = imageList1` |

> **主窗口没有状态栏（StatusStrip）。** 唯一的状态栏在十六进制编辑器里（第 7 节）。工具栏与树之间没有其他面板、没有分割条、没有第二栏。

### 1.5 启动时的树内容

- `New NodeTreeController(...)` 会插入一个 `RootDataNode` 虚拟根：显示文本为**空字符串**（`DataNode.cs:7-25`），图标索引 18（在 MainForm 的 18 张图（0–17）中越界，实际不显示图标）。
- 随后 `OpenPaths` 会 `_nodeTree.Nodes.Clear()` 并**只插入打开的路径节点**（可多个根），因此这个空行虚拟根在正常启动路径下不会出现；仅当 `OpenPaths` 从未被调用时才可见。
- `OpenPaths` 结束后 `if (_nodeTree.Nodes.Count > 0) _nodeTree.Nodes[0].Expand();` —— **只自动展开第一个根节点**，其余根保持折叠。

### 1.6 启动/运行期异常处理

`Program.cs:29-144`：

- `StaticInitFailure(e)`（静态构造失败）：控制台打印，并 `MessageBox.Show("Application failed during static initialization: " + original.Message)`，然后 `Application.Exit()`。
- UI 线程异常 → `ProcessException`：
  1. 若为 `TypeInitializationException` 解包内层；若 `FileNotFoundException` 且 `FileName` 含 `"Substrate"` → 弹
     `"NBTExplorer could not find required assembly \"Substrate.dll\".\n\nIf you obtained NBTExplorer from a ZIP distribution, make sure you've extracted NBTExplorer and all of its supporting files into another directory before running it."`
     （标题 `NBTExplorer failed to run`，OK，Error 图标）。
  2. 同上，`"NBTModel"` → `"...required assembly \"NBTModel.dll\"..."`。
  3. 其他异常：
     - 依次拼接 `"NBTExplorer encountered the following exception while trying to run: " + ex.GetType().Name`、`"Message: " + ex.Message`、以及每层内层的 `"Caused by Inner Exception: " + type` / `"Message: " + msg`。
     - 尝试把**详细日志**追加写入 `%APPDATA%\NBTExplorer\error.log`（`Environment.SpecialFolder.ApplicationData` + `NBTExplorer\error.log`，追加模式；写失败则忽略）。
     - 成功后追加 `"Additional error detail has been written to:\n" + logPath`。
     - 弹框（标题 `NBTExplorer failed to run`），`Application.Exit()`。
- AppDomain 未处理异常：若是 `Exception` 同上；否则若 `IsTerminating` → `"NBTExplorer encountered an unknown exception object: " + type.FullName`（标题 `NBTExplorer failed to run`）。

### 1.7 关闭流程

- `FormClosing += MainForm_Closing`（`MainForm.cs:617-623`）：
  1. `Settings.Default.RecentFiles = Settings.Default.RecentFiles;`（空操作，强制实例化设置）
  2. `Settings.Default.Save();` —— **先保存设置，再询问**：即使随后用户取消关闭，设置也已落盘。
  3. `if (!ConfirmExit()) e.Cancel = true;`
- `ConfirmExit()`：若 `_controller.CheckModifications()`（任一顶层树节点的 `IsModified`）为真 → `MessageBox.Show("You currently have unsaved changes.  Close anyway?", "Unsaved Changes", MessageBoxButtons.OKCancel)`；非 OK → 取消关闭。
- `File → E&xit`（`MainForm.cs:813-817`）：`Settings.Default.Save(); Close();`（随后还会再走一次 Closing）。
- **关闭时不会自动保存任何 NBT 数据**，只保存设置。

---

## 2. 完整菜单树

`menuStrip1` 有 4 个顶级菜单。以下 `&` 表示助记符下划线（WinForms 约定），Rust 端口应保留同样的助记字符（`Alt` 序列：File=`F`、Edit=`E`、Search=`S`、Help=`H`）。

### 2.1 `&File`

| # | 标签（原文） | 快捷键 | 图标 | 启用条件 | 点击行为 |
|---|---|---|---|---|---|
| 1 | `&Open...` | `Ctrl+O` | 有 | 始终 | `OpenFile()`（2.1.1） |
| 2 | `Open &Folder...` | `Ctrl+Shift+O` | 有 | 始终 | `OpenFolder()`（2.1.2） |
| 3 | `Open &Minecraft Save Folder` | — | 无 | 始终 | `OpenMinecraftDirectory()`（1.3） |
| 4 | *separator* | | | | |
| 5 | `Open in &Explorer` | `Ctrl+Shift+E` | 无 | 仅当选中节点是 `DirectoryDataNode`；**设计器初值 `Enabled=false`**，且在“无选中/多选”分支不会被更新（会保留陈旧状态） | 用 `Process.Start` 打开目录（Windows 下直接传路径；非 Windows 前缀 `file://`）。失败 → `MessageBox.Show(ex.Message, "Can't open directory", OK, Error)` |
| 6 | *separator* | | | | |
| 7 | `&Save` | `Ctrl+S` | 有 | `_controller.CheckModifications()`（存在未保存修改） | `_controller.Save()`：对每个顶层节点递归保存有修改的子树，并刷新 UI 状态 |
| 8 | `Refresh` | `F5` | 有 | 选中节点 `CanRefreshNode` | `RefreshSelection()`：先确认 `"Refresh data anyway?"`，然后重新从磁盘加载该节点（保留展开状态） |
| 9 | *separator* | | | | |
| 10 | `Recent Files` | — | 无 | 始终（列表为空时下拉为空） | 无自身动作；下拉项见 2.2 |
| 11 | `Recent Folders` | — | 无 | 始终 | 同上 |
| 12 | *separator* | | | | |
| 13 | `E&xit` | `Alt+F4` | 有 | 始终 | `Settings.Save(); Close();`（再走 1.7 的关闭确认） |

#### 2.1.1 `&Open...`（`MainForm.cs:160-177`）

1. `ConfirmAction("Open new file anyway?")` —— 有未保存修改时弹 `"You currently have unsaved changes.  Open new file anyway?"`（OK/Cancel，标题 `Unsaved Changes`）；Cancel 直接返回。
2. `OpenFileDialog`：
   - `RestoreDirectory = true`、`Multiselect = true`
   - `Filter = "All Files|*|NBT Files (*.dat, *.schematic)|*.dat;*.nbt;*.schematic|Region Files (*.mca, *.mcr)|*.mca;*.mcr"`
   - `FilterIndex = 0`（注意：WinForms 的 FilterIndex 是 1 基，0 表示“未选中”）
3. 选定后 `OpenPaths(fileNames)`，随后 `UpdateUI()`。
4. `OpenPaths` 会**清空整棵树的原有内容**（不是追加）。

#### 2.1.2 `Open &Folder...`（`MainForm.cs:179-213`）

1. `ConfirmAction("Open new folder anyway?")`。
2. **修饰键分支**：若按住 `Ctrl` 且**未**按 `Shift`（即不是菜单快捷键本身），则改用 `OpenFileDialog` 让用户“选目录里的任意一个文件”，再取其所在目录：
   - `Title = "Select any file in the directory to open"`，`Filter = "All files (*.*)|*.*"`
   - 初始目录 = 上次的 `_openFolderPath`（若本次运行已用过）。
3. 否则使用 `FolderBrowserDialog`（初始 `SelectedPath = _openFolderPath`）。
4. 成功后记录 `_openFolderPath` 并 `OpenPaths(new[] { path })` + `UpdateUI()`。

### 2.2 最近使用列表（`Recent Files` / `Recent Folders`）

- `UpdateOpenMenu()`（`MainForm.cs:551-565`）：若设置为 null 则初始化为空 `StringCollection`，然后为两个菜单项各构建一个 `ToolStripDropDown`。
- 构建规则（`MainForm.cs:572-587`）：对列表按顺序生成菜单项，文本 = `"&" + (序号，1 基) + " " + 路径`，例如 `&1 E:\saves`；`Tag` 存路径；点击 → `OpenPaths(new[]{path})`（**同样会清空当前树**，且**不做未保存修改确认**）。
- 列表为空 → 返回一个空的下拉（菜单项仍可点开，但内容为空）。
- 写入规则（`MainForm.cs:589-605` `AddPathToHistory`）：先删除同值项，再 `while (list.Count >= 5) list.RemoveAt(last)`，最后 `Insert(0, entry)`。即：**最多 5 条、去重、最新在最前**。
- 只有路径在磁盘上仍存在（`Directory.Exists`/`File.Exists`）才会被加入（`MainForm.cs:219-224`）。

### 2.3 `&Edit`

| # | 标签（原文） | 快捷键 | 启用条件 | 行为 |
|---|---|---|---|---|
| 1 | `Cu&t` | `Ctrl+X` | 选中节点 `CanCutNode` 且剪贴板控制器已初始化 | 复制到剪贴板并从父容器删除该标签 |
| 2 | `&Copy` | `Ctrl+C` | `CanCopyNode` 且剪贴板可用 | 写入剪贴板（不改数据） |
| 3 | `&Paste` | `Ctrl+V` | `CanPasteIntoNode` 且剪贴板可用 | 把剪贴板标签插入该容器 |
| 4 | *separator* | | | |
| 5 | `&Rename` | `Ctrl+R` | `CanRenameNode` | 打开 `Edit Name...` 对话框 |
| 6 | `&Edit Value` | `Ctrl+E` | `CanEditNode` | 打开对应编辑器（标量→`Edit Value...`，字符串→`Edit String...`，数组→十六进制编辑器） |
| 7 | `&Delete` | `Delete` | `CanDeleteNode` | 删除（多选时批量删除，见 4.10） |
| 8 | *separator* | | | |
| 9 | `Move &Up` | `Ctrl+Up` | `CanMoveNodeUp` | 在有序容器（TAG_LIST）中上移一位 |
| 10 | `Move Do&wn` | `Ctrl+Down` | `CanMoveNodeDown` | 下移一位 |

> 设计器还给**顶级** `&Edit` 菜单项设置了 `ShortcutKeys = Ctrl+Up`（`MainForm.Designer.cs:245`）。这是一处历史遗留：顶级菜单项的 ShortcutKeys 不参与显示，只会在 WinForms 快捷键表中注册一个 `Ctrl+Up` 到该菜单的映射。端口**不要**复刻这个副作用。

### 2.4 `&Search`

| # | 标签（原文） | 快捷键 | 启用条件 | 行为 |
|---|---|---|---|---|
| 1 | `&Find...` | `Ctrl+F` | 选中节点 `CanSearchNode` | `SearchNode(选中节点)`：弹出 `Find` 对话框并开始搜索（第 6 节） |
| 2 | `Find &Next` | `F3` | `_searchState != null`（即上一次搜索仍在进行中） | `SearchNextNode()` 继续上一次搜索；若已结束（`_searchState == null`）则等价于重新 `Find...`（按钮逻辑，见 3 节） |
| 3 | *separator* | | | |
| 4 | `&Replace...` | `Ctrl+H` | 始终 | `new FindReplace(this, _controller, 选中节点.Tag as DataNode).Show()`（**非模态**，见 5.6） |
| 5 | *separator* | | | |
| 6 | `&Chunk Finder...` | — | 始终 | `FindBlock(选中节点.Tag as DataNode)`；OK 且有结果 → 选中/展开/滚动到该 Chunk 节点；无结果 → `"Chunk not found."`（5.7） |

### 2.5 `&Help`

| # | 标签（原文） | 快捷键 | 启用条件 | 行为 |
|---|---|---|---|---|
| 1 | `&About` | `F1` | 始终 | `new About().ShowDialog()`（模态） |

### 2.6 树节点右键菜单（动态构建，非 MenuStrip）

见 4.7。

---

## 3. 完整工具栏

`toolStrip1`（`MainForm.Designer.cs:418-452`）。所有按钮 `DisplayStyle = Image`（**只显示图标，不显示文字**），`Text` 同时充当默认 ToolTip 文本（因为 `ToolTipText` 未设置，WinForms 会回退到 `Text`）。`ImageTransparentColor = Magenta`。

| # | 控件名 | 图标资源键 | ToolTip（原文） | 启用条件 | 行为 |
|---|---|---|---|---|---|
| 1 | `_buttonOpen` | `_buttonOpen.Image` | `Open NBT Data Source` | 始终 | `OpenFile()` |
| 2 | `_buttonOpenFolder` | `_buttonOpenFolder.Image` | `Open Folder` | 始终 | `OpenFolder()` |
| 3 | `_buttonSave` | `_buttonSave.Image` | `Save All Modified Tags` | 存在未保存修改 | `_controller.Save()` |
| 4 | `_buttonRefresh` | `_buttonRefresh.Image` | `Refresh Content From Disk` | 选中节点 `CanRefreshNode` | `RefreshSelection()` |
| 5 | *separator* `toolStripSeparator1` | | | | |
| 6 | `_buttonCut` | `_buttonCut.Image` | `Cut` | `CanCutNode` 且剪贴板可用 | `CutSelection()` |
| 7 | `_buttonCopy` | `_buttonCopy.Image` | `Copy` | `CanCopyNode` 且剪贴板可用 | `CopySelection()` |
| 8 | `_buttonPaste` | `_buttonPaste.Image` | `Paste` | `CanPasteIntoNode` 且剪贴板可用 | `PasteIntoSelection()` |
| 9 | *separator* `toolStripSeparator6` | | | | |
| 10 | `_buttonRename` | `_buttonRename.Image` | `Rename Tag` | `CanRenameNode` | `RenameSelection()` |
| 11 | `_buttonEdit` | `_buttonEdit.Image` | `Edit Tag Value` | `CanEditNode` | `EditSelection()` |
| 12 | `_buttonDelete` | `_buttonDelete.Image` | `Delete Tag` | `CanDeleteNode` | `DeleteSelection()` |
| 13 | *separator* `toolStripSeparator2` | | | | |
| 14 | `_buttonAddTagByte` | `_buttonAddTagByte.Image` | `Add Byte Tag` | `CanCreateTag(TAG_BYTE)` | `CreateNode(TAG_BYTE)` |
| 15 | `_buttonAddTagShort` | `…Short…` | `Add Short Tag` | `CanCreateTag(TAG_SHORT)` | `CreateNode(TAG_SHORT)` |
| 16 | `_buttonAddTagInt` | `…Int…` | `Add Int Tag` | `CanCreateTag(TAG_INT)` | `CreateNode(TAG_INT)` |
| 17 | `_buttonAddTagLong` | `…Long…` | `Add Long Tag` | `CanCreateTag(TAG_LONG)` | `CreateNode(TAG_LONG)` |
| 18 | `_buttonAddTagFloat` | `…Float…` | `Add Float Tag` | `CanCreateTag(TAG_FLOAT)` | `CreateNode(TAG_FLOAT)` |
| 19 | `_buttonAddTagDouble` | `…Double…` | `Add Double Tag` | `CanCreateTag(TAG_DOUBLE)` | `CreateNode(TAG_DOUBLE)` |
| 20 | `_buttonAddTagByteArray` | `…ByteArray…` | `Add Byte Array Tag` | `CanCreateTag(TAG_BYTE_ARRAY)` | `CreateNode(TAG_BYTE_ARRAY)` |
| 21 | `_buttonAddTagIntArray` | `…IntArray…`（`ImageScaling = None`） | `Add Int Array Tag` | `CanCreateTag(TAG_INT_ARRAY)` | `CreateNode(TAG_INT_ARRAY)` |
| 22 | `_buttonAddTagLongArray` | `…LongArray…`（`ImageScaling = None`） | `Add Long Array Tag` | `CanCreateTag(TAG_LONG_ARRAY)` | `CreateNode(TAG_LONG_ARRAY)` |
| 23 | `_buttonAddTagString` | `…String…` | `Add String Tag` | `CanCreateTag(TAG_STRING)` | `CreateNode(TAG_STRING)` |
| 24 | `_buttonAddTagList` | `…List…` | `Add List Tag` | `CanCreateTag(TAG_LIST)` | `CreateNode(TAG_LIST)` |
| 25 | `_buttonAddTagCompound` | `…Compound…` | `Add Compound Tag` | `CanCreateTag(TAG_COMPOUND)` | `CreateNode(TAG_COMPOUND)` |
| 26 | *separator* `toolStripSeparator5` | | | | |
| 27 | `_buttonFindNext` | `_buttonFindNext.Image` | `Find / Find Next` | `CanSearchNode || _searchState != null`（多选时用选中集合的 `SearchNodePred` 判定） | `_searchState != null ? SearchNextNode() : SearchNode(选中节点)` |

> 工具栏**没有**“删除标签/新建标签”之外的创建入口，也没有“上移/下移”按钮（只能在 Edit 菜单和右键菜单里）。工具栏的 `_buttonAddTagShort…_buttonAddTagCompound` 顺序与 `Edit` 菜单不完全一致，顺序以本表为准。
>
> 视觉细节（可不复刻）：`toolStrip1.Renderer` 未指定，但 `FindReplace` 里用了 `ToolStripExplorerRenderer`；该渲染器把非 MenuStrip/StatusStrip/ToolStripDropDown 的工具栏背景填成 `ColorTable.ToolStripGradientEnd`、并抑制边框（`ToolStripExplorerRenderer.cs:32-47`）。

---

## 4. 主树视图行为

控件类型：`NBTExplorer.Vendor.MultiSelectTreeView.MultiSelectTreeView : TreeView`（`MultiSelectTreeview.cs`）。关键属性：`ImageList = imageList1`（18 张图，索引 0–17）、`ItemHeight = 18`、`AllowDrop = true`、`ImageIndex/SelectedImageIndex = 0`。`ShowPlusMinus`、`ShowRootLines`、`HideSelection` 未设置（WinForms 默认 `true/true/false`）。

### 4.1 数据源、懒加载与文件类型识别

- 树节点 `TreeNode.Tag` 始终是一个 `DataNode`（模型层）。`TreeNode.Text` 由 `DataNode.NodeDisplay` 生成，`TreeNode.ImageIndex = IconRegistry.Lookup(node.GetType())`。
- **懒加载**：`CreateUnexpandedNode`（`NodeTreeController.cs:790-802`）在 `node.HasUnexpandedChildren || node.Nodes.Count > 0` 时塞入一个**占位空子节点**，从而显示“+”号。
- 展开时（`ExpandNode`，`NodeTreeController.cs:547-565`）清空占位子节点 → 若 `!backNode.IsExpanded` 则 `backNode.Expand()`（真正读盘/解析）→ 再用 `NodeDisplay` 更新本节点文本 → 为每个子 `DataNode` 创建节点。
- 折叠时（`CollapseNode`，`NodeTreeController.cs:574-589`）：**若 `backNode.IsModified` 则不折叠**（直接 return，保留已加载的修改）；否则 `backNode.Collapse()` 释放子树、清空子节点，必要时重新插入占位节点。
- 打开文件时的类型识别顺序（`FileTypeRegistry.cs:46-67`，字典序即注册序）：`NbtFileDataNode` → `RegionFileDataNode` → `CubicRegionDataNode`；随后 `foreach` **不 break**，所以**后注册者可能覆盖前者**（实际上三者互斥）。都未命中 → `NbtFileDataNode.TryCreateFrom`（先 GZip 后未压缩）再试一次；仍失败 → 计入 `failCount`。
  - `NbtFileDataNode` 文件名模式：`\.(dat|nbt|schematic|dat_mcr|dat_old|bpt|rc)$`（`NbtFileDataNode.cs:19`）。
  - `RegionFileDataNode`：`^r\.(-?\d+)\.(-?\d+)\.(mcr|mca)$`（`RegionFileDataNode.cs:16`）。
  - `CubicRegionDataNode`：`^r2(\.-?\d+){3}\.(mcr|mca)$`（`CubicRegionDataNode.cs:13`）。
- 目录展开：先列出**所有子目录**，再列出**所有文件**（`DirectoryDataNode.cs:58-74`），文件按上面的注册表匹配，未识别的文件直接忽略（不显示）。
- `NbtFileDataNode` 的根标签名/条目数在**展开后**才显示（未展开时只显示文件名）。

### 4.2 节点显示文本（逐类型）

| 节点类型 | `NodeDisplay` 规则 | 示例 |
|---|---|---|
| `RootDataNode`（虚拟根） | 固定 `""`（空串）；`NodeName = "Root"` | （空行） |
| `DirectoryDataNode` | `Path.GetFileName(path)` | `saves` |
| `NbtFileDataNode` | 未展开：`<文件名>`；已展开：`<文件名> [<根标签名>: N entries]`，根标签名为空时 `<文件名> [N entries]` | `level.dat [root: 3 entries]` |
| `RegionFileDataNode` | 文件名 | `r.0.0.mca` |
| `CubicRegionDataNode` | 文件名 | `r2.0.0.0.mca` |
| `RegionChunkDataNode` | `"Chunk [x, z]"`，若能解析文件名坐标则追加 **8 个空格** + `"in world at (X, Z)"` | `Chunk [3, 5]        in world at (3, 5)` |
| `TagCompoundDataNode` | `<名字>: N entries`（N=1 时为 `1 entry`；无名字时无前缀） | `Data: 12 entries` |
| `TagListDataNode` | 同上 | `Pos: 3 entries` |
| `TagByteDataNode` | `<名字>: <有符号字节>`（**按 sbyte 显示**） | `Health: 20` / `X: -3` |
| `TagShortDataNode` / `TagIntDataNode` / `TagLongDataNode` / `TagFloatDataNode` / `TagDoubleDataNode` | `<名字>: <Substrate 的 TagNode.ToString()>`（十进制） | `SpawnX: 128` |
| `TagStringDataNode` | `<名字>: <字符串>`，其中 `\n` 被替换为 `¶`（U+00B6） | `Name: Steve¶Second line` |
| `TagByteArrayDataNode` | `<名字>: N bytes` | `Blocks: 32768 bytes` |
| `TagIntArrayDataNode` | `<名字>: N integers` | `Data: 4096 integers` |
| `TagShortArrayDataNode` | `<名字>: N shorts` | `Data: 128 shorts` |
| `TagLongArrayDataNode` | `<名字>: N long integers` | `Bits: 16 long integers` |

规则来源：`TagDataNode.cs:231-243`（`NodeDisplayPrefix` = `名字 + ": "`，仅当父容器是“命名容器”时才有名字）、`TagCompoundDataNode.cs:78-81`、`TagByteDataNode.cs:33-36`、`TagStringDataNode.cs:29-32`、`TagByteArrayDataNode.cs:29-32`、`TagIntArrayDataNode.cs:29-32`、`TagShortArrayDataNode.cs:29-32`、`TagLongArrayDataNode.cs:29-32`、`TagListDataNode`（继承容器）、`NbtFileDataNode.cs:79-92`、`RegionChunkDataNode.cs:60-71`、`DirectoryDataNode.cs:43-46`。

> 关键点：**TAG_LIST 的元素没有名字**（`TagDataNode.NodeName` 在父容器不是命名容器时返回 `null`），所以列表元素只显示值本身（`0`、`1`、`3 entries` …）。
> `TagShortDataNode` 等**没有**覆写 `NodeDisplay`，完全依赖 Substrate 的 `TagNode.ToString()`；Rust 端口需要自行确定浮点格式（见第 12 节风险）。

### 4.3 节点图标索引

`NodeTreeController.InitializeIconRegistry()`（`NodeTreeController.cs:744-768`）+ `MainForm.imageList1`（`MainForm.Designer.cs:399-416`）：

| 索引 | 图像文件名 | 分配给 |
|---|---|---|
| 0 | `document-attribute-b.png` | `TagByteDataNode` |
| 1 | `document-attribute-s.png` | `TagShortDataNode` |
| 2 | `document-attribute-i.png` | `TagIntDataNode` |
| 3 | `document-attribute-l.png` | `TagLongDataNode` |
| 4 | `document-attribute-f.png` | `TagFloatDataNode` |
| 5 | `document-attribute-d.png` | `TagDoubleDataNode` |
| 6 | `edit-code.png` | `TagByteArrayDataNode` |
| 7 | `edit-small-caps.png` | `TagStringDataNode` |
| 8 | `edit-list.png` | `TagListDataNode` |
| 9 | `box.png` | `TagCompoundDataNode`、`RegionChunkDataNode` |
| 10 | `folder.png` | `DirectoryDataNode` |
| 11 | `block.png` | `RegionFileDataNode`、`CubicRegionDataNode` |
| 12 | `wooden-box.png` | `NbtFileDataNode` |
| 13 | `map.png` | **未使用** |
| 14 | `edit-code-i.png` | `TagIntArrayDataNode` |
| 15 | `question-white.png` | **默认图标**（`DefaultIcon = 15`，未注册类型） |
| 16 | `edit-code-s.png` | `TagShortArrayDataNode` |
| 17 | `edit-code-l.png` | `TagLongArrayDataNode` |
| 18 | `arrow-315.png` | `RootDataNode`（**MainForm 的 ImageList 只有 0–17，因此主树中越界、不显示图标**；FindReplace 的替换树 ImageList 有 22 张，会正常显示） |
| 19 | `asterisk-yellow.png` | 查找规则 `WildcardRule` |
| 20 | `sql-join-inner.png` | 查找规则 `IntersectRule` |
| 21 | `sql-join-outer.png` | 查找规则 `UnionRule` |

`IconRegistry` 是简单的 `Dictionary<Type,int>`，`Lookup` 未命中返回 `DefaultIcon`（`IconRegistry.cs:17-23`）。

### 4.4 排序规则（`NodeTreeComparer`，`NodeTreeController.cs:25-104`）

树在构造时设置 `nodeTree.TreeViewNodeSorter = new NodeTreeComparer()`（`NodeTreeController.cs:119`），因此**每次插入节点都会按比较器排序**。

```
比较 x, y（都是 TreeNode）:
  dx = x.Tag as TagDataNode; dy = y.Tag as TagDataNode
  若 dx 或 dy 为 null（例如目录 / 文件名节点）:
      order = OrderForNode(x) vs OrderForNode(y)      // Directory=0, 其他=1
      若不等 → 返回该差值
      否则 → NaturalComparer.Compare(x.Text, y.Text)
  否则（两边都是标签节点）:
      若两边父节点的 Tag 类型任一为 TAG_LIST → 返回 0（保持插入顺序！）
      order = OrderForTag(dx) vs OrderForTag(dy)
          TAG_COMPOUND=0, TAG_LIST=1,
          BYTE/SHORT/INT/LONG/FLOAT/DOUBLE/STRING=2,
          其他（各种数组）=3
      若不等 → 返回该差值
      否则 → NaturalComparer.Compare(dx.NodeDisplay, dy.NodeDisplay)
```

`NaturalComparer`（`NaturalComparer.cs:25-68`）语义：
1. 字符串相等 → 0。
2. 每个字符串先**去掉所有空格**，再用正则 `(-?[0-9]+)` 切分（保留捕获组，负号一起进数字段）。
3. 逐段比较：两段都能 `int.TryParse` → 按整数比；否则按 `String.CompareTo`（当前区域文化、区分大小写的序数比较）。
4. 前面的段都相等时：段数多的排前（`y1.Length > x1.Length → 1`，`x1.Length > y1.Length → -1`）。

**结论（端口必须复刻）**：
- 根级节点：目录在前、文件/区域在后，组内按**显示文本**自然排序。
- 复合标签内：`TAG_COMPOUND` → `TAG_LIST` → 标量 → 数组；同组内按 `"名字: 值"` 整体自然排序（**注意是按包含值的整串排序，不是纯按 key**）。
- **TAG_LIST 的子节点完全不排序**（比较返回 0，WinForms 排序是稳定的插入顺序），顺序即 NBT 中的索引顺序。这也是唯一能表达“列表索引”的排序方式，必须保持。
- 新建/粘贴的节点插入后会被重新排序（复合容器里等于按名字排到对应位置；列表里追加到末尾）。

### 4.5 展开 / 折叠细节

| 行为 | 规则 | 出处 |
|---|---|---|
| 展开 | 清空占位 → `DataNode.Expand()` → 更新文本 → 创建所有子节点 | `NodeTreeController.cs:547-565` |
| 折叠 | 若 `DataNode.IsModified` → **拒绝折叠**（保持展开，避免丢弃未保存数据） | `NodeTreeController.cs:580-581` |
| 搜索期间的临时展开 | 搜索器会展开未展开节点，回溯时若 `!IsModified` 则折叠并回调 `CollapseBelow` | `SearchWorker.cs:119-123, 182-187` |
| 刷新后展开 | `RefreshNode` 成功后 `ExpandToEdge(node)`：只对 `DataNode.IsExpanded` 为真的节点递归展开 | `NodeTreeController.cs:410-435` |
| 子节点重建 | `RefreshChildNodes` 复用 `DataNode` 相同的旧 TreeNode（保持选中/展开），并给每个子节点重建右键菜单；若无子节点但仍有未展开子 → 自动展开 | `NodeTreeController.cs:713-736` |
| 搜索定位 | `FindFrontNode` 会一路 `Expand()` 打开路径 | `NodeTreeController.cs:614-638` |

### 4.6 选择与多选（`MultiSelectTreeview.cs`）

- 控件用**自绘背景色**表示选中：选中节点 `BackColor = SystemColors.Highlight`、`ForeColor = SystemColors.HighlightText`；取消选中恢复 `TreeView.BackColor/ForeColor`（`MultiSelectTreeview.cs:589-607`）。它**重写了** `SelectedNode`（`new` 关键字隐藏基类属性），内部维护 `List<TreeNode> SelectedNodes` 与一个“主选中节点” `m_SelectedNode`。
- 选中状态**不受焦点影响**（`HideSelection` 无效），失焦后仍然高亮。
- 鼠标：
  - 左键单击未选中节点 → 单选该节点。
  - `Ctrl+左键` → 切换该节点的选中状态（多选/取消多选），并把它设为“主选中节点”。
  - `Shift+左键` → 从“主选中节点”到点击节点之间按**可见顺序**范围选择（同父/跨父分支有不同走法，见 `MultiSelectTreeview.cs:435-545`）；被范围覆盖的节点全部**追加**为选中（不清除已有选中）。
  - 无修饰键点击一个**已选中**的节点：`MouseDown` 时先不处理（为拖拽留出空间），`MouseUp` 时再单选它（清除其它选中）。
  - 点击范围判定：`node.Bounds.X - 20`（若有 ImageList）到 `node.Bounds.Right + 10`（`MultiSelectTreeview.cs:125-130`）。
- `SelectedNode` 的 setter **总是先清空所有选中**再选中目标（`MultiSelectTreeview.cs:42-53`）。因此程序化定位（搜索命中、右键、`SelectNode`）都会退化为单选。
- 键盘（`OnKeyDown`，`MultiSelectTreeview.cs:240-417`）：
  - `Left`：已展开且有子节点 → 折叠；否则跳到父节点。
  - `Right`：未展开 → 展开；已展开 → 选第一个子节点。
  - `Up`/`Down`：上一个/下一个**可见**节点（单选）。
  - `Home` / `End`：`Shift` 时扩展选择到父节点的首/末子节点（或根级首/末），否则选中树的首/末可见节点（`End` 会沿已展开分支走到最后一个可见节点）。
  - `PageUp` / `PageDown`：移动约 `VisibleCount` 个可见节点。
  - 其它可打印字符：从当前节点向后做**首字符前缀匹配**跳转（区分大小写）。
  - 树获得焦点且无选中时，自动选中 `TopNode`（`MultiSelectTreeview.cs:93-111`）。
- **多选只有 `Delete` 一个操作可用**（见 4.10）。其余所有命令按钮/菜单在多选时都会禁用。

### 4.7 鼠标交互：双击、右键、拖放

| 交互 | 行为 | 出处 |
|---|---|---|
| 双击节点 | `_controller.EditNode(e.Node)`：等价于“编辑值”。叶值节点→对应对话框；复合/列表/文件/目录节点（`CanEditNode == false`）**什么都不发生** | `MainForm.cs:643-646` |
| 右键节点 | 先 `e.Node.ContextMenuStrip = _controller.BuildNodeContextMenu(node, tag)`，再 `_nodeTree.SelectedNode = e.Node`（**右键会强制单选该节点**），然后由 WinForms 弹出菜单 | `MainForm.cs:648-654` |
| 拖入文件 | `DragEnter`：若数据含 `DataFormats.FileDrop` → `e.Effect = Copy`；`DragDrop` → `OpenPaths((string[])e.Data.GetData(FileDrop))` | `MainForm.cs:656-665` |
| 拖放注意事项 | **拖放不检查未保存修改**（直接清空并替换整棵树）；窗口本身 `AllowDrop = true`，所以拖到树以外的空白区也会触发同一个 `OpenPaths` | 同上 |

#### 右键菜单构建（`NodeTreeController.cs:804-851`）

按以下顺序追加条目（全部无图标，除 Move Up/Down）：

1. **仅当** `node.HasUnexpandedChildren || node.Nodes.Count > 0`：
   - 若 `frontNode.IsExpanded`（已展开）：
     - `&Collapse`（**加粗**）
     - *separator*
     - `Expand C&hildren`（只展开直接子节点）
     - `Expand &Tree`（`ExpandAll()`）
   - 否则（折叠）：
     - `&Expand`（**加粗**）
2. **仅当** `node.CanReoderNode`（父容器为 TAG_LIST）：
   - `Move &Up`（图标 `ArrowUp`，`Enabled = CanMoveNodeUp`）
   - `Move &Down`（图标 `ArrowDown`，`Enabled = CanMoveNodeDown`）
3. **仅当** `node is DirectoryDataNode`：
   - 若前面已有条目 → *separator*
   - `Open in E&xplorer` → `Process.Start(path)`；异常 → `MessageBox.Show(ex.Message, "Can't open directory", OK, Error)`
4. 若最终没有任何条目 → 返回 `null`（不弹出菜单）。

> 加粗项 = “当前状态下最可能想做的展开/折叠动作”。
> 菜单回调都作用在 `_multiTree.SelectedNode` 上（即右键选中的那个节点），而不是参数里的 node。

### 4.8 与树的键盘/命令汇总

| 快捷键 | 作用域 | 行为 |
|---|---|---|
| `Ctrl+O` | 全局 | 打开文件 |
| `Ctrl+Shift+O` | 全局 | 打开文件夹 |
| `Ctrl+Shift+E` | 全局 | 在资源管理器中打开（仅目录节点） |
| `Ctrl+S` | 全局 | 保存全部修改 |
| `F5` | 全局 | 刷新选中节点 |
| `Ctrl+X` / `Ctrl+C` / `Ctrl+V` | 全局 | 剪切/复制/粘贴 |
| `Ctrl+R` | 全局 | 重命名 |
| `Ctrl+E` | 全局 | 编辑值 |
| `Delete` | 全局 | 删除（支持多选批量） |
| `Ctrl+Up` / `Ctrl+Down` | 全局 | 上移/下移（列表内） |
| `Ctrl+F` / `F3` | 全局 | 查找 / 查找下一个 |
| `Ctrl+H` | 全局 | 查找和替换窗口 |
| `F1` | 全局 | 关于 |
| 树内方向键/Home/End/PgUp/PgDn/字母 | 树有焦点 | 见 4.6 |

> “全局”指 WinForms 菜单快捷键（`ToolStripMenuItem.ShortcutKeys`），在窗体范围内生效；即使焦点在树里也优先于树的按键处理（`ProcessCmdKey` 先于控件 `KeyDown`）。

### 4.9 节点能力矩阵（决定所有按钮/菜单启用）

能力位（`NodeCapabilities.cs:6-19`）：`Cut=0x1, Copy=0x2, PasteInto=0x4, Rename=0x8, Edit=0x10, Delete=0x20, CreateTag=0x40, Search=0x80, Reorder=0x100, Refresh=0x200`。

| 节点类型 | Copy | Cut | PasteInto | Rename | Edit | Delete | CreateTag | Search | Reorder | Refresh |
|---|---|---|---|---|---|---|---|---|---|---|
| `TagDataNode`（标量：byte/short/int/long/float/double/string） | ✔ | ✔ | — | ✔* | ✔ | ✔ | — | — | ✔** | — |
| `TagDataNode.Container`（Compound / List） | ✔ | ✔ | ✔ | ✔* | — | ✔ | ✔ | ✔ | ✔** | — |
| 数组节点（Byte/Short/Int/LongArray） | ✔ | ✔ | — | ✔* | ✔（仅 `WINDOWS` 编译符号） | ✔ | — | — | ✔** | — |
| `RegionChunkDataNode` | — | — | ✔ | — | — | ✔ | ✔（声明但**未实现**，见下） | ✔ | — | — |
| `NbtFileDataNode` | — | — | ✔ | ✔（且 `_tree != null`，即已加载） | — | — | ✔ | ✔ | — | ✔ |
| `DirectoryDataNode` | — | — | — | — | — | — | — | ✔ | — | ✔ |
| `RegionFileDataNode` | — | — | — | — | — | — | — | ✔ | — | ✔ |
| `CubicRegionDataNode` | — | — | — | — | — | — | — | ✔ | — | ✔ |
| `RootDataNode` | 同 Compound（但从未作为菜单目标） | | | | | | | | | |

\* Rename 仅在父容器为“命名容器”（`IsNamedContainer`，即 compound 或文件根/区块）时可用。
\** Reorder 仅在父容器为“有序容器”（`IsOrderedContainer`，即 TAG_LIST）时可用；`CanMoveNodeUp = index > 0`，`CanMoveNodeDown = index < count-1`（`TagDataNode.cs:186-204`）。

覆盖（override）导致的特例，必须注意：

| 特例 | 行为 | 出处 |
|---|---|---|
| `TagCompoundDataNode.CanPasteIntoNode` | 直接返回 `NbtClipboardController.ContainsData`（**忽略能力位**；剪贴板有 NBT 数据就为 true） | `TagCompoundDataNode.cs:42-45` |
| `TagListDataNode.CanPasteIntoNode` | 剪贴板数据存在，且（类型 == 列表元素类型 或 列表为空） | `TagListDataNode.cs:40-55` |
| `TagListDataNode.CanCreateTag` | 列表非空时**只允许**与元素同类型；空列表允许任意类型（`TAG_END` 除外） | `TagListDataNode.cs:32-38` |
| `TagCompoundDataNode.CanCreateTag` | 任意已定义类型（`TAG_END` 除外） | `TagCompoundDataNode.cs:37-40` |
| `NbtFileDataNode.CanCreateTag` | 需 `_tree != null && _tree.Root != null` 且类型合法 | `NbtFileDataNode.cs:175-178` |
| `RegionChunkDataNode` | 能力位声明了 `CreateTag`/`PasteInto`，但**没有覆写** `CanCreateTag`/`CreateNode`/`PasteNode` → 实际 `CanCreateTag` 恒为 false，粘贴点击后无任何效果 | `RegionChunkDataNode.cs:39-48` + `DataNode.cs:307-310, 395-398` |
| 数组节点 `CanEditNode` | `#if WINDOWS` 才为 true；文件头注释显示非 Windows 为 false | `TagByteArrayDataNode.cs:21-27` 等 |

### 4.10 多选下的能力判定（`CanOperateOnSelection`）

```csharp
// NodeTreeController.cs:1053-1094
CanOperateOnNodesEx(nodes, pred, out elideChildren):
    caps = GroupCapabilities.All
    foreach node in nodes:
        if node == null || node.Tag not DataNode → false
        if !pred(dataNode, out dataCaps) → false
        caps &= dataCaps
        flag = (dataNode.DeleteNodeCapabilities & ElideChildren) == ElideChildren
        if elideChildren == null: elideChildren = flag
        if elideChildren != flag → false
    if nodes.Count > 1 && !SufficientCapabilities(nodes, caps) → false
    return true
```

`SufficientCapabilities`（`NodeTreeController.cs:1149-1165`）根据“是否同一父容器 / 是否同一类型”四个象限，要求 `caps` 里包含对应的 `GroupCapabilities` 位。

各种操作的 `GroupCapabilities`（`DataNode.cs:316-359`）：

| 操作 | caps | 多选结果 |
|---|---|---|
| Rename / Edit / Cut / Copy / PasteInto / Search / Reorder / Refresh | `Single`（= 0x0） | **多选时一律不可用** |
| Delete | `MultiMixedType \| ElideChildren` | **多选可用**（任意混合） |

删除时若子节点与祖先同时被选中，`ElideChildren` 生效：`ElideChildren` 会剔除“其祖先也在选中集合里”的节点（`NodeTreeController.cs:1096-1117`），即批量删除是“删祖先、跳过其后代”。

**端口结论**：多选唯一的实际功能是批量删除；选中集合 >1 时，除了 `Delete`（菜单项与工具栏按钮）之外所有命令都必须禁用（`Edit` 菜单的 Move Up/Down 也会禁用）。

### 4.11 `UpdateUI` 的三套启用逻辑（必须精确复刻）

`UpdateUI` 有三个分支，调用关系是：控件事件 → `UpdateUI()`（无参）→ 若无多选且选中项是 DataNode → `UpdateUI(DataNode)` → **最后一定会调用** `UpdateUI(IList<TreeNode>)`（`MainForm.cs:505`）。

#### 分支 A：无选中或多选（`MainForm.cs:423-448`）

当 `_nodeTree.SelectedNodes.Count <= 1` 且 `SelectedNode == null` 或 `Tag` 不是 `DataNode` 时：

- 禁用：`_buttonAddTagByte, _buttonAddTagByteArray, _buttonAddTagCompound, _buttonAddTagDouble, _buttonAddTagFloat, _buttonAddTagInt, _buttonAddTagIntArray, _buttonAddTagList, _buttonAddTagLong, _buttonAddTagLongArray, _buttonAddTagShort, _buttonAddTagString, _buttonCopy, _buttonCut, _buttonDelete, _buttonEdit, _buttonPaste, _buttonRefresh, _buttonRename`
- `_buttonSave.Enabled = _controller.CheckModifications()`
- `_buttonFindNext.Enabled = false`
- 禁用菜单：`_menuItemCopy, _menuItemCut, _menuItemDelete, _menuItemEditValue, _menuItemPaste, _menuItemRefresh, _menuItemRename, _menuItemMoveUp, _menuItemMoveDown`
- `_menuItemSave.Enabled = _buttonSave.Enabled`
- `_menuItemFind.Enabled = false`
- `_menuItemFindNext.Enabled = (_searchState != null)`
- 注意：**没有**更新 `_menuItemOpenInExplorer`（会保留上一次的状态）。

实际更常见的是“有选中”，所以下面两个分支才是主体。

#### 分支 B：单选（`MainForm.cs:462-506`）

```
_buttonAddTagX.Enabled = node.CanCreateTag(TAG_X)          // 12 个
_buttonSave.Enabled    = CheckModifications()
_buttonCopy.Enabled    = node.CanCopyNode    && NbtClipboardController.IsInitialized
_buttonCut.Enabled     = node.CanCutNode     && IsInitialized
_buttonDelete.Enabled  = node.CanDeleteNode
_buttonEdit.Enabled    = node.CanEditNode
_buttonFindNext.Enabled= node.CanSearchNode || (_searchState != null)
_buttonPaste.Enabled   = node.CanPasteIntoNode && IsInitialized
_buttonRename.Enabled  = node.CanRenameNode
_buttonRefresh.Enabled = node.CanRefreshNode
_menuItemSave/_menuItemCopy/_menuItemCut/_menuItemDelete/_menuItemEditValue/_menuItemPaste/
_menuItemRename/_menuItemRefresh/_menuItemFind  ← 与同名按钮一致
_menuItemFindNext.Enabled = (_searchState != null)
_menuItemMoveUp.Enabled   = node.CanMoveNodeUp
_menuItemMoveDown.Enabled = node.CanMoveNodeDown
_menuItemOpenInExplorer.Enabled = (node is DirectoryDataNode)
```

#### 分支 C：最终覆盖（`MainForm.cs:508-549`，单选/多选都会走）

```
_buttonAddTagX.Enabled = CanOperateOnSelection(Predicates.CreateXNodePred)   // 12 个
_buttonSave.Enabled    = CheckModifications()
_buttonRename.Enabled  = CanOperateOnSelection(RenameNodePred)
_buttonEdit.Enabled    = CanOperateOnSelection(EditNodePred)
_buttonDelete.Enabled  = CanOperateOnSelection(DeleteNodePred)
_buttonCut.Enabled     = CanOperateOnSelection(CutNodePred) && IsInitialized
_buttonCopy.Enabled    = CanOperateOnSelection(CopyNodePred) && IsInitialized
_buttonPaste.Enabled   = CanOperateOnSelection(PasteIntoNodePred) && IsInitialized
_buttonFindNext.Enabled= CanOperateOnSelection(SearchNodePred) || (_searchState != null)
_buttonRefresh.Enabled = CanOperateOnSelection(RefreshNodePred)
_menuItemSave = _buttonSave.Enabled
_menuItemRename/_menuItemEditValue/_menuItemDelete/_menuItemCut/_menuItemCopy/_menuItemPaste/_menuItemRefresh ← 同名按钮
_menuItemMoveUp   = CanOperateOnSelection(MoveNodeUpPred)
_menuItemMoveDown = CanOperateOnSelection(MoveNodeDownPred)
_menuItemFind     = CanOperateOnSelection(SearchNodePred)
_menuItemFindNext = (_searchState != null)
```

**端口实现建议**：直接实现“分支 C 为最终结果 + 分支 B 只额外负责 `_menuItemOpenInExplorer`”这一等价语义，避免复刻三段覆盖的时序。




---

## 5. 对话框（EditName / EditString / EditValue / Create Tag / Find / About）

> 本节由 Rust 移植时的逐行核对补充，行为以 C# 源码为准。

| 对话框 | 标题 / 尺寸 | 要点 |
|---|---|---|
| EditName | `Edit Name...`，220×72 | 单行文本；OK 时 `Trim()`。空值且 `AllowEmpty=false` → `"You must provide a nonempty name."`；`text != original && invalidNames.Contains(text)` → `"Duplicate name provided."`。`IsModified = _name != _originalName`；未改名时 RenameTagHandler 返回 false（不做任何事）。文件根节点允许空名。 |
| EditString | `Edit String...`，355×169 | 多行文本，无长度限制；OK 时 `Trim()` 后直接写入（不会检查空串）。 |
| EditValue | `Edit Value...`，220×72 | 单行，初值 `tag.ToString()`。按类型解析：Byte 用 `sbyte.Parse`（-128..127，再 unchecked 转为 byte）；Short/Int/Long/Float/Double 用 `Parse`；String 原样。FormatException → `The value is formatted incorrectly for the given type.`；OverflowException → `The value is outside the acceptable range for the given type.`；其它异常静默返回 false。 |
| Create Tag | `Create Tag...`，277×92 | 字段 `Name:`（除列表外必填、禁止重名）与 `Size:`（仅 ByteArray/IntArray/ShortArray/LongArray 显示）。名字 `Trim()` 后空 → 上面的非空提示；重名 → Duplicate。Size 非整数 → `Size must be a valid integer value.`，负数按 0。创建的数组长度 = Size；`TAG_SHORT_ARRAY` 在 `CreateTag()` switch 中没有分支，会回落到 `TagNodeByte`（GUI 也没有 Short Array 按钮）。列表容器不弹此框，直接 Append `DefaultTag(type)`。 |
| Find | `Find`，361×100 | 两个复选框 `Name:` / `Value:` 与两个文本框；文本框 `TextChanged` 自动勾选对应复选框。**MainForm 忽略复选框，直接使用文本内容**（空文本等于匹配全部）；搜索仍要求选中节点 `CanSearchNode`。 |
| About | `About NBTExplorer`，380×144 | 文本 `NBTExplorer {ver}`（AssemblyVersion 2.8.0）、版权、NBTEdit/Fugue 致谢、邮箱与 Github 链接（`https://github.com/jaquadro/NBTExplorer`）。 |

## 6. 搜索与查找替换

### 6.1 普通查找（MainForm）
1. 从当前选中节点开始，`SearchWorker` 深度优先遍历：先展开节点，测试 `TagDataNode`（`NodeName` 与 `NodeDisplay` 的大小写不敏感子串，`InvariantCulture` + `IgnoreCase`），命中后 `yield` 并停止；未修改的临时展开节点会再次折叠。
2. 命中：选中节点、展开其祖先（`FindFrontNode`）。
3. 结束（没有更多结果）：`MessageBox.Show("End of results")`，并清空搜索状态；再次 Find Next 会重新弹出 Find 对话框。
4. 搜索过程中显示 `CancelSearchForm`（标题 `Searching...`，标签为当前节点路径，Cancel 终止）。Rust 版因同步搜索不显示该窗口。

### 6.2 Find and Replace 窗口
- 标题 `Find and Replace`，客户区 718×314；顶部是搜索根面包屑（`ExplorerBarController`，点击祖先按钮可更换搜索根并重置搜索）。
- 左 `Find` 组：工具条（Edit Selected Rule、Delete Selected Rule、分隔、Add Match-All Group、Add Match-Any Group、分隔、Add Any-Type Tag Rule、Add Byte/Short/Int/Long/Float/Double/Text Tag Rule）+ 规则树。
- 右 `Replace` 组：工具条（Edit/Delete Selected Tag、分隔、Add Byte...Compound Tag）+ 替换标签树。
- 复选框原文：`Delete matched tags before applying replacements.`
- 按钮：`Find Next`、`Replace`、`Replace All`、`Cancel`。
- 规则树节点文本：`Search Rules`（Root）、`Match All`（Intersect）、`Match Any`（Union）、`<name> <op> <value>`（数值/文本规则）、`<name> <op> <value>`（Any-Type）。规则只有放在组节点下才能新增/删除；叶子不能作为父节点。
- 规则编辑对话框：标题 `Edit <Type> Tag Rule` / `Edit Wildcard Rule`；分组标题 `Rule`；字段 `Tag Name:`、`Tag Value:` 与操作符下拉框（显示枚举名：Equals/NotEquals/GreaterThan/LessThan/Any；字符串还有 Contains/NotContains/StartsWith/EndsWith；通配还有 Any）。数值规则校验：名字非空且（Any 或值能解析为 long/double），否则 `Rule missing name or value`；字符串/通配只要求名字，否则 `Rule missing name`。
- `ReplaceCurrent`：对当前命中的 **compound 节点**重新跑规则得到 matched 子节点；替换名集合 = 替换树所有 NodeName。若勾选删除复选框，删除所有 matched；否则只删除名字出现在替换名集合中的 matched。然后逐个 `AddTag(name, tag)`（同名已存在则失败即跳过），每次 `SyncTag()`，最后刷新树。
- `Replace All`：从搜索根持续遍历，对所有命中节点执行 ReplaceCurrent，结束时弹出 `End of Results`（大写 R）。
- 关闭：`Cancel`；窗口是**非模态**的（`Show()`），主窗口仍可操作。

### 6.3 Chunk Finder
- 标题 `Chunk Finder`，客户区 470×206。三列：第一行 Region/Chunk/Block，第二行（空）/Local Chunk/Local Block；每组有 `X:`、`Z:` 文本框。
- 文本框为 WatermarkTextBox：初始 Region X/Z 的文本为 `0`，其余字段以派生值作为灰色占位符（如 `(0 to 31)`、`(0 to 511)`、`(0 to 15)`、`(ANY)`）。
- 编辑任一数值字段会按 `FindBlock.ApplyRegion/ApplyChunk/ApplyBlock/ApplyLocalChunk/ApplyLocalBlock` 的公式重算其余字段；派生的字段值为解析后的数字（占位符文本不参与解析则对应值为 null）。
- `Find Chunk` 仅在 Local Chunk X 与 Z 都有值时启用（Enter 接受）。
- 查找算法：只递归 Directory 与 RegionFile；RegionFile 用 `^r\.(-?\d+)\.(-?\d+)\.(mcr|mca)$` 解析自身坐标并与 Region 值比较；RegionChunk 匹配 Local Chunk X/Z。其他节点（NbtFile、CubicRegion、tag 等）不递归。结果为空 → 主窗口 `MessageBox.Show("Chunk not found.")`。

## 7. 十六进制 / 文本数组编辑器
- 窗口标题 `Editing: <tagName>`，客户区 532×355；两个标签页：`Text View`、`Hex View`（Mono 构建没有 Hex View）。
- 初始标签：元素大小 > 1 或 Mono → `Text View`；否则（1 字节数组）→ `Hex View`。
- 底部按钮 `Import`、`Export`、`Cancel`、`OK`；状态栏随标签页切换：
  - Text：`Element N`（根据光标附近的元素序号）。
  - Hex：`0x%04X`（字节偏移，4 位大写十六进制）、`Element N`、右侧 `Insert`/`Overwrite`。
- 文本视图转换：小端有符号 `sbyte/short/int/long`；每行 16/8/4/2 个元素（按元素字节数 1/2/4/8），元素间两个空格，行末 `\r\n`；最后一个不完整元素被丢弃。反向转换按任意空白切分，解析失败的元素写 0，长度 = 元素数 × 字节数。
- 十六进制视图（Be HexBox）：16 字节/行、地址列、十六进制列、ASCII 列；单击定位、拖拽/Shift 扩选、方向键/Home/End/PgUp/PgDn、Delete 删除选中或当前字节、Insert 切换插入/覆盖、Ctrl+X/C/V/A、右键 `Cut`/`Copy`/`Paste`/`SelectAll`。Ctrl+C 复制为大写十六进制（空格分隔）。
- Import/Export：过滤器 `Binary Data|*|Text Data (*.txt)|*.txt`；扩展名 `.txt` 走文本格式，否则原始字节。失败提示 `Failed to import data from "<path>"` / `Failed to export data to "<path>"` 后附 `\n\nException: <msg>`。
- OK：取当前标签页数据；只有 `Modified` 为真才写回标签（数组长度可能改变）。Cancel 放弃。切换 Text View 会因 TextChanged 置 `Modified=true`（原版怪癖）。

## 8. 剪贴板
- 原版 Windows：自定义剪贴板格式名 `NBTExplorer.Windows.NbtClipboardDataWin`，内容为 `[Serializable]` 对象（Name + `NbtClipboardData.SerializeNode` 产生的 NBT 字节，类型为 `{ "root": tag }` 的 NbtTree 字节）；`ContainsData` 只检查该格式。
- 粘贴时 `CopyFromClipboard` 反序列化；非本格式/损坏数据 → null，Paste 变成 no-op。
- Rust 版使用可移植文本 `NBTExplorer1:<base64(name)>:<base64(NBT bytes)>`；详见 [`docs/rust-port.md`](rust-port.md) 的“有意差异”。

## 9. 设置
- `Settings.settings` 仅两项：`RecentFiles`、`RecentDirectories`（`StringCollection`，用户作用域）。
- 保存时机：窗口关闭（在关闭确认之前）、File→Exit；每次打开路径后立即写入（`UpdateOpenMenu` 前后）。
- 最近列表：去重、最多 5 条、最新在前；菜单文本 `&<n> <path>`；点击直接 `OpenPaths`，不做未保存确认。
- 原版位置为 .NET user.config；Rust 版为 `%APPDATA%\NBTExplorer\settings.ini`。

## 10. 其它消息框原文
- `One or more selected files failed to open.`（打开文件失败）
- `Could not open default Minecraft save directory` / `Could not open current directory, this tool is probably not compatible with your platform.`（启动异常路径）
- `Can't open directory`（Open in Explorer 异常标题）
- `You currently have unsaved changes.  <actionMessage>`，标题 `Unsaved Changes`（打开/刷新/退出确认）
- `Not a valid region file.` / `Not a valid cubic region file.`（展开 region 失败，无标题）
- `End of results`（普通查找结束）/ `End of Results`（查找替换结束）
- `Chunk not found.`（Chunk Finder）
- `The value is formatted incorrectly for the given type.` / `The value is outside the acceptable range for the given type.`
- `You must provide a nonempty name.` / `Duplicate name provided.` / `Size must be a valid integer value.`
- `Rule missing name or value` / `Rule missing name`
- 十六进制导入/导出失败串见第 7 节。

## 11. 平台差异（Rust 端口需决策）
- 原版有 WinForms（Windows/Linux+Wine/Mono）与 MonoMac 两套 UI；Rust 版是单一 egui 应用。
- Windows 剪贴板使用 BinaryFormatter，Mac 版使用 `NSPasteboard` 的 `NbtClipboardDataMac`（同样是自定义序列化对象），互不兼容；Rust 版统一文本格式。
- 文件/文件夹对话框：WinForms OpenFileDialog/FolderBrowserDialog vs rfd 原生对话框；过滤器与多选语义保持一致。
- 设置位置与格式不同（user.config → settings.ini）。
- 大小写不敏感搜索与区域敏感排序在 .NET 上依赖系统区域性；Rust 版以 Unicode/ASCII 近似。
- Mono 构建隐藏 Hex View；Rust 版始终提供两种视图。

## 12. egui 复刻要点与风险
- 面板：`Panel::top`（菜单、工具栏）+ `CentralPanel` 树；无状态栏。树用 `ScrollArea::show_rows` 固定行高 18px 绘制，保证大目录性能。
- 多选：Ctrl 切换、Shift 范围（按可见顺序）；只有 Delete 支持多选（与原版一致）。
- 菜单启用状态按“分支 C（最终结果）”实现：单选按能力位，多选只有 Delete，无选中时只保留 Open/Save(按修改)/Recent/Exit/About/Replace/ChunkFinder。
- 模态对话框：`egui::Modal`；Edit String 用多行 TextEdit（Enter 不确认），其它单行对话框 Enter 确认、Escape 取消。
- 查找替换为非模态 `egui::Window`；规则编辑器/替换标签编辑器为嵌套 Modal。
- 界面缩放：默认 125%（`settings::DEFAULT_UI_SCALE`），用 egui 的全局 zoom factor 实现，因此文字、图标、行高、内边距和点击区域一起放大；窗口初始尺寸按同一比例预乘，内容区域与 100% 时一致。原版没有 `View` 菜单，这是为可读性新增的差异：`View → Zoom In / Zoom Out / Reset Zoom`（`Ctrl +`、`Ctrl -`、`Ctrl 0`）与 100%–200% 预设，选择写入 `settings.ini` 的 `[ui] scale`，下次启动沿用。图标改用线性过滤，分数倍缩放时比最近邻更平滑。
- 风险/已知近似：非 ASCII 键的排序与大小写折叠、浮点 G7/G15 的最短表示边界、HexBox 的插入模式细节、树控件的键盘类型跳转（已实现首字符跳转，未实现大小写敏感差异）、规则树图标缺失。

<!-- RUST-PORT-END -->