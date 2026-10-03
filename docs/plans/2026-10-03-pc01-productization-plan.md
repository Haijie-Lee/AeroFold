# PC-01 产品化杂批主体 — plan（2026-10-03）

> campaign 程序 prod-checkup 单元 PC-01；caliber ML 级；引擎路由 = coding-forge（代码主导+git）。
> 承 sec-ui-hardening 冻结 sketch M3-01 主体（abandoned/UI-22 耦合件拆波 2 不做）。
> 阶段 1 双轨裁定记录见 `.caliber/exec/2026-10-03-pc01-productization/progress.md`。

## 对齐快照

### 目标重推

四件独立收编，同批执行：①resume-state `file_id` 从纯转发收紧为查表校验归属（TODO 行 5）；②发送镜像缓存 cache_root 生命周期治理：容量上限/LRU/过期清扫（TODO 行 20，C-13）；③控制帧优先通道——DONE 不再 FIFO 排 bulk 帧后（TODO 行 36，KI-021 根治修法③）；④mock_http 应答器三份收敛一份（TODO 行 32 扩面：双副本实为三份）。

### 道层条款

- 价值排序：协议正确性（件 ③ 排序不变量）> 数据安全（件 ② 不误删可用资产）> 契约收紧（件 ①）> 工程卫生（件 ④）。
- 不可妥协项：recv 侧 `.part` 不进任何驱逐面（FR-5.9 续传资产）；CLOSE 排干保序不回归（2026-10-01 修复，conn.rs poll_shutdown 注释）；404 不泄露 file_id 存在性（tus.go 判例）；G3/G4 sid 脱敏纪律。
- 失败的形状：Done 跳队越过同文件未确认分片致 recv 提前终局；LRU 驱逐活会话致在途传输 CacheIo；resume-state 误拒合法续传（查表 SQL 错）；testutil 提取改变既有测试行为。

### 开放决策点+方案选定记录（2026-10-03 阶段 1 双轨，已裁定）

1. 件①：handler 层复用 `files.Service.ByIDForParty` + `row.SessionID == rec.ID`（挑战者轨采纳，双轨一致；store 层新方法被否——多方法面丢判例）。
2. 件②：驱逐键=会话目录粒度、排序键=state.json mtime、候选=TTL 外（7d）、触发=启动扫+空间压力事件驱动；无后台周期任务。recv `.part` 显式排除（挑战者轨采纳）。
3. 件③：优先化上移至引擎/帧边界——`run_send` 增可选 ctrl 写面（泛型参数，非 trait 扩展；比挑战者的 trait 方案更小：run_send 本就泛型、relay 腿传具体类型，零 `TransportConn` 面）；`RelayConn::control_writer() -> Option<ControlWriter>` 双管道；路由规则=仅 Chunk 走 bulk，Hello/Done 走 ctrl；CLOSE 保持既有 Ctrl 枚举路径不进优先面。
4. 件④：三份收敛至 `aerofold_ui_lib::testutil`（无条件 pub，先例=transport-quic::testutil）；`spawn_ok()`（吞并 tests 两份）+ `spawn_server(responses)`（吞并 commands.rs 份）；`Recorded` 取超集含 `head`。

### 挂起项（带触发器）

- abandoned 清理+part 残留 UI 数据源（TODO 行 38+UI-22）：波 2 UC-03 物理验收清账后。
- 服务端整形队列对控制帧的残余延迟：E2E 密文下不可优先级化（本 plan 收益边界，见风险 R1）；重访触发=若中继改为可信代理形态。

### 前提清单

- 引擎不变量「Done(file N) 发出前提 = file N 全部分片已确认」（session.rs maybe_complete_file C-7/C-8 判定，:737-763 现行）——件③跳队安全性的唯一前提，本 plan 成文+测试锚。
- state.json 每 ACK/VERIFY/Bitmap/DONE 写穿（session.rs:661/679/732/762 现行）→ mtime 活性键安全（ACK 节奏 ≤ack_timeout 90s ≪ TTL 7d，量级差 4 个数量级）。
- `files.Service.ByIDForParty` 语义=「deviceID 为 file 所属 session 当事方」可见（service.go:149-163 现行），不含「file 属于指定 session」——故须叠加 `row.SessionID == rec.ID` 比较。
- 生产装配 `sessionDeps.Files` 恒非 nil（router.go §9 挂载表 + U-M1-04 R-C2）；nil 容忍仅测试面。
- 本地验证环境：F: 盘余量 51G（2026-10-03 实测）；server compose PG 在 127.0.0.1:5432（compose.yaml:59）。

## Global Constraints

