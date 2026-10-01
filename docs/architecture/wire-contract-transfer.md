# Wire 契约：客户端↔客户端文件传输协议（chunk/bitmap/ack，U-C-02）

  > 唯一真源。发送端实现 = crates/aerofold-send；接收端实现 = aerofold-recv 程序。
  > 编解码共享 = crates/aerofold-wire `transfer` module；向量 = wire/vectors/transfer-*.json（双 crate 同吃）。
  > 承载 = 任意机密认证字节流（AsyncRead+AsyncWrite；relay E2E 腿 / QUIC 直连腿同契约）。
  > 修订纪律：改本页必须同步改实现与向量（同窗单任务）；歧义发现回写本页 + 实现，禁只改一侧。

### C-0 页定位

本页 = AeroFold 客户端↔客户端文件传输协议（chunk/bitmap/ack）唯一真源。承载 = 任意「机密、认证的字节流」（`AsyncRead + AsyncWrite`；relay E2E 腿与 QUIC 直连腿同契约，见 crates/aerofold-transport）。服务端不在本协议路径上（C5/C3 架构裁定：纯流式管道）。发送端实现 = crates/aerofold-send（U-C-02）；接收端实现 = aerofold-recv 程序（按本页逐字实现）。编解码共享面 = crates/aerofold-wire `transfer` module + `wire/vectors/transfer-*.json`（双 crate 测试同吃，改向量必两侧同步）。

### C-1 帧信封

全部帧统一信封：`[len:u32 BE][type:u8][payload: len-1 字节]`。`len` 计数含 type 字节（最小值 1）。`MAX_FRAME_LEN = 33_619_968`（= 32 MiB + 64 KiB = 33_554_432 + 65_536 = 0x02010000）：len 恰等上界合法，超出即 `FrameTooLarge` 协议错，读方必须关闭流。len < 1（= 0）同判协议错。多帧顺序无约束（除 C-8 会话阶段序）；读方按 type 分发，未知 type = `UnknownType` 协议错并关闭流。

### C-2 type 注册表

| type | 名 | 方向 | payload 编码 |
|---|---|---|---|
| 0x01 | HELLO | sender→receiver | JSON（C-3） |
| 0x02 | BITMAP | receiver→sender | JSON（C-5） |
| 0x03 | CHUNK | sender→receiver | 二进制（C-4） |
| 0x04 | ACK | receiver→sender | JSON（C-6） |
| 0x05 | DONE | sender→receiver | JSON（C-7） |
| 0x06 | VERIFY | receiver→sender | JSON（C-7） |

表外值 = UnknownType。JSON 控制帧公共约定：UTF-8、serde compact 产出（读方必须容忍任意合法 JSON 空白与键序）；未知字段忽略（前向兼容）；`v` 字段必须恰为整数 1，否则 `BadVersion` 协议错并关闭流。

### C-3 HELLO（会话清单）

```json
{"v":1,"session_id":"<不透明串>","chunk_size":8388608,"files":[{"file_id":0,"name":"a.bin","size":123,"blake3":"<64 小写 hex>"}]}
```

- `session_id`：服务端会话 id 的不透明转发（引擎不解释其格式；仅用于镜像缓存目录名与对账日志面，脱敏口径 = 前 8 字符）。
- `chunk_size`：整数，闭区间 [1_048_576, 33_554_432]（1–32 MiB，FR-6.1）；默认 8_388_608。
- `files`：长度 1–9（SRS §4.2 清单上限）；`file_id` = 数组下标（0 起，u8 域）。
- `name`：纯文件名，非空、长度 ≤ 255 UTF-8 字节；禁含 `/`、`\`、`NUL`；禁 Windows 禁用字符 `: < > " | ? *` 与 C0 控制符（0x01-0x1F）；禁尾随 `.` 或空格（Win32 规范化吞除致同名碰撞）；禁 Windows 保留设备名（CON/PRN/AUX/NUL/COM1-9/LPT1-9，取首个 `.` 前主干去尾随点空格后大小写不敏感比对，含带扩展名形态）（接收方写入侧校验，格式违例 = BadManifest 协议错）。接收端引擎追加拒则（SEC-01，非 codec 面）：name 命中会话目录内部件——`recv.db` 及其 `-` 后缀家族（-wal/-shm/-journal）、`f{数字}.part`，ASCII 大小写不敏感——= Protocol 会话错（防转正覆盖位图库与在写分片）。
- `size`：文件字节数，**≥ 1**（size=0 = BadManifest——零字节文件为退化形态本协议不承运）；u64 域，JSON 数 ≤ 2^53-1 接收方须拒超出（JSON 数精度界）。
- `blake3`：整文件 BLAKE3 哈希，64 字符小写 hex（FR-6.7 默认算法）。


