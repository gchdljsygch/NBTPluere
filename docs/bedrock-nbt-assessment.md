# Bedrock 小端 NBT 支持评估

## 结论

**本轮已实现独立小端 NBT 载荷的自动识别和显式读写，但尚未实现完整 Bedrock 存档支持。**

CLI 默认使用 `--byte-order auto`，可识别的未压缩或压缩小端载荷会自动按小端读取并在保存时保留字节序；仍可显式指定 `--byte-order big|little`。`nbt-format` 的数值、数组、浮点和字符串长度读写已参数化。Bedrock `level.dat` 的 8 字节文件头、非 compound 根和 LevelDB 世界区块仍不在当前代码范围内，不能把“支持小端载荷”等同于“支持全部 Bedrock 存档”。

后续如需完整 Bedrock 支持，应单独增加 `level.dat` header codec、根标签模型和 LevelDB 集成，并按“只读打开 → 显式格式选择 → 写入往返 → 存档/区块集成”的顺序验证。

## 当前实现基线

当前 `nbt-format` 的 `NbtTree`：

- 定宽数值、数组、浮点和字符串长度按显式 `ByteOrder` 读写；底层 API 默认大端，CLI 默认自动识别；
- 文件根必须是带名称的 `TAG_Compound`；
- 字符串长度是有符号 16 位；
- 支持 gzip、zlib、deflate 和未压缩输入，自动探测会保留原压缩方式；
- CLI 默认自动识别可辨识的独立小端 NBT 载荷，也可通过 `--byte-order big|little` 强制指定字节序；
- 自动模式覆盖未压缩、gzip、zlib 和 deflate；显式大端模式仍拒绝可识别的小端 NBT，所有模式都会拒绝 Bedrock `level.dat` 8 字节头部；
- `RegionFile` 面向 Java/Cubic Chunks 的 `.mcr`/`.mca` 扇区布局；
- 模型层 `SharedTree` 也假设根是 compound。

这些假设适合 Java 版和现有 NBTExplorer 用户，但不能直接套用到 Bedrock。当前探测是安全兜底而非完整格式识别：空名称、全零数值等样本在大小端下可能完全同构，因此仍不能保证自动识别所有小端文件。

## Bedrock 存储格式差异

根据 Minecraft Wiki 的格式说明，Bedrock 存储格式使用小端、定宽数值；字符串长度仍是 2 字节小端有符号短整型，字符串内容是 UTF-8。`level.dat` 还有一个 8 字节头：

1. 4 字节小端有符号整型：存储版本；
2. 4 字节小端有符号整型：后续 NBT 数据长度；
3. 之后是未压缩的 NBT 根复合标签。

此外，Bedrock 的 NBT 根可以是列表，而当前 `NbtTree`/`SharedTree` 只接受 compound。Bedrock 世界区块通常位于 LevelDB 的键值记录中，不能由当前 `RegionFile` 直接读取。

网络传输格式又是另一套变体，部分整型使用 ZigZag VarInt；本评估只讨论存档存储格式，不应把传输格式混入文件 codec。

## 主要改造点

1. **字节序参数化（已完成）**
   - `io.rs` 的数值、数组、浮点和字符串长度读写支持 `ByteOrder`。
   - CLI 默认自动识别可辨识的小端载荷并保留字节序，同时保留 `--byte-order big|little` 显式覆盖；含糊样本按 Java 兼容的大端默认值处理。
2. **根标签模型**
   - 将文件根从 `Option<TagCompound>` 泛化为 `Option<Tag>`，或新增独立 `BedrockTree`。
   - 模型层、JSON 导出、GUI 文件节点都需要处理非 compound 根。
3. **`level.dat` 文件头**
   - 读取时校验版本、长度和实际字节数。
   - 写入时保留版本并重算长度，不能把头部当作 NBT 标签载荷。
4. **格式识别**
   - 不能仅凭首字节 `0x0A` 判断大小端；需要头部启发式、显式 `--format bedrock`，或两者结合。
   - 自动识别失败时应拒绝打开，不能猜测后写回。
5. **LevelDB 集成**
   - 需要新的 LevelDB 依赖和区块键解析。
   - 当前 `.mca` region 代码无法通过增加字节序参数复用。
6. **兼容性与回归测试**
   - 收集多个 BDS/MCPE 版本的 `level.dat`、玩家数据和区块样本。
   - 增加未知标签、空列表、非 compound 根、超长字符串和截断文件测试。
   - 对写入进行字节级往返验证，并确保 Java 大端测试保持通过。

## 建议实施阶段

### 阶段 1：独立小端 NBT 载荷（已完成）

`nbt-format` 已支持显式 `ByteOrder` 和自动探测，CLI 默认 `--byte-order auto`，覆盖未压缩、gzip、zlib 和 deflate 载荷的读写，并在保存时保留识别到的字节序。显式 `--byte-order big|little` 仍可用于强制指定，另有已知字节、round-trip、压缩格式和含糊样本默认值回归测试。

### 阶段 2：Bedrock `level.dat` header codec

新增 `nbt-bedrock` 或 `nbt-format::bedrock` 模块，负责：

- 校验 8 字节头部的版本、长度和实际载荷；
- 保留头部版本并重算长度；
- 继续拒绝非 compound 根，或单独扩展根标签模型；
- 收集 BDS/MCPE 版本样本并做逐字节往返测试。

### 阶段 3：Bedrock GUI 编辑

在 header codec 和版本化样本验证通过后，再考虑 GUI 打开、编辑和保存。

### 阶段 4：LevelDB 世界集成

单独评估 LevelDB 读取和事务写入风险；这是与 NBT 字节序独立的工作，不应和普通文件编辑混在一个变更中。

## 风险评级

- **自动/显式小端 NBT 载荷读写（已实现）**：低到中风险；自动模式保留识别到的字节序，含糊样本默认大端，显式选项可强制覆盖，并有已知字节和压缩格式回归测试。
- **Bedrock header codec**：中风险，需要版本化样本、头部校验和根类型处理。
- **Bedrock 文件写入**：中风险，需要保留头部版本并重算长度。
- **LevelDB 世界写入**：高风险，涉及数据库事务、区块键和版本兼容性。

## 参考资料

- [Minecraft Wiki：NBT 格式](https://zh.minecraft.wiki/w/NBT%E6%A0%BC%E5%BC%8F)
- [Minecraft Wiki：基岩版存档格式](https://www.mcshuo.com/encyclopedia/mechanics/bedrock-level-format)
- [Bedrock NBT Format Reference](https://w1zardz.github.io/bedrock-nbt-editor/nbt-format)