- Go：sentinel error + `errors.Is`；表驱动测试+用例具名；`go vet`/`gofmt`/`go test -race` 全绿；契约变更走 contract-v1.md REVISION 行（当前 v1.6→v1.7）。
- Rust：workspace 钉版（`workspace = true`）；类型化错误（CacheIo 语义面分离——cache 系错误禁落 Io 变体）；`cargo fmt --check --all` + `cargo clippy --workspace --all-targets -- -D warnings` + `cargo test --workspace` 全绿。
- 数据面铁律：crates/aerofold-transport-relay 触碰经本单元 charter 显式授权（program yaml title）。
- 判绿纪律（learnings 2026-09-28 proof-batch 教训五）：cargo 过滤器零命中=FAIL；判绿须数绿名单行；go integration SKIP≠证据（本地无 DB 跳过时须起 compose 重跑）。
- 学习档案消费（learnings INDEX 命中五条已读）：u-r-02（mock 提取）、proof-batch（控制帧 FIFO 面+零命中假绿）、u-m2-08（计划文本缺陷+biased-select 收尾陷阱）、ui-real-core（SKIP 期望谓词推演+闸链逐层+助手名实读）、relay-integration-false-greens（交付面依赖库行为须真栈测试）。
- 验收闸链逐层本地全跑后才算收尾（fmt→clippy→test 不停在修好的那层）。

## Review Focus

1. **Done 跳队不得越过同文件未确认分片**——锚：T2b 引擎级路由测试（Chunk 落 bulk 记录器、Done 落 ctrl 记录器）+ session.rs C-7/C-8 不变量成文注释。
2. **CLOSE 排干保序不回归**——锚：T2a 仅新增 cframe 臂，Ctrl::Close 臂与 poll_shutdown 零改动；既有 tests.rs 全绿即证（close 超车回归用例族现存）。
3. **LRU 驱逐不得触 recv .part 且不得驱逐 TTL 内目录**——锚：T3 单测显式两断言（recv_root 路径不出现于 cache_gov 任何调用；TTL 内目录驱逐数=0）。
4. **404 不泄露 file_id 存在性**——锚：T1 负例①②（他人 session/不存在）响应体同构（code+message 逐字同）。
5. **验收断言不得写「全链消除控制帧延迟」**——锚：本 plan 风险 R1 收益边界行；T2 测试断言只覆盖本地排队分量。

## 契约矩阵