### C-4 CHUNK（数据帧）

payload 二进制布局：`[file_id:u8][chunk_index:u32 BE][crc32c:u32 BE][分片字节 …]`，头恰 9 字节；分片字节数 = len − 10。`crc32c` = CRC-32/Castagnoli（iSCSI 多项式），对分片字节计算。**编解码层不校验 crc 正确性仅透传**；校验责任 = 接收端写入前（失败分片不得入位图，等重传）。`chunk_index` 从 0 起按 chunk_size 切；末分片可短；`chunk_index` 上界 = ceil(size/chunk_size) − 1，越界 = 协议错。同一 (file_id, chunk_index) 重复到达 = 幂等去重（FR-6.8），接收端已确认者直接重ack不重写。

### C-5 BITMAP（接收端权威位图）

```json
{"v":1,"file_id":0,"contiguous":3,"chunks":[[0,2882400001],[1,1234567890]]}
```

- 语义：本文件**已写盘确认**的分片集合。`chunks` = 稀疏条目 `[chunk_index, crc32c]`（crc 为该分片写盘值的复算，信息面；发送端信任接收端位图，FR-6.13）。`contiguous` = 从 0 起连续已确认分片数（信息面，SRS「连续偏移」以分片为单位表达）。
- 发送端语义：chunks 列出的 = 跳过；未列出且 < 分片总数的 = 待（重）传。空 `chunks: []` = 全新传。
- 时序：接收端必须在收到 HELLO 后对每个文件各发恰一帧 BITMAP（含空位图）；此后仅在 VERIFY ok=false 后跟随一帧刷新 BITMAP（C-7）。其余时点的 BITMAP：发送端忽略并发 ProtocolNote 事件（非致命）。
- `chunks` 内 chunk_index 重复 = 协议错（codec 可判）；chunk_index 越 u32 域 = codec 协议错；chunk_index ≥ ceil(size/chunk_size)（越分片总数，codec 无上下文判不了）= **会话层**协议错（接收 BITMAP 时按本文件 manifest 校验）。


### C-6 ACK（写穿透回执，批量）

```json
{"v":1,"acks":[[0,12],[0,13]]}
```

- 条目 = `[file_id, chunk_index]`。接收端**必须在分片写盘完成后**才将其计入 ACK（写穿透语义，FR-6.14——该回执即续传凭证）；批量策略 = 每积累 N 条或每 1 s 一帧（接收端实现侧策略，N 建议 16；发送端不依赖批量节奏）。
- 发送端收到 ACK：对应分片从 in-flight 移除、记入已确认位图、持久化 state.json（C-10）、发进度事件。对未知/重复条目：忽略并发 ProtocolNote 事件（容忍重连前在途 ack）。**优先级：越界条目（chunk_index ≥ ceil(size/chunk_size)）= 协议错并关闭会话，先于未知/重复忽略规则判定**。
- ack 条目越 u32 域 = codec 协议错。


### C-7 DONE 与 VERIFY（文件级终局）

```json
{"v":1,"file_id":0}
{"v":1,"file_id":0,"ok":true}
```

- DONE（sender→receiver）：本文件当前已知的全部分片已推送完毕（后续 VERIFY 失败周期内仍可能有重传）。
- VERIFY（receiver→sender）：接收端在收齐某文件全部分片（位图满）且 DONE 已到时，复算整文件 BLAKE3 比对 HELLO，回 VERIFY。`ok=false` 后**必须紧跟**一帧 BITMAP（已剔除校验失败怀疑集合的刷新位图，最小形态 = 清空 chunks），随后进入重传周期。
- 重传周期：发送端按新 BITMAP 重传缺失 → 再 DONE → 再 VERIFY；单文件 VERIFY-fail 周期数上界 = retry_max（默认 8），超限 = VerifyFailed 会话错。
- 会话完成判定：全部文件 DONE 已发 + 全部分片 ACK 已收 + 全部文件 VERIFY ok=true。


### C-8 会话阶段序与窗口语义

