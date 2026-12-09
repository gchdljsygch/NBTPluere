# Windows 安装包

Rust 主项目使用 [Inno Setup](https://jrsoftware.org/isdl.php) 生成 Windows x64 安装程序。安装包不是在线更新器；升级方式是下载新版本的安装包后重复安装。

## 构建环境

* Windows 10 或更高版本
* Rust 1.80 或更高版本
* Inno Setup 6.5 或更高版本（脚本使用 `x64compatible` 架构标识）

安装 Inno Setup：

```powershell
winget install --id JRSoftware.InnoSetup -e
```

也可以通过 `-InnoSetupPath` 参数指定编译器，无需将它加入 `PATH`：

```powershell
.\installer\build-windows.ps1 -InnoSetupPath "C:\Program Files (x86)\Inno Setup 6\ISCC.exe"
```

## 生成安装包

在仓库根目录执行：

```powershell
.\installer\build-windows.ps1
```

兼容脚本内部调用统一的 `cargo xtask dist --formats inno`。xtask 会读取 `Cargo.toml` 中 `[workspace.package]` 的版本，执行 `cargo build --release`，然后生成：

```text
dist\NBTExplorer-<版本>-win64-setup.exe
dist\NBTExplorer-<版本>-win64-setup.exe.sha256
dist\SHA256SUMS
```

如果已经完成 Release 构建，可以跳过 Cargo 构建：

```powershell
.\installer\build-windows.ps1 -SkipBuild
```

安装包包含：

* `nbtexplorer.exe`：GUI 程序
* `nbtutil.exe`：命令行程序
* `NBTExplorer.ico`：应用、开始菜单、桌面与卸载快捷方式图标
* `README.md`、`LICENSE.txt` 与 `docs\`
* 简体中文和英文安装界面

当前脚本不包含代码签名。未签名安装包可能触发 Windows SmartScreen 提示；正式发布时可在 `build-windows.ps1` 编译成功后加入组织的 `signtool.exe` 签名流程。

## 安装与覆盖升级

安装器默认安装到：

```text
C:\Program Files\NBTExplorer
```

安装过程需要管理员权限，并在开始菜单创建 NBTExplorer 快捷方式。用户可以选择是否创建桌面快捷方式。

升级步骤：

1. 关闭正在运行的 NBTExplorer。
2. 运行新版本的 `NBTExplorer-<版本>-win64-setup.exe`。
3. 按安装向导完成安装。

所有版本使用相同的 Inno Setup `AppId`。因此新安装包会识别已有安装并覆盖程序文件，而不是创建第二份并行安装。安装器使用 Windows Restart Manager 关闭仍在运行的被打包程序。

以下用户数据不位于安装目录，覆盖升级和卸载均不会删除：

```text
%APPDATA%\NBTExplorer\settings.ini
```

其中保存界面语言、缩放和最近文件/目录。升级前仍应保存正在编辑的 NBT 文件。

## 卸载

在 Windows“设置 → 应用 → 已安装的应用”中选择 NBTExplorer 并卸载，或运行开始菜单中的 `Uninstall NBTExplorer`。

卸载只删除安装器登记的程序文件、文档和快捷方式，不删除 `%APPDATA%\NBTExplorer`。如需彻底清除用户设置，请在卸载后手动删除该目录。

## 静默安装与日志

安装器支持 Inno Setup 标准静默参数，可用于批量部署或自动化测试：

```powershell
.\NBTExplorer-1.0.0-win64-setup.exe /VERYSILENT /SUPPRESSMSGBOXES /NORESTART /LOG="install.log"
```

指定自定义安装目录：

```powershell
.\NBTExplorer-1.0.0-win64-setup.exe /DIR="D:\Apps\NBTExplorer" /VERYSILENT /SUPPRESSMSGBOXES /NORESTART
```