| 契约 | 定义 | 消费 |
|---|---|---|
| Go handler 块（件①） | `resumeStateHandler` 内、receiver 角色判定后、bitmap 上限前插入：`if d.Files != nil { row, err := d.Files.ByIDForParty(r.Context(), req.FileID, deviceID); if errors.Is(err, files.ErrNotFound) \|\| (err == nil && row.SessionID != rec.ID) { d.recordReceiverFailure(r, deviceID, now); writeError(w, r, http.StatusNotFound, "SESSION_NOT_FOUND", "session or file not found", nil); return }; if err != nil { writeError(w, r, http.StatusInternalServerError, "INTERNAL_ERROR", "internal error", nil); return } }`；前置空串检查 `if req.FileID == ""` → 400 `VALIDATION_FAILED` `"file_id validation failed"` + `details.fields=["file_id"]` + recordReceiverFailure（位置：decodeJSON 后、查表前） | T1 定义；T1 集成测试消费 |
| `ControlWriter`（件③ relay） | `pub struct ControlWriter { tx: pipe::PipeTx<Vec<u8>> }`（字段私有；由 conn 内管道克隆构造——PipeTx 内含 Arc 天然共享）；`impl AsyncWrite for ControlWriter`：poll_write→`tx.poll_send(buf.to_vec(), cx)`（Accepted→Ok(buf.len())，Full→Pending，Closed→Err(BrokenPipe "relay control writer closed")）；poll_flush→Ready(Ok(()))；poll_shutdown→关管道入队口（`tx.close()`）后 Ready(Ok(()))。`impl RelayConn { pub fn control_writer(&self) -> Option<ControlWriter> }`——`ctrl_frame_tx: Option<PipeTx<Vec<u8>>>` 为 None（测试/降级装配）时返回 None | T2a 定义；T2b 壳接线消费 |
| ctrl 帧管道（件③ relay） | conn 装配处新增 `let (cframe_tx, cframe_rx) = pipe::pipe::<Vec<u8>>(16);`（容量 16：终局控制帧每会话个位数，16 > 并发文件级 Done/Bitmap 突发；PIPE_CAP=128 先例同族）；writer_task 签名增 `cframe_rx: PipeRx<Vec<u8>>`，select! biased 臂序：abort → ctrl(Close) → `cframe_rx.recv()`（Some(chunk)→`send_chunk(...)` 同 bulk 臂体）→ write_rx → flush_tick | T2a 定义+测试 |
| `run_send` 签名（件③ engine） | `pub async fn run_send<S, C>(stream: S, ctrl_stream: Option<C>, session_id: &str, manifest: Vec<FileEntry>, cache: MirrorCache, prior: Option<SessionState>, config: SendConfig, sink: impl EventSink + 'static) -> Result<SendReport, SendError> where S: AsyncRead + AsyncWrite + Unpin, C: AsyncWrite + Unpin`（新第二参数；**SendSession 结构体零改动**——不引入类型参数，ctrl 由 `execute()` 作局部变量持有，经方法参数 `ctrl: &mut Option<C>` 下传 send_hello/maybe_complete_file） | T2b 定义；send_engine.rs relay 腿与 strict_direct.rs 腿消费（前者传 `conn.control_writer()`——**Option 直接传**，None 时引擎兜底 bulk=FIFO 现行为、禁 unwrap；后者传 `None`） |
| 路由助手（件③ engine） | `fn ctrl_dst<'a, W: AsyncWrite + Unpin, C: AsyncWrite + Unpin>(w: &'a mut W, c: &'a mut Option<C>) -> &'a mut (dyn AsyncWrite + Unpin)`——`match c.as_mut() { Some(x) => x as &mut (dyn AsyncWrite + Unpin), None => w as &mut (dyn AsyncWrite + Unpin) }`；send_hello 与 maybe_complete_file 的 write_frame 目标改 `ctrl_dst(w, ctrl)`；push_chunk/retransmit 目标不变（bulk）。**编译依据（已核）**：tokio 有 `impl<W: AsyncWrite + Unpin + ?Sized> AsyncWrite for &mut W` 且 `&mut T: Unpin`（T: Unpin 时自动）⇒ `&mut (dyn AsyncWrite + Unpin)` 满足 write_frame 的 `W: AsyncWrite + Unpin` 约束，零签名改动 | T2b 定义+路由测试 |
| cache_gov 模块（件②） | `crates/aerofold-send/src/cache_gov.rs`：`pub const MIRROR_TTL: Duration = Duration::from_secs(7 * 24 * 3600);`（策略常量：对齐 SRS :294 离线 7 天同族——recv abandoned 约定；镜像同为断线资产语义）；`pub const MIRROR_CAP_BYTES: u64 = 4 * 1024 * 1024 * 1024;`（策略常量：单会话在途上界 32 文件×4×8MiB≈1GiB + 4× 多会话残留余量；SEC-05 breaker 出厂值先例形态）；`pub struct SweepReport { pub ttl_removed_data_dirs: usize, pub evicted_sessions: usize, pub bytes_freed: u64 }`；`pub fn sweep_ttl(root: &Path, ttl: Duration, now: SystemTime) -> Result<SweepReport, SendError>`（候选=root 下 `state.json` mtime < now-ttl 的会话目录；动作=删 `f*` 子目录保 state.json——对齐 cleanup_terminal 语义）；`pub fn enforce_cap(root: &Path, cap: u64, ttl: Duration, now: SystemTime) -> Result<SweepReport, SendError>`（mirrored bytes 总和>cap 时按 mtime 升序整目录驱逐 TTL 外候选至达标；整目录=连 state.json——被驱者失去续传能力，LRU 驱逐语义）；`pub fn evict_for_space(root: &Path, self_san: &str, need: u64, ttl: Duration, now: SystemTime) -> Result<usize, SendError>`（候选=≠self_san ∧ TTL 外，**(state.json mtime, 目录名字典序) 双键升序**稳定 tie-break，逐个整目录删除并复测 `fs2::available_space(root)≥need`（fs2=既有依赖，cache.rs:48 在用），返回驱逐数；**空间最终判定不在本函数**：零候选或驱逐后仍不足一律 Ok(驱逐数)，CacheLowSpace 由引擎 run_send C-9 核减守门 ensure_space（既有，本批零改动）照常触发=C12「暂停并提示不降级」语义原样保留；壳吞错的仅 evict 自身执行错误） | T3 定义+单测；send_engine/lib.rs 壳接线消费 |
| 壳接线（件②） | send_engine.rs `assemble_transfer`：`build_manifest` 后、`MirrorCache::new` 前插 `cache_gov::evict_for_space(cache_root, &sanitize_session_id(session_id), manifest.iter().map(|e| e.size).sum::<u64>() + 64 * 1024 * 1024, cache_gov::MIRROR_TTL, SystemTime::now())`（manifest 总字节=Σ `FileEntry.size`（manifest.rs:24-31）+64MiB 余量；evict 自身执行错误 `eprintln!` 一行吞掉不阻断——壳内无 tracing 门面先例，治理是尽力而为面；空间不足路径不经此，归引擎 ensure_space=C12 语义）；lib.rs `.setup(|app| {...})` 尾部增 `std::thread::spawn`（`root = crate::send_engine::default_cache_root(app)`——既有 pub fn，send_engine.rs:582；`eprintln!("mirror cache sweep failed: {e:?}")` 兜底）后台清扫线程（契约矩阵逐字块见 cache_gov 行） | T3 接线+编译级验证 |
| testutil 模块（件④） | `client/src-tauri/src/testutil.rs`：`pub struct Recorded { pub path: String, pub body: String, pub head: String }`；`pub type Log = Arc<Mutex<Vec<Recorded>>>;`；`pub async fn spawn_ok() -> (String, Log)`（循环 accept，每连接 read_request 后回 `HTTP/1.1 200 OK ... Connection: close ... {}`——响应字节串逐字=现 tests 版 ：54 的 b"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{}"）；`pub async fn spawn_server(responses: Vec<(u16, String)>) -> (String, Log)`（按序耗尽即停收+accept 即计数占位 `<connect>`——逐字=现 commands.rs 版 serve 语义）；私有 `async fn read_request(&mut TcpStream) -> Option<Recorded>`（=commands.rs 版含 head）与 `async fn write_response(&mut TcpStream, u16, &str)`；lib.rs 增 `pub mod testutil;` | T4 定义；三消费面改造 |
| 三消费面（件④） | strict_direct_loop.rs/answer_interop.rs：删 `mod mock_http {...}`（80 行/份），`use aerofold_ui_lib::testutil::{spawn_ok, Recorded, Log};`，`mock_http::spawn()` 调用点改 `testutil::spawn_ok()`（Recorded 消费点 path/body 字段名不变零涟漪）；commands.rs：删 `#[cfg(test)] pub(crate) mod test_http {...}`，各测试 `use crate::testutil::{spawn_server, ...}`（`test_http::spawn_server` → `testutil::spawn_server`，Recorded 三字段含 head 不变） | T4 |

