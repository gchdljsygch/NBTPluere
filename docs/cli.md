# `nbtutil` CLI 参考

`nbtutil` 默认保留旧 NDesk 风格选项和文本输出。新增格式、备份和输出策略均为显式选项；自本次复测修复起，所有模式的实际失败都返回非零退出码。

## 文件路径与标签路径

- `--path`（兼容 `-path`、`/path:`）：选择文件、目录、region chunk 或现有标签节点，语义保持不变。
- `--tag-path`（别名 `--tagpath`）：只解析 NBT 标签路径，默认是 `$`；对 `--print`、`--printtree` 和 SNBT 编辑命令都生效。

标签路径语法：

| 写法 | 含义 |
|---|---|
| `$` | 当前 `--path` 选中节点的根；文件表示根 compound |
| `$.Player.Health` | 逐级选择 compound 成员 |
| `$["a.b"]` 或 `$['a.b']` | 选择包含点号等字符的键 |
| `$.Inventory[0]` | 选择列表元素 |
| `$.Inventory[-1]` | 从列表末尾选择元素 |
| `$.Inventory[+]` | 向列表追加，仅用于 `create` |
| `Player.Health` | 可省略 `$` 的简写 |

标签路径不参与文件系统通配符解析，也不会改变 `--path` 的 `/`、`\`、`*`、`**` 行为。路径不存在时命令会失败，不会静默回退到根节点。

## SNBT 编辑命令

`--set`、`--create`、`--merge` 都接收标准 SNBT 文本：

```powershell
# 替换标签，允许改变 compound 成员的标签类型
nbtutil --path level.dat --tag-path '$.Data.Player.Health' --set '20s'

# 在 compound 中创建新标签
nbtutil --path level.dat --tag-path '$.Data.Player.Metadata' --create '{Flags:[B;1b,0b],Name:"Alex"}'

# 向列表追加；也可以直接写 --tag-path '$.Inventory'
nbtutil --path level.dat --tag-path '$.Data.Player.Inventory[+]' --create '{id:"minecraft:stone",Count:1b}'

# 递归合并 compound；同名 compound 深度合并，其他值替换
nbtutil --path level.dat --tag-path '$.Data' --merge '{Player:{Health:20s},GameRules:{doDaylightCycle:0b}}'

# 删除标签；根 `$` 不可删除
nbtutil --path level.dat --tag-path '$.Data.Player.OldTag' --remove

# 文件不存在时，用 --create 创建新的 gzip NBT 文件
nbtutil --path new.dat --create '{LevelName:"New World"}'
```

SNBT 支持：

- `1b`、`2s`、`3`、`4L`、`1.5f`、`2.5d`；
- 无后缀整数默认 `int`，无后缀小数默认 `double`；
- 单引号/双引号字符串与常用转义；
- `[I;1,2,3]`、`[B;1b,2b]`、`[L;1L]`、`[S;1s]`；
- 复合标签和同类型列表。

`[F;...]` 和 `[D;...]` 不是当前支持的 NBT 数组类型，解析器会明确报错，不会再静默生成字符串列表；请使用 `[1.5f,2.5f]` 这样的浮点列表。

列表元素必须保持列表声明的类型。文件根和 region chunk 根必须保持 compound。

## 机器可读 JSON

```powershell
nbtutil --path level.dat --tag-path '$.Data.Player.Health' --print --machine-json
```

示例输出：

```json
{"ok":true,"command":"print","results":[{"path":"/level.dat","ok":true,"type":"short","value":20}],"summary":{"succeeded":1,"failed":0}}
```

约定：

- 标准输出只包含一条 JSON；人类可读的进度、`OK` 和汇总不会输出。
- `results[].type` 显式说明 NBT 类型；`byte` 和字节数组按有符号数值输出。
- 非有限浮点数输出为字符串，避免生成非法 JSON。
- 参数、标签路径、读取或操作失败时返回 `{"ok":false,...}`，进程退出码非零；读取失败会在 `results[].error` 中保留具体原因。
- `--json-machine` 是 `--machine-json` 的别名。

## 输出与错误策略

```powershell
# 每个标签显示行最多 120 个字符，超出部分变为 ...
nbtutil --path level.dat --printtree --max-output 120

# 简洁错误输出
nbtutil --path level.dat --tag-path '$.Data.Player.Health' --set 'bad' --friendly-errors
```

`--max-output 0` 表示不截断。截断按 Unicode 字符计数，不影响文件内容。

文件不存在、路径未匹配、NBT 读取失败、标签路径不存在和编辑失败在默认文本模式、`--friendly-errors` 与 `--machine-json` 下都会返回非零退出码。`--friendly-errors` 只改变错误文案，不再单独控制退出码。

## 备份策略

默认行为保持不变：覆盖已有文件前写入同目录的 `<文件名>.bak`。

```powershell
--backup bak          # 默认，固定 .bak
--backup timestamp    # <文件名>.<秒>.<纳秒>.<序号>.bak
--backup never        # 不创建备份
--backup-dir backups  # 将备份放到指定目录；目录按需创建
```

`none` 是 `never` 的别名。备份失败时不会发布新文件。普通 NBT 和 region 保存使用同一套原子替换逻辑。

## 删除文件

`--delete-file` 删除 `--path` 指定的单个普通文件，并沿用同一套备份策略：

```powershell
# 默认先创建 test.dat.bak，再删除 test.dat
nbtutil --path test.dat --delete-file

# 不保留备份地删除
nbtutil --path test.dat --delete-file --backup never

# 删除并保留带时间戳的备份
nbtutil --path test.dat --delete-file --backup timestamp --backup-dir backups
```

通配符、目录和不存在的路径会被拒绝。备份失败时原文件保持不变。该命令不解析 NBT 内容，也不会删除 region chunk 或标签；删除标签仍使用 `--remove`。

## 字节序

独立 NBT 载荷默认按 Java 大端格式读写。处理小端 NBT 时必须显式声明：

```powershell
nbtutil --path little.nbt --tag-path '$.Data.Value' --print --byte-order little
nbtutil --path little.nbt --tag-path '$.Data.Value' --set '42' --byte-order little
nbtutil --path new-little.nbt --create '{Value:42}' --byte-order little
```

`--byte-order big`（别名 `be`）是默认值，`little`（别名 `le`）用于小端载荷。该选项只改变 NBT 载荷的数值、数组和字符串长度字节序，不会把 Bedrock `level.dat` 的 8 字节头或 LevelDB 容器当作普通 NBT 解析。

## 退出码

| 退出码 | 含义 |
|---|---|
| `0` | 成功 |
| `1` | 参数、读取、路径或操作失败（包括默认文本模式） |
| `2` | 选项解析、标签路径或保存失败 |

## Bedrock

当前版本支持显式 `--byte-order little` 读写独立小端 NBT 载荷，但不支持 Bedrock `level.dat` 的 8 字节头部、非 compound 根或 LevelDB 世界存档。默认大端模式仍会拒绝可识别的未压缩或压缩小端 NBT，避免把文件按大端解析后写坏。由于空名称、全零数值等文件在两种字节序下可能完全同构，自动探测不能保证识别所有小端样本；处理此类文件时必须显式选择字节序。格式差异和后续工作见 [Bedrock 小端 NBT 支持评估](bedrock-nbt-assessment.md)。