阶段序：`HELLO →（每文件）BITMAP → 分片推送/ACK 交织 →（每文件）DONE → VERIFY`；BITMAP 等待超时 `BITMAP_WAIT_TIMEOUT = 15 s`（收不齐 = 会话错 Timeout）；DONE+全 ACK 后 VERIFY 等待超时 `VERIFY_WAIT_TIMEOUT = 15 s`（**收到任何合法帧即重置计时**——接收端复算整文件 BLAKE3 期间以空 ACK 帧保活（C-6 空批量合法），大文件复算不触假超时）。**VERIFY ok=false 后等刷新 BITMAP 复用 BITMAP_WAIT_TIMEOUT**（15 s，超时 = Timeout 会话错）。

窗口：每文件 in-flight（已发未 ACK）分片数 ≤ `window`（默认 4，FR-6.5「默认每文件 4 并发」的确定性语义 = 4 个分片同时在途；单字节流上为流水线深度，非并行流）。发送循环：待传队列非空且 in-flight < window 即取队首发送；窗口满即等 ACK/超时事件。多文件间窗口独立，发送顺序 = 先低 file_id 优先、同文件按 chunk_index 升序（公平性非目标，确定性是目标）。

分片 ACK 超时：单分片自发完起 `ack_timeout`（默认 10 s）未确认 → 退避重传：第 n 次重试前等待 `delay_n = min(2^(n-1), 30)` 秒（n 从 1 起，序列 = 1/2/4/8/16/30/30/30），重试 ≤ retry_max（默认 8）次，超限 = RetriesExhausted{file_id, chunk_index} 会话错。重试计数按 (file_id, chunk_index) 独立；分片被 ACK 即清零。VERIFY 周期不改变分片级计数。

### C-9 镜像缓存（FR-6.17/C12）

目录布局：`<cache_root>/<session_id_san>/f<file_id>/<chunk_index 八位十进制零填充>.bin` + `<cache_root>/<session_id_san>/state.json`。`session_id_san` = session_id 剔除 `[A-Za-z0-9_-]` 外字符（防路径穿越）。

- 写入时机：分片**首次从源文件读出时**（即首次发送前）写入镜像；镜像写失败 = CacheIo 会话错（C12：不自动降级为无缓存续传）。
- 重传取源：发送侧维护源文件快照（size + mtime，建清单时落 state.json）；每次重读源文件前比对，**不一致即弃源读缓存**；缓存亦无该分片（= 该分片从未发送且源已变）= SourceLost{file_id, chunk_index} 会话错（暂停语义：调用方可恢复源文件后同 session_id 重跑）。
- 终态清理：会话进入任一终态（completed/failed/abandoned；rejected/expired 为服务端态经调用方传入）→ 删除 `f*` 镜像目录，**保留 state.json**（位图元数据，FR-6.17 原文）。**例外三变体**：SourceLost / CacheLowSpace / StateCorrupt 错误路径**不清理**（镜像与 state 全留，供恢复源文件/扩容/修态后同 session_id 续跑）；abandoned（调用方 drop future）同样不清理。
- 空间守门：会话准备期（build 清单后、首发前）查 cache_root 可用空间 < 需求字节 → CacheLowSpace{need, avail} 会话错（暂停新会话 + 提示由壳层呈现；引擎只报错不降级）。**需求字节 = 清单总字节 − 已镜像字节**（断点恢复时已镜像分片占用空间不得双重计数——CacheLowSpace 恰是不清理例外，双计会越恢复越死锁）。实现 = fs2 `available_space`（跨平台实证面，R-6）。


### C-10 state.json（发送端会话态）

```json
{"v":1,"session_id":"...","chunk_size":8388608,"files":[{"file_id":0,"name":"a.bin","size":123,"blake3":"...","source_size":123,"source_mtime_ms":1727000000000,"acked":[0,1],"done":false}],"created_at":"2026-09-26T12:00:00Z","updated_at":"..."}
```

- 写入：每次 ACK 处理后 + 每次状态变迁后，原子写（`state.json.tmp` 写闭后 rename 覆盖）；rename 在同目录保证原子性（Windows/NTFS 与 Linux 同语义面）。
- 恢复：run_send 启动时 state.json 存在 → 载入并与本次 manifest 逐字段比对（session_id/chunk_size/files 三元组），不一致 = StateCorrupt 会话错（调用方决定清缓存重开或放弃）；一致 → acked 集合用于进度预填与 ResumedFromState 事件计数（skipped_chunks = |acked ∩ BITMAP|）。**跳过集唯一权威 = 对端 BITMAP**（FR-6.3/FR-6.13 的操作化）：待传队列 = 全分片 − 对端 BITMAP.chunks——acked 中有而对端 BITMAP 无（对端丢盘）的分片照常重传（对端幂等去重兜底，FR-6.8），健康态下 acked ⊆ BITMAP 两公式等价零代价。
- state.json 损坏（JSON 解析失败/v≠1）= StateCorrupt 会话错，禁静默丢弃。
- 时间戳：RFC 3339 UTC 秒级。