## 任务块

### T1 件① resume-state file_id 查表收紧（Go）

画像: 性质=修bug; 难度=集成; 领域词=[Go httpapi, files 表, pgx, 契约负例, integration]

步骤：
1. RED：`server/internal/httpapi/sessions_integration_test.go` 追加 `TestResumeStateFileIDNotInSession`（`//go:build integration` 同文件；harness 复用 `newSessFixture(t)`（:69）+ `fx.register(name)`（:176，注册+换 token+cleanup 全链）），表驱动三负例+边界：
   - ① 他人 session 的 file_id：建 session s1（sender A/receiver B）+ session s2（sender C/receiver B 同 receiver），s2 下 POST files 落 file f2；B 对 s1 的 resume-state 带 f2 → 期望 404，code=`SESSION_NOT_FOUND`，message=`session or file not found`。
   - ② 不存在的 file_id（`"00000000-0000-0000-0000-000000000000"`）→ 期望同①（响应体逐字同构断言）。
   - ③ 空串 file_id → 期望 400，code=`VALIDATION_FAILED`，details.fields==["file_id"]。
   - ④ 自有 file_id（B 对 s2 报 f2）→ 200 `{}`（防误拒回归锚）。
   期望推演按谓词（learnings 教训 1）：①②同为「查无可见行」合流 404；④ ByIDForParty(B,f2) 命中且 SessionID==s2 → 放行。
2. 跑 RED：`cd server && docker compose -f compose.yaml up -d postgres redis`（compose 文件=server/compose.yaml，PG 127.0.0.1:5432 见 :59）后 `DATABASE_URL='postgres://aerofold:aerofold_dev@127.0.0.1:5432/aerofold?sslmode=disable' REDIS_ADDR='127.0.0.1:6379' go test -tags=integration ./internal/httpapi/ -run TestResumeStateFileIDNotInSession -v`——①②④红（现码纯转发全 200）、③红（无校验）。判绿数 `--- PASS` 行（SKIP≠证据，learnings 纪律）。
3. GREEN：sessions.go `resumeStateHandler` 按契约矩阵插入空串检查与查表块（锚：`decodeJSON` 调用后插空串检查；`rec.ReceiverDeviceID != deviceID` 404 块后、`MaxResumeBitmapRanges` 检查前插查表块）；import 增 `server/internal/files`（若未引）。**作用域注**：`now := time.Now().UTC()` 在 handler 函数首已绑定（decodeJSON 前），两插入点均可见，直接引用。
4. 复跑①-④全绿 + 既有 resume-state 用例（`-run 'TestResumeState|TestResume'`）全绿。
5. 契约：docs/api/contract-v1.md :146 resume-state 行尾补注「`file_id` 须属该会话且 deviceID 为当事方（M2 收紧，PC-01）：不存在/跨会话→404 `SESSION_NOT_FOUND`；空串→400」+ 变更日志节追加 `> 2026-10-03 PC-01（REVISION/MINOR）：§3.1 resume-state file_id 查表收紧（M1 纯转发→归属校验，404/400 负例三入契）。版本 v1.6→v1.7。`（日志行位置=既有最后一行 REVISION 之后）。
6. 闸链：`gofmt -l .` 空 + `go vet ./...` + `go build ./...` + `go test -race ./...`（单测面）全过。

Interfaces：Consumes=`files.Service.ByIDForParty`（既有）；Produces=契约矩阵 Go handler 块、TestResumeStateFileIDNotInSession、contract-v1.md v1.7。

验证期望：步骤 4 输出 `--- PASS: TestResumeStateFileIDNotInSession`（4 子用例全 PASS 行）+ 既有 resume 用例 PASS 行数不减；步骤 6 gofmt 零输出、vet/build 零输出、`ok` 行覆盖 `./internal/httpapi` 等 22 包（与 main 基线一致——执行时以 main 基线实跑计数为准）。

commit：`fix(server): resume-state file_id 查表收紧——ByIDForParty+会话归属校验，404 合流不泄露存在性+空串 400，负例三入契（v1.7）`

### T2 件③ 控制帧优先通道（Rust，2 commits）

画像: 性质=新增; 难度=集成; 领域词=[tokio select biased, AsyncWrite, relay 管道, 控制帧优先级, Rust 跨 crate]

**T2a relay 双管道（crates/aerofold-transport-relay）**

