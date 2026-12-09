# 跨平台构建与安装器

项目通过统一的 `cargo xtask dist` 入口构建 Release 二进制并生成当前操作系统的安装/分发产物。版本号直接读取 `[workspace.package].version`，不需要在脚本中维护第二份版本信息。

## 产物矩阵

| 目标平台 | 默认格式 | 产物 |
| --- | --- | --- |
| Windows x64 | Inno Setup | `NBTExplorer-<版本>-win64-setup.exe` |
| Linux x86_64 / aarch64 | 便携归档 + DEB | `NBTExplorer-<版本>-linux-<架构>.tar.gz`、`.deb` |
| macOS x86_64 / arm64 | APP 归档 + DMG | `NBTExplorer-<版本>-macos-<架构>-app.tar.gz`、`.dmg` |

每个产物都会生成同名的 `.sha256` 文件，`dist/SHA256SUMS` 汇总本次生成的所有产物。

## 环境检查

在仓库根目录执行：

```sh
cargo xtask doctor
```

命令会检查 Rust 工具链和当前平台的打包工具：

* Windows：Inno Setup 6.5 或更高版本
* Linux：`dpkg-deb`
* macOS：`sips`、`iconutil`、`hdiutil`、`codesign`

Windows 可安装 Inno Setup：

```powershell
winget install --id JRSoftware.InnoSetup -e
```

## 统一构建

```sh
# 按当前平台生成全部默认格式
cargo xtask dist

# 已完成 cargo build --release 时复用二进制
cargo xtask dist --skip-build

# 只生成某一种格式
cargo xtask dist --formats inno
cargo xtask dist --formats tar,deb
cargo xtask dist --formats app,dmg

# 指定输出目录
cargo xtask dist --output-dir release-artifacts
```

也可以使用包装脚本：

```powershell
# Windows / PowerShell
.\installer\build.ps1

# Linux / macOS
sh installer/build.sh
```

原有的 Windows 命令保持兼容：

```powershell
.\installer\build-windows.ps1
.\installer\build-windows.ps1 -SkipBuild
.\installer\build-windows.ps1 -InnoSetupPath "C:\Program Files (x86)\Inno Setup 6\ISCC.exe"
```

## 目标与交叉编译

未指定 `--target` 时使用 `rustc -vV` 报告的主机目标。支持：

```text
x86_64-pc-windows-msvc
x86_64-pc-windows-gnu
x86_64-unknown-linux-gnu
aarch64-unknown-linux-gnu
x86_64-apple-darwin
aarch64-apple-darwin
```

示例：

```sh
cargo xtask dist --target aarch64-unknown-linux-gnu --formats tar,deb
cargo xtask dist --target aarch64-apple-darwin --formats app,dmg
```

交叉编译需要预先安装对应目标的 Rust 目标、链接器和系统库。安装器格式必须在目标操作系统本机生成，例如 Windows EXE 只能在 Windows 上打包，DMG 只能在 macOS 上打包；不支持从 Linux 直接生成 Windows 或 macOS 安装器。

## Windows

Windows 产物使用 Inno Setup，包含：

* `nbtexplorer.exe` 与 `nbtutil.exe`
* 应用图标、开始菜单/桌面快捷方式
* `README.md`、`LICENSE.txt` 与 `docs/`
* 简体中文和英文安装界面

所有版本使用稳定 `AppId`，重复安装会覆盖升级，并保留 `%APPDATA%\NBTExplorer` 用户设置。安装、升级、卸载和静默部署细节见 [windows-installer.md](windows-installer.md)。

当前流程不包含 Authenticode 签名。正式发布前应使用组织证书调用 `signtool.exe` 签名。

## Linux

### DEB

```sh
sudo apt install ./NBTExplorer-<版本>-linux-x86_64.deb
```

DEB 安装 GUI、CLI、桌面入口和图标到 `/usr/bin`、`/usr/share/applications` 等标准位置。升级由系统包管理器处理，卸载不会删除 `$XDG_CONFIG_HOME/nbtexplorer` 或 `$HOME/.config/nbtexplorer` 中的用户设置。

### 便携归档

```sh
tar -xzf NBTExplorer-<版本>-linux-x86_64.tar.gz
cd NBTExplorer-<版本>-linux-x86_64-portable
./install.sh /usr/local
```

`install.sh` 默认安装到 `/usr/local`，也可以指定其他绝对路径。便携归档不要求系统启用 AppImage、Flatpak 或 Snap。

## macOS

```sh
open NBTExplorer-<版本>-macos-arm64.dmg
```

将 `NBTExplorer.app` 拖入 `Applications`。APP 归档适合需要自行放置或校验产物的场景：

```sh
tar -xzf NBTExplorer-<版本>-macos-arm64-app.tar.gz
```

打包流程会生成 ICNS、写入 `Info.plist` 并做 ad-hoc 签名。当前流程不包含 Developer ID 签名或 Apple 公证；对外分发前应替换为正式签名和公证流程。

## CI 发布

[`.github/workflows/release.yml`](../.github/workflows/release.yml) 在 Windows、Ubuntu 和 macOS 上并行执行：

1. `cargo xtask doctor`
2. `cargo test -p xtask`
3. `cargo xtask dist --formats <平台格式>`
4. 上传 `dist/` 中的产物与校验文件

推送 `v*` 标签时，所有平台成功后创建或更新 GitHub Release；手动触发工作流时只构建并上传 Actions artifacts，不发布 Release。

## 校验

```sh
sha256sum -c SHA256SUMS
```

Windows PowerShell：

```powershell
Get-FileHash .\NBTExplorer-<版本>-win64-setup.exe -Algorithm SHA256
```

## 当前限制

* Windows 仅生成 x64 安装器。
* Linux DEB 仅面向 glibc 的 x86_64/aarch64。
* macOS 产物未签名/未公证到可公开发行的程度。
* 不生成代码签名、自动更新器或软件包仓库索引。