### C-11 错误分类（SendError 变体集）

`Io(std::io::Error)` / `Protocol(&'static str)`（帧层/JSON 层协议违例，含 FrameTooLarge/UnknownType/BadVersion/BadManifest/越界——带静态描述串）/ `Timeout(&'static str)`（bitmap/verify 等待）/ `RetriesExhausted{file_id,chunk_index}` / `VerifyFailed{file_id}` / `SourceLost{file_id,chunk_index}` / `CacheLowSpace{need,avail}` / `CacheIo(std::io::Error)` / `StateCorrupt(&'static str)`。全部会话错 = run_send 返回 Err 且流被关闭/放弃；引擎不重连（重连 = 调用方以同 session_id 重新 run_send，镜像 transport-relay reattach 分层）。

### C-12 事件面（SendEvent 变体集）

`SessionStarted{files,total_bytes}` / `ChunkConfirmed{file_id,chunk_index,acked_in_file,total_in_file}` / `FileDone{file_id}` / `Retrying{file_id,chunk_index,attempt,delay_ms}` / `ResumedFromState{skipped_chunks}` / `ServedFromCache{file_id,chunk_index}` / `ProtocolNote(&'static str)` / `TerminalCleaned{kept_state:bool}`。引擎零日志（GC4）；事件面 = sink 直调（同步 `on_event`），通知语义——**sink 实现必须非阻塞**（阻塞即拖慢发送环，属调用方实现责任）；`SendReport.events_dropped` 为保留字段恒 0（直调不丢事件）。

### C-13 边界与非目标

引擎不建路（ticket/打洞/candidates = 既有 transport crate 与壳层职责）；不做 REST/WS 信令（U-C-01/U-C-03 面）；不实现接收端（aerofold-recv 程序）；不做 QUIC 多流并行（挂起项 R-7）；不做服务端变更（协议对服务端透明——relay 视之为不透明字节流，计量口径不变）。异步帧读写助手（frame_io）本版驻 aerofold-send；recv 程序收编时提取共用（挂起项登记，禁现在过度设计）。**cache_root 生命周期治理（容量上限/LRU/过期清扫）非本协议面**——abandoned 与例外路径的镜像残留由壳层治理（挂起项 = U-C-03，TODO 已登记）。

### C-14 向量名单（wire/vectors/transfer-*.json，5 件 40 向量）

| 文件 | 向量数 | 覆盖 |
|---|---|---|
| transfer-hello.json | 17 | accept×6（1 文件最小/9 文件上限/32MiB chunk_size/CJK 名/前导点/COM10 边界）+ reject×11（v=2 / 10 文件 / name 含 `/` / 空名 / 盘符冒号 / 禁用字符 * / 控制符 / 保留名裸 / 保留名带扩展 / 尾随点 / 尾随空格） |
| transfer-bitmap.json | 6 | accept×3（空 chunks/稀疏+contiguous/单条目零值 crc）+ reject×3（v=2 / chunk_index 重复 / 越界） |
| transfer-chunk.json | 6 | accept×3（1 字节 payload/8MiB 声明长头字段 round-trip/末分片短包）+ reject×3（头截断 8B/len=0/len 超上界+1） |
| transfer-ack.json | 5 | accept×3（空批量/16 条批量/单条）+ reject×2（v=2 / 条目越界） |
| transfer-verify-done.json | 6 | accept×4（DONE 正常/VERIFY ok=true/VERIFY ok=false/键序乱序容忍）+ reject×2（v=2 / ok 缺字段） |

向量 JSON 统一信封：hex 类（chunk）= `[{"name":"...","hex":"<帧字节小写hex>","expect":"accept|reject","note":"..."}]`（hex 帧内含 type 字节，无需另标）；**payload_json 类（JSON 控制帧）= `{"name","frame_type":<1|2|4|5|6>,"payload_json","expect","note"}`——frame_type 为解码路由键（同一 payload 在 DONE/VERIFY 下判定不同，E6 即两用例）**。crc/blake3 字段在 accept 向量中用格式合法占位值（全零 hex / 任意 u32），编解码层不验真值（C-4）。