步骤：
1. RED：tests.rs 追加 `control_frame_jumps_bulk_backlog`——装配克隆对象=`credit_overflow_local_reject_before_send`（tests.rs:323，信用操控判例：fake_relay script 授予量针脚+RelayConn 全链）；确定性设计锚=信用闸停发（fake_relay `grants_first` 针脚，fake_relay.rs:76/86/188）：`grants_first: vec![恰一帧信用]`（=1×MAX_NOISE_SEGMENT 分段量级，常量在 conn.rs send_chunk 注释域）→ writer 发出 1 帧 bulk 后停等信用；host 侧 `poll_write` 连写 144 帧小 payload（PIPE_CAP=128 满 → Pending 即填满信号）；随后 `control_writer().unwrap()` 写含特征 payload（b"CTRL-DONE-PROBE"）一帧（cframe cap 16 受纳）；再经 fake_relay 运行中授予面（fake_relay.rs:237 grants 针脚）放大额信用 → writer 恢复，biased select 先排 cframe。guest 侧断言（解密面=guest RelayConn `poll_read` 传输态解密既有面，tests.rs 各用例同款）：**特征帧出现在解密消息序第 2 位**（第 1 位=信用已付的那帧 bulk；跳过其时排队中的 ≥126 帧 bulk）——确定性个位数值断言，无调度彩票。
2. GREEN：conn.rs 按契约矩阵：新增 `cframe` 管道与 `ControlWriter`；`RelayConn` 增 `ctrl_frame_tx: Option<PipeTx<Vec<u8>>>`（生产装配=Some，`Params` 不动）；`control_writer()` 方法；writer_task 增 cframe_rx 参数与 select 臂（臂体=Some(chunk)→send_chunk 与 bulk 臂同体；None→`continue` 忽略——ctrl 面关闭不终结连接，与 write_rx None→break 语义差异须注释：ctrl 面 Option 语义）。
3. 复跑：`cargo test -p aerofold-transport-relay` 全绿（既有 close 超车/排干用例族零回归=Review Focus 2 锚）。
4. 不变量成文：writer_task cframe 臂上方注释块——「跳队安全性前提：引擎侧 Done(file N) 仅在 file N 全部分片已确认（aerofold-send maybe_complete_file C-7/C-8）后发出，故其后排队的 bulk 必属其他文件；recv 侧 per-file 终局处理互不依赖（session.rs 方向/时序外帧注记）。若未来引擎放宽此不变量，本优先通道必须同步收紧。」

commit：`feat(relay): 控制帧优先通道——cframe 管道(cap16)+ControlWriter+writer biased 臂（KI-021 根治修法③；CLOSE 排干保序零触碰；跳队安全前提=C-7/C-8 不变量成文）`

**T2b engine 路由+壳接线（crates/aerofold-send + client/src-tauri）**

步骤：
1. RED：session.rs tests 追加 `done_routes_to_ctrl_writer`——组合方式（判例=tokio::io::duplex(64*1024) 模式，session.rs:1042 起）：`stream` = duplex 一半（满足 S: AsyncRead+AsyncWrite），`ctrl` = `Vec<u8>` recorder（新写 ~15 行 TestWriter：`Arc<Mutex<Vec<u8>>>` 包 AsyncWrite，append 语义）；对端=duplex 另一半的 mock peer（立即回 ACK+VERIFY——:1042 起既有 mock peer 判例）。run_send(stream, Some(ctrl_rec.clone()), ...) 跑 1 文件×1 分片最小会话；断言：ctrl_rec 内含 Hello 与 Done 帧（FrameType 解码）、**不含** Chunk 帧；对端 duplex 半读得 Chunk 帧。**RED 形态=编译失败**（run_send 尚无第二参数）——对齐签名后红转绿（Rust TDD 判例：签名级 RED）。
2. GREEN：session.rs 按契约矩阵：run_send 增 `ctrl_stream` 参数（泛型 C）；SendSession/execute 持有；`ctrl_dst` 助手；send_hello/maybe_complete_file 写面改 ctrl_dst；push_chunk/retransmit 不动。既有全部 run_send 调用点（session.rs tests 内 mock、send_engine.rs relay 腿、strict_direct.rs QUIC 腿）补第二参数：测试与 strict 腿传 `None`，relay 腿传 `conn.control_writer()`（Option 直接传，None 时引擎兜底 bulk=FIFO 现行为）。
3. 编译级+行为：`cargo test --workspace`（仓根，aerofold-send 全绿）+ `cargo test --manifest-path client/src-tauri/Cargo.toml`（独立 workspace——[workspace] 于 :1，strict_direct_loop/answer_interop/live_smoke 三集成测试在其内）。
4. 收益边界成文：send_engine.rs relay 腿接线处注释——「优先通道消除本地 pipe 排队分量（PIPE_CAP×帧）；服务端整形队列对密文的延迟不可优先级化（E2E），残余由 product_send_config ack_timeout=90s 吸收（KI-021 修法①）」。

commit：`feat(send): run_send 可选 ctrl 写面——Hello/Done 走控制帧通道，Chunk 留 bulk；relay 腿接 control_writer、strict 腿 None（FIFO 兜底）`

验证期望（T2 全）：`cargo test -p aerofold-transport-relay` 绿名单含 `control_frame_jumps_bulk_backlog ... ok`；`cargo test -p aerofold-send` 绿名单含 `done_routes_to_ctrl_writer ... ok`；workspace 总数不低于 main 基线（执行时实跑记录）；clippy `-D warnings` 零输出。

### T3 件② cache_root 生命周期治理（Rust+壳）

