# `nbtutil` CLI 参考

`nbtutil` 默认保留旧 NDesk 风格选项和文本输出。备份和输出策略为显式选项，字节序默认自动识别；自本次复测修复起，所有模式的实际失败都返回非零退出码。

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
| `$.Longs[5]` | 选择 `LongArray` 的第 5 个元素 |
| `$.Longs[-1]` | 从数组末尾选择元素 |
| `$.Inventory[+]` | 向列表追加，仅用于 `create` |
| `Player.Health` | 可省略 `$` 的简写 |

标签路径不参与文件系统通配符解析，也不会改变 `--path` 的 `/`、`\`、`*`、`?`、`**` 行为。路径组件支持通配符，例如 `*.nbt` 只匹配当前目录的 NBT 文件，`**/*.nbt` 递归匹配子目录；`**` 本身递归收集文档文件，不会进入 NBT 标签。路径不存在时命令会失败，不会静默回退到根节点。

列表以及 `ByteArray`、`ShortArray`、`IntArray`、`LongArray` 都支持正、负索引。数组元素是标量，可直接用于 `--print`、`--set` 和 `--setvalue`；替换数组元素时必须保持元素类型不变。

## SNBT 编辑命令

`--set`、`--create`、`--merge` 都接收标准 SNBT 文本：

```powershell
# 替换标签，允许改变 compound 成员的标签类型；缺失的中间 compound 会自动创建
nbtutil --path level.dat --tag-path '$.Data.Player.Health' --set '20s'
nbtutil --path level.dat --tag-path '$.New.Nested.Value' --set '42'

# 直接修改 LongArray 元素；负索引从数组末尾计数
nbtutil --path level.dat --tag-path '$.Data.Longs[5]' --set '42L'
nbtutil --path level.dat --tag-path '$.Data.Longs[-1]' --setvalue '99'

# 在 compound 中创建新标签
nbtutil --path level.dat --tag-path '$.Data.Player.Metadata' --create '{Flags:[B;1b,0b],Name:"Alex"}'

# 向列表追加；也可以直接写 --tag-path '$.Inventory'
nbtutil --path level.dat --tag-path '$.Data.Player.Inventory[+]' --create '{id:"minecraft:stone",Count:1b}'

# 递归合并 compound；同名 compound 深度合并，其他值替换；缺失目标会先创建空 compound
nbtutil --path level.dat --tag-path '$.Data' --merge '{Player:{Health:20s},GameRules:{doDaylightCycle:0b}}'
nbtutil --path level.dat --tag-path '$.New.Merged' --merge '{Flag:1b}'

# 删除标签；根 `$` 不可删除
nbtutil --path level.dat --tag-path '$.Data.Player.OldTag' --remove

# 文件不存在时，用 --create 创建新的 gzip NBT 文件
nbtutil --path new.dat --create '{LevelName:"New World"}'

# 新建未压缩文件并指定根名称
nbtutil --path raw.nbt --create '{Value:42}' --compression none --root-name custom

# 显式覆盖已有文档根，同时更换压缩格式和根名称
nbtutil --path existing.dat --create '{Value:42}' --overwrite --compression zlib --root-name replacement

# 大 SNBT 从文件读取，避免 Windows 命令行长度限制；也可用 - 从 stdin 读取
nbtutil --path level.dat --tag-path '$.Data.Blob' --set '@payload.snbt'
Get-Content -Raw payload.snbt | nbtutil --path level.dat --tag-path '$.Data.Blob' --set -
```

`--set` 和 `--merge` 只自动创建缺失的 compound 中间节点，不会覆盖已有的标量或列表父节点，也不会隐式扩展列表下标。`--create` 默认仍拒绝覆盖非空根；`--overwrite` 只用于根标签路径 `$`，`--compression` 和 `--root-name` 也仅用于根创建/替换。新建文件默认 `gzip`、根名称空字符串。

SNBT 支持：

- `1b`、`2s`、`3`、`4L`、`1.5f`、`2.5d`；
- 无后缀整数默认 `int`，无后缀小数默认 `double`；
- 单引号/双引号字符串与常用转义；
- `[I;1,2,3]`、`[B;1b,2b]`、`[L;1L]`；
- 复合标签和同类型列表；短整型请使用标准列表 `[1s,2s]`（兼容别名 `[S;1s,2s]` 也会写成标准 `TAG_LIST`/`TAG_SHORT`，不会写出非标准类型 13）。

`[F;...]` 和 `[D;...]` 不是当前支持的 NBT 数组类型，解析器会明确报错，不会再静默生成字符串列表；请使用 `[1.5f,2.5f]` 这样的浮点列表。

列表元素必须保持列表声明的类型。文件根和 region chunk 根必须保持 compound。

## 内容预演

`--simulate` 是编辑类命令的干运行选项。命令会在内存中执行相同的编辑和即时校验，并输出编辑后的 SNBT 内容，但不会保存 NBT、创建备份或锁文件。它适用于 `--setvalue`、`--setlist`、`--set`、`--remove`、`--create`、`--merge` 和 `--json`；不能与只读的 `--print`/`--printtree` 组合使用。

```powershell
# 预演替换标签；输出包含 Health:42s 的完整根 compound
nbtutil --path level.dat --tag-path '$.Data.Player.Health' --set '42s' --simulate

# --path 指向嵌套标签时，预演内容以该选中标签为根
nbtutil --path level.dat/Data/Player/Health --setvalue 20 --simulate

# 预演新建文件；不会创建 new.dat 或锁文件
nbtutil --path new.dat --create '{LevelName:"New World"}' --simulate

# 预演 JSON 导出；JSON 写到标准输出，不创建 out.json
nbtutil --path level.dat --json out.json --simulate

# 预演删除；保留原文件，也不创建备份
nbtutil --path level.dat --delete-file --simulate
```

文本模式先输出 `<path>: SIMULATED (not saved)`，再输出预演内容，最后输出普通汇总。SNBT 预演不包含 NBT 根名称；新建文件的压缩格式和根名称仍会按命令选项在内存中设置，但不会写入磁盘。`--max-output` 对预演文本同样生效。

配合 `--machine-json` 或 `--agent` 时，标准输出仍只有一条 JSON：

```powershell
nbtutil --path level.dat --tag-path '$.Data.Player.Health' --set '42s' --simulate --agent
```

预演响应在顶层和每个成功结果中包含 `simulated:true`，结果中包含 `saved:false`。NBT 编辑结果额外包含 `preview`（编辑后的 SNBT 字符串），并保留现有的 `type`、`value` 和 agent `tree`；`--json` 的 `preview` 是 JSON 文本，`output` 仍是原本计划写入的文件路径。`--remove` 在预演结果中返回 `removed:false`，`--delete-file` 返回 `deleted:false`。`validated:true` 表示内存中的编辑结果已通过即时校验，不代表文件已保存。编辑或校验失败时不会返回预演内容，退出码与普通命令一致。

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
- `results[].type` 显式说明 NBT 类型；`byte` 和字节数组按有符号数值输出。`long` 和 `long_array` 始终输出十进制字符串，避免 JavaScript `JSON.parse` 丢失超过 53 位的精度。
- 成功的编辑结果包含 `results[].validated:true`，表示保存前即时校验已通过；配合 `--simulate` 时表示内存中的即时校验已通过，文件不会保存。
- 非有限浮点数输出为字符串，避免生成非法 JSON。
- 参数、标签路径、读取或操作失败时返回 `{"ok":false,...}`，进程退出码非零；批量中单个目标的读取或操作失败会在 `results[].error` 中保留具体原因。
- `--json-machine` 是 `--machine-json` 的别名。

## Agent 结构化返回与整树回显

`--agent` 隐含 `--machine-json`，用于让自动化 agent 直接消费命令结果。标准输出仍然只有一条 JSON，不输出人类可读的进度、`OK` 或汇总；失败时退出码与 `--machine-json` 一致。

```powershell
# 读取选中值，同时返回整个 NBT 文件的类型化树
nbtutil --path level.dat --tag-path '$.Data.Player.Health' --print --agent

# 修改成功后返回保存后的整棵树；即使 --path 指向嵌套标签，树根仍是整个文件
nbtutil --path level.dat/Data/Player/Health --setvalue 20 --agent

# 删除标签后返回不含该标签的整棵树
nbtutil --path level.dat --tag-path '$.Data.Player.OldTag' --remove --agent

# 限制单个树/选中值的 JSON 字节数；0 表示不限
nbtutil --path level.dat --print --agent --max-tree-bytes 1048576
```

Agent 成功响应示例（节选）：

```json
{
  "ok": true,
  "mode": "agent",
  "command": "setvalue",
  "results": [
    {
      "path": "C:/world/level.dat/Data/Player/Health",
      "ok": true,
      "validated": true,
      "type": "short",
      "value": 20,
      "tree_path": "C:/world/level.dat",
      "tree": {
        "name": "",
        "type": "compound",
        "children": [
          {"name": "Data", "type": "compound", "children": []}
        ]
      }
    }
  ],
  "summary": {"succeeded": 1, "failed": 0}
}
```

整树约定：

- `path` 和 `tree_path` 都是绝对路径，并统一使用 `/` 分隔符；嵌套标签的 `path` 在文档路径后追加标签名，`tree_path` 始终指向文档根本身。同名文件位于不同目录时不会混淆。
- `tree` 始终从文档根开始，而不是只返回 `--tag-path` 选中的子树。region chunk 的文档路径形如 `C:/world/r.0.0.mca/5.7`。
- 每个节点都有 `name` 和 `type`。标量与 primitive array 使用 `value`；compound 使用 `children`；list 额外包含 `element_type`，其子节点名称是字符串形式的索引。
- `byte` 和字节数组按有符号数值输出；非有限浮点数输出为字符串。`long` 和 `long_array` 的数值统一输出为十进制字符串，避免 JavaScript `number` 丢失超过 53 位的精度。
- `--max-tree-bytes` 默认 `1048576`（1 MiB），分别限制单个结果的 `tree` 和选中 `value` 的 JSON 字节数；`0` 表示不限。树超限时保留根路径和预算内可容纳的兄弟/子节点，无法容纳的节点变为带 `original_bytes` 的 `{"name":...,"type":...,"truncated":true}`，不会再把整树替换成一个标记；同时增加 `tree_truncated`、实际完整字节数和预算字段。选中值超限时仍使用 `{"truncated":true}`。
- 编辑结果中的树在保存和即时校验成功后生成，不受 `--max-output` 截断影响；`--simulate` 时则在内存中的即时校验成功后生成，并通过 `simulated:true` 明确标记为预演。编辑失败时不返回 `tree`，避免把未提交的内存状态误认为文件内容。
- `--print`/`--printtree` 遇到目录时会展开为目录下的文档目标；region 文件会展开到 chunk。通配符或目录选中多个目标时，每个成功结果分别附带自己的树。`--delete-file` 没有 NBT 树，只返回 `deleted:true`。
- 不带 `--agent` 的 `--machine-json` 保持原有响应结构，不添加 `mode`、`tree` 或 agent 专用截断字段。

### 失败响应结构

Agent 模式区分两类失败：

- 操作级失败（单个目标编辑、保存、删除失败，或批量中部分目标失败）：包含 `mode`、`ok`、`command`、`results`、`summary`，失败原因位于 `results[].error`。
- 全局失败（参数错误、文件不存在、通配符没有匹配目标）：只包含 `mode`、`ok`、`error`，不包含 `command`、`results` 或 `summary`。

保存失败仍返回退出码 `2`，但会保留操作级信封，便于 agent 同时看到成功和失败目标。

## 输出与错误策略

```powershell
# 本次命令的文本总输出最多 120 个字符（包含换行），超出部分变为 ...
nbtutil --path level.dat --printtree --max-output 120

# 机器 JSON 的总输出最多 1 MiB；超限时保留有效 JSON 并标记 output_truncated
nbtutil --path level.dat --print --machine-json --max-output 1048576

# 简洁错误输出
nbtutil --path level.dat --tag-path '$.Data.Player.Health' --set 'bad' --friendly-errors
```

`--max-output 0` 表示不截断。文本模式按 Unicode 字符计算整个命令的标准输出（含换行），因此 `--printtree` 不会无限增长；机器 JSON 按 UTF-8 字节计算完整响应。机器 JSON 超限时先将 `tree`/`value` 替换为截断标记，如仍超限则保留 `ok`、`command`、`mode`、`summary` 等摘要并增加 `output_truncated:true` 和 `original_output_bytes`。输出截断不会改变文件内容或命令退出码。

文件不存在、路径未匹配、NBT 读取失败、标签路径不存在和编辑失败在默认文本模式、`--friendly-errors` 与 `--machine-json` 下都会返回非零退出码。`--friendly-errors` 只改变错误文案，不再单独控制退出码。

## 并发编辑

编辑命令在读取文档前会获取跨进程排他锁，直到保存完成并释放文档。锁保存在文档旁的 `<文件名>.nbtutil.lock` sidecar 文件中，避免原子替换导致锁失效；锁文件会保留，但内容为空，可安全删除（删除前应确保没有编辑器正在运行）。只读命令和 GUI 默认不获取该锁。并发修改同一文件时会串行读取最新内容，避免后保存者覆盖先保存者的更新。

## 单文件即时校验

每次修改单个 NBT 文件或 region chunk 后，CLI 会在原子保存前将当前树按原字节序序列化并重新解析。序列化失败、根标签丢失或载荷无法读回时，该文件不会保存，也不会创建备份；通配符批次中的其他文件仍会继续处理。

机器 JSON 的成功编辑结果会包含 `"validated":true`。只读命令不执行保存前校验，也不会添加该字段。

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

独立 NBT 载荷默认使用 `--byte-order auto`，自动识别可辨识的小端文件，并在保存时保留识别到的字节序：

```powershell
nbtutil --path little.nbt --tag-path '$.Data.Value' --print
nbtutil --path little.nbt --tag-path '$.Data.Value' --set '42'
nbtutil --path little.nbt --tag-path '$.Data.Value' --print --byte-order auto

# 需要强制指定时仍可使用显式字节序
nbtutil --path little.nbt --tag-path '$.Data.Value' --set '42' --byte-order little
nbtutil --path new-little.nbt --create '{Value:42}' --byte-order little
```

`--byte-order big`（别名 `be`）和 `little`（别名 `le`）用于强制指定字节序。自动识别覆盖未压缩、gzip、zlib 和 deflate 载荷；空名称、全零数值等文件在两种字节序下可能完全同构，此时按 Java 兼容的大端默认值处理。新建文件在 `auto` 模式下默认写入大端。

该选项只改变 NBT 载荷的数值、数组和字符串长度字节序，不会把 Bedrock `level.dat` 的 8 字节头或 LevelDB 容器当作普通 NBT 解析。

## 退出码

| 退出码 | 含义 |
|---|---|
| `0` | 成功 |
| `1` | 参数、读取、路径或操作失败（包括默认文本模式） |
| `2` | 选项解析、标签路径或保存失败 |

## Bedrock

当前版本支持自动识别和显式 `--byte-order little` 读写独立小端 NBT 载荷，但不支持 Bedrock `level.dat` 的 8 字节头部、非 compound 根或 LevelDB 世界存档。自动模式会保留识别到的字节序；显式 `--byte-order big` 仍会拒绝可识别的小端 NBT，避免把文件按大端解析后写坏。由于空名称、全零数值等文件在两种字节序下可能完全同构，自动探测不能保证识别所有小端样本；处理此类文件时必须显式选择字节序。格式差异和后续工作见 [Bedrock 小端 NBT 支持评估](bedrock-nbt-assessment.md)。