画像: 性质=新增; 难度=集成; 领域词=[Rust fs, LRU TTL 驱逐, fs2 磁盘, tokio spawn, 镜像缓存]

步骤：
1. RED：cache_gov.rs 单测（同文件 `#[cfg(test)]`，temp_root 判例=cache.rs :153）五用例——**mtime 机制=now 参数注入伪造**（函数签名自带 `now: SystemTime`，测试传 `now = 真实文件 mtime + 9d` 类伪造时钟；**禁改文件 mtime**——std 无 set-mtime，加 filetime 依赖=违反零新依赖纪律；TTL 边界全靠 now 平移构造）：
   - `ttl_sweep_removes_old_keeps_fresh`：三会话目录（真实 mtime 全新；now 传 mtime_max+8d 等平移值使三者相对龄=8d/6d/1d——由 now 与各目录 mtime 差值构造，测试内先读真实 mtime 再算传参）→ sweep_ttl 后：8d 目录 f* 删 state.json 留（目录存在断言）、6d/1d 目录零触碰。
   - `cap_eviction_lru_order`：cap=100B，两会话各 f0/ 下 80B .bin（mtime 同毫秒也稳定——双键 tie-break 目录名字典序；旧目录名取字典序在前者验证排序；绝对 mtime 取全新真实值，均 TTL 外由 now 平移保证）→ enforce_cap 驱逐排序第一者整目录（含 state.json），另一留；evicted_sessions==1。**cap 计数口径=Σ f*/*.bin（与 mirrored_bytes 同口径，cache.rs:59）**，不含 state.json。
   - `space_eviction_excludes_self_and_ttl_fresh`：self 目录 80B fresh（now 平移后 <TTL）、他目录 80B 8d 旧；evict_for_space(need=fs2::available_space(root)+40B) → 驱逐他目录 1 个、self 零触碰；全 fresh 时返回 Ok(0)。
   - `missing_state_json_dir_ignored`：无 state.json 的垃圾目录不被任何路径触碰（防误删非引擎目录）。
   - `recv_part_tree_never_touched`：函数面静态断言——cache_gov 全模块无任何 recv/.part 路径常量（grep 断言写进测试注释+人工核对；函数入参仅 root，无 recv 面可达——断言 `evict_for_space`/`sweep_ttl` 签名不含第二根参数）。
2. GREEN：cache_gov.rs 按契约矩阵实现（错误类型=SendError::CacheIo 家族；mtime 取 `fs::metadata(path)?.modified()`）。
3. 壳接线：send_engine.rs assemble_transfer 插 evict_for_space（warn 吞错）；lib.rs setup 尾部后台线程 sweep+enforce_cap（契约矩阵逐字）；cache.rs 提取 `sanitize_session_id` 为 pub(crate)（MirrorCache::new 改调用，行为零变——既有 sanitize 两测试零改动过）。
4. 闸链：`cargo test -p aerofold-send` + `cargo test --manifest-path client/src-tauri/Cargo.toml` + fmt/clippy 全闸（fmt/clippy 双 workspace 各跑一次：仓根 `cargo fmt --check --all`+`cargo clippy --workspace --all-targets -- -D warnings`；src-tauri `cargo fmt --check --manifest-path client/src-tauri/Cargo.toml`+同 clippy 面——闸链逐层纪律）。

commit：`feat(send): 镜像缓存生命周期治理——TTL 7d 扫描+4GiB 容量 LRU+空间压力驱逐（TTL 外候选+排除自身；recv .part 零触及；C12 暂停不降级语义保留）` + `feat(shell): 启动后台清扫+发送前空间治理接线`

验证期望：五用例绿名单行；`sanitize_strips_disallowed_chars`/`sanitize_to_empty_is_rejected`（cache.rs 既有）仍绿（重构零行为变的锚）；assemble_transfer 既有测试绿。

### T4 件④ mock_http 三份收敛（Rust 测试基建）

画像: 性质=重构; 难度=机械; 领域词=[Rust 集成测试, tokio TcpListener, HTTP/1.1 mock, 模块提取]

步骤：
1. 新建 `client/src-tauri/src/testutil.rs` 按契约矩阵（read_request/write_response 逐字自 commands.rs :1907-1955 拷贝；spawn_ok=**以 strict_direct_loop.rs 为准**（:20-99；answer_interop.rs:28-99 同构仅头注两行异，diff 已实证）的循环 accept 形+200 `{}` 响应——响应字节串逐字=b"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{}"）；spawn_server=commands.rs 版 :1879-1905 逐字；`Recorded` 三字段含 head；lib.rs 声明 `pub mod testutil;`。
2. 三消费面改造（契约矩阵「三消费面」节）；两集成测试的 `mock_http::spawn()` → `testutil::spawn_ok()`。
3. 全量回归=零行为变化证明：`cargo test --manifest-path client/src-tauri/Cargo.toml --test strict_direct_loop --test answer_interop` 绿 + commands.rs 单测（`--lib`）绿；Recorded 消费点零改动（path/body/head 字段名逐字保持）。
4. 闸链同 T3。

commit：`refactor(tests): mock_http 三份收敛——testutil::spawn_ok/spawn_server 单源（tests 两份+commands test_http；Recorded 超集含 head）`

## 执行编排预分配表

coding-forge 路径免产（引擎自带角色分配）；任务画像已标，技能消费裁定节归工序 4 彩排回写。

## 风险登记

| # | 触发条件 | 爆炸半径 | 可逆性 | 处置 |
|---|---|---|---|---|
| R1 | 服务端整形队列延迟使「控制帧优先」全链收益<预期 | 验收误判（期望不可达断言） | 可逆 | 已前置声明收益边界（件③注释+本表）；残余延迟归 ack_timeout 90s 吸收；重访触发=中继改可信代理形态 |
| R2 | T2 测试对 writer_task 调度序敏感（非 current_thread 下 flake） | CI 偶红 | 可逆 | 测试钉 `#[tokio::test(flavor = "current_thread")]`（session/transport-relay 测试既有判例）；若仍 flake 按 GC8 分诊流程 |
| R3 | LRU/容量驱逐在多实例并发发送下误驱逐另一实例活会话 | 在途传输 CacheIo | 可逆 | TTL 7d floor 兜底（活会话 mtime 节奏 ≤90s）；爆炸需对端会话 7 天无 ACK——结构性不可达；测试锚 `space_eviction_excludes_self_and_ttl_fresh` |
| R4 | resume-state 收紧误伤存量客户端（旧版 file_id 格式不一致） | 合法续传 404 | 可逆（revert） | 负例④防误拒锚；file_id 生成面单一（服务端 POST files），格式同源无历史漂移；若现网报错即 revert 单 commit |
| R5 | testutil 无条件 pub 进 release lib | 死代码面 | 可逆 | 先例 transport-quic::testutil 已接受同等面；clippy 无碍 |
| R6 | 契约 v1.7 修订与在途服务端旧版（KI-040 同族漂移） | 新客户端对旧服务端 404 误判 | 可逆 | 收紧仅新增拒绝面，旧服务端（无查表）行为不变=新客户端对旧服务端零影响；反向（旧客户端对新服务端）负例①②③即设计行为 |
| R7 | 本地无 DB 时集成测试 SKIP 假绿 | T1 判绿失真 | — | 判绿数 PASS 行（learnings 纪律）；本地起 compose 重跑；CI integration job 必跑 |

## 技能消费裁定节（工序 4 彩排回写，2026-10-03）

彩排来源：fresh 零背景基线 agent（general-purpose，Phase 1 confusion-hunt + Phase 2 技能映射单派遣）；Phase 1 高危 4 条+中危 7 条已全部回修 plan 正文（见审查决策审计彩排-F 行）。

| 任务 | 建议 | 裁定 | 理由 |
|---|---|---|---|
| T1 | tdd + golang-testing + golang-patterns（条件参考）+ verification-before-completion | **采用（预绑定）** | 契约矩阵已预定 seam；判绿纪律与 verification 铁律同构；golang-patterns 限落块时的作用域适配参考 |
| T2a/T2b | tdd + rust-testing + rust-patterns + verification-before-completion | **采用（预绑定）** | async 测试骨架/dyn 派发写法/red-green 节奏真实交集 |
| T3 | tdd + rust-testing + rust-patterns + codebase-design + verification-before-completion | **采用（预绑定）** | 接口即测试面（root/now 注入）；pub(crate) 最小面；闸链逐层 |
| T4 | codebase-design + code-review + verification-before-completion | **采用（预绑定）** | tdd 正文明示「重构不属 red-green 循环，归 review」——T4 收口落 code-review 双轴（固定点=任务起点 commit） |
| 全任务 | postgres-patterns / go-test / go-review / rust-test / rust-review | **弃用** | postgres=复用既有查询零新 SQL；go-test/rust-test 的 80% 覆盖率门槛偏离 plan 判绿纪律（数 PASS 行）；go-review/rust-review 的审查席归 coding-forge reviewer 槽（独立分席已制度化，机械闸已覆盖其清单大半）——重复注入=双份纪律打架 |
| T4 限 | rust-testing / rust-patterns（限 T4） | **弃用（限 T4）** | T4 零新测试编写（逐字迁移）；rust-patterns 的 minimal pub 原则与已裁定的无条件 pub（先例 R5）相抵，防较弱执行者「修正」已裁定面 |

<!-- REVIEW DECISION LOG -->
## 审查决策审计（plan-review-ritual v2.5；ML 级 Step 1 自审，2026-10-03）

| ID | 来源 | 发现 | 分类 | 裁定 | 理由 | 修复位置 | 涟漪 |
|---|---|---|---|---|---|---|---|
| 自审-F1 | Step1-3 契约一致性 | ControlWriter 以 `Arc<PipeTx>` 包装——PipeTx 内含 Arc<Mutex> 再包一层纯冗余 | Mechanical | 已修 | 克隆即共享，类型面更小 | 契约矩阵 ControlWriter 行 | 否 |
| 自审-F2 | Step1-1/5 断言心算+平台事实 | T2a 原测试设计靠「对端不读+TCP 背压」填管——loopback 缓冲吞掉 144 小帧，填管不成立、断言含调度彩票 | Mechanical | 已修 | 改锚信用闸停发（grants_first 针脚，实文 fake_relay.rs:76/86/188/237）：授予恰一帧→writer 确定性停发→管道必满→特征帧断言到个位（解密序第 2 位） | T2a 步骤 1 | 否 |
| 自审-F3 | Step1-2 模块级语句 | Go 块引用 files.ErrNotFound/writeError/recordReceiverFailure 与 Rust 块引用 pipe::pipe/SendError::CacheIo——逐一实文核存在 | Mechanical | 零发现（查了 6 符号，全在） | — | — | 否 |
| 自审-F4 | Step1-4 自约束对照 | 全局约束逐条对正文：G4（无新增 UI/diag 面）、向量双吃（wire 格式零变更——优先通道纯传输内部，无需向量动）、闸链逐层（T1/T2/T3 各列 fmt→clippy→test 序） | Mechanical | 零发现（逐条核过） | — | — | 否 |
| 自审-F5 | Step1-1 其余断言 | T1 四负例期望代入推演（含 404 合流同构、空串先于查表）、T2b recorder 断言（Chunk 落 bulk/Done+Hello 落 ctrl）、T3 五用例期望（TTL 边界 8d/6d、cap 100B 驱逐序、need=avail+40 伪造） | Mechanical | 零发现（逐条心算一致） | — | — | 否 |
| 彩排-F1 | Phase1 类2-1 | 契约矩阵「Some(conn.control_writer().unwrap())」与 T2b 步骤「Option 直接传」自相矛盾——unwrap 在 None 时 panic | Mechanical | 已修：统一 Option 直接传（矩阵+步骤同文） | unwrap=降级路径 panic，直接传=静默 FIFO 兜底，行为相反 | 契约矩阵 run_send 行 | 否 |
| 彩排-F2 | Phase1 类2-2 | CacheLowSpace 分工未裁决：「调用方落既有语义」vs 壳「warn 吞错」两文行为相反 | Mechanical | 已修：evict_for_space 永不报空间不足（Ok(驱逐数)），CacheLowSpace 由引擎 ensure_space 既有路径触发=C12 语义原样；壳吞错仅限 evict 执行错误 | 空间判定单一权威（引擎 C-9 守门），治理面只做预清 | 契约矩阵 cache_gov 行+壳接线行 | 否 |
| 彩排-F3 | Phase1 类3-2 | lib.rs 接线引用 default_cache_root 无定义线索 | Mechanical | 已修：加锚 crate::send_engine::default_cache_root（send_engine.rs:582 既有 pub fn） | 实文核实存在 | 壳接线行 | 否 |
| 彩排-F4 | Phase1 类3-1 | compose.yaml 无路径（-f 相对目录不明） | Mechanical | 已修：cd server && docker compose -f compose.yaml（server/compose.yaml，:59 PG 端口锚） | — | T1 步骤 2 | 否 |
| 彩排-F5 | Phase1 类2-3/4 | write_frame 对 dyn 引用适配未证；SendSession「增字段」隐含类型参数涟漪 | Mechanical | 已修：矩阵补编译依据（tokio &mut W impl+Unpin 自动）；SendSession 零改动、ctrl 作 execute 局部变量经方法参数下传 | 消除泛型化涟漪与编译不确定 | 契约矩阵 run_send/路由助手行 | 否 |
| 彩排-F6 | Phase1 类2-5/6/7 | 三处测试骨架未点名克隆对象（T1 harness/T2a 装配/T2b recorder 组合） | Mechanical | 已修：T1=newSessFixture(:69)+fx.register(:176)；T2a=credit_overflow_local_reject_before_send(tests.rs:323)；T2b=duplex(:1042)半+Vec recorder+RED=编译失败形态注明 | 逐字执行不再猜 | T1 步骤 1/T2a 步骤 1/T2b 步骤 1 | 否 |
| 彩排-F7 | Phase1 类2-8/9/3-5 | T3 mtime 设定机制未定（隐含 filetime 新依赖）；cap 用例参数留白；fs2 依赖前提未证 | Mechanical | 已修：mtime=now 参数注入伪造（零新依赖）；双键 tie-break+cap 口径=Σ f*/*.bin（cache.rs:59 同口径）；fs2=既有依赖（cache.rs:48 在用）注记 | — | T3 步骤 1+契约矩阵 cache_gov 行 | 否 |
| 彩排-F8 | Phase1 类3-3/类2-10/11 | mock_http 行号引用未指明以哪份为准；warn 门面/manifest 字段未定；T2b RED 形态未言明 | Mechanical | 已修：以 strict_direct_loop.rs 为准；eprintln! 门面+Σ FileEntry.size；RED=签名级编译失败注明 | — | T4 步骤 1/壳接线行/T2b 步骤 1 | 否 |
| 彩排-F9 | Phase1 类1 | 内部编码（TODO 行号/KI/C-7 等）零背景不可解码——属 why 标注 | 不修（判定：非缺陷） | 逐字执行的操作面已全部带锚；why 编码的展开属档案面（TODO/known-issues/契约页），执行者不需要也找不到=不阻断；G3/G4 面本 plan 零新增日志/UI 面 | — | — | 否 |

总结：自审发现 2（Mechanical 已修）+ 彩排发现 9（8 修 1 判非缺陷）/ 技能消费裁定 6 行（4 任务预绑定+2 弃用档）/ 未决项 NO UNRESOLVED。

