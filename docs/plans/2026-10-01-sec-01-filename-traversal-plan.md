# SEC-01 文件名穿越修复 plan（2026-10-01）

> campaign 程序 sec-ui-hardening 单元 SEC-01 ｜ caliber ML 级 ｜ 引擎路径 = coding-forge（代码主导+git）
> brief = .campaign/program/SEC-01-brief.md ｜ 发现档案 = docs/reports/2026-10-01-deep-audit-findings.md §二 SEC-C1
> 契约真源 = docs/architecture/wire-contract-transfer.md（修订纪律：改本页必须同步改实现与向量，同窗单任务）

## 对齐快照

### 目标重推
恶意发送方经 HELLO `files[].name` 可把接收文件写出接收目录（Windows 盘符前缀名 `C:evil.dll` 经 `PathBuf::join` 整替基路径，code-reviewer 已 rustc 探针实证），并可覆盖 recv 会话内部件（`recv.db`/`f{id}.part`）。修复 = wire decode 拒则扩展（协议面）+ recv finalize 纯名硬闸（纵深面）+ recv 内部件冲突名拒则（引擎面）+ send manifest 镜像同步（同源面）+ 向量/契约页/计数锚同窗。

### 道层条款
- 价值排序：堵穿越 > 零合法名误伤（CJK/前导点/长名）> 改动面最小。
- 不可妥协项：CJK 文件名必须照常传输（拒 ASCII 白名单轨）；既有恢复序（U-R-01 F6 分支一/二）零回归；TDD RED 先行。
- 失败的形状：改完后 `"报告.txt"` / `.env.local` / `COM10.txt` 任一被拒；或 `..` / `C:evil.dll` / `CON` / `recv.db` 任一仍能落盘。

### 开放决策点 + 方案选定记录（阶段 1 已折叠裁定：①用户 DAG 全量批准 ②无真实方案分歧 ③纯本地可逆）
- D1 字符集策略 = **定向拒则集**（非白名单）。两轨对照：ASCII 白名单轨=安全性最强但杀死 CJK/空格/括号名（中文产品硬需求，一票否决）；定向拒则轨=拒已知危险构造，合法面零影响。
- D2 冲突名拒则归属 = **recv 引擎层**（session.rs），非 wire——wire 是共享 crate 不应知 recv 内部命名（recv.db 定义在 store.rs:49、f{id}.part 定义在 partfile.rs:30）。
- D3 finalize 闸形态 = **恰一 `Component::Normal` 组件**（优于 starts_with(parent)）：`..`/根/盘符前缀全拒，而 Linux 下 `C:evil`（本就单 Normal 组件、无实际逃逸）不冤杀——跨平台语义精确。
- D4 保留名判定共享 = wire 导出 `pub fn name_is_windows_device(name: &str) -> bool`，send manifest 消费同一谓词（防双副本漂移）；字符类规则集稳定，维持镜像复写（既有 255B/分隔符规则同款先例）。
- D5 RED 锚形态 = `..` 便携 InvalidInput 断言（跨平台确定性）；**禁** `C:` 前缀物理 RED（现码在 Windows 会真把文件 rename 出会话目录=制造游离文件），盘符前缀用例只做 GREEN 期断言。

### 挂起项（带触发器）
- `recv.db-` 前缀拒则（覆盖 -wal/-shm/-journal）可能误拒合法名 `recv.db-backup` → 触发器：真用户合法名被拒报告，回来收窄为精确后缀族。
- send 侧不镜像 recv-internal 拒则（Linux 发送端可发 `recv.db` 名 → 收端拒整个会话的互操作不对称）→ 触发器：出现真实碰撞报告再议 send 镜像。

### 前提清单（选材出处）
- code-reviewer 复核 CONFIRMED：validate_name 仅拒 `/ \ NUL`+>255B（transfer.rs:224-236）；`:` 放行；finalize=join+rename 无闸（partfile.rs:80-92）；manifest 自称与 wire 同判同源（manifest.rs:74 注释）。
- Windows `PathBuf::join("C:evil.txt")` 整替基路径 = rustc 探针实证（复核 agent，2026-10-01，探针在系统临时目录未入仓）。
- Go 侧不吃 transfer-hello 向量（hub_test.go:1214/1261 仅 credit.json+closecodes.json）；Rust 消费恰三处：transfer.rs 测试 mod、recv tests/vectors.rs、recv tests/recv_loop.rs（inventory 锚 6,6,6,5,6=29）。
- 触碰面 charter 授权 = program yaml SEC-01 title 内语句（crates/aerofold-wire+aerofold-recv）；本 plan 扩展 aerofold-send manifest.rs（编排者 Ruling：镜像同判同源不修即制造「发端收/收端拒」新不一致，bundle-first「点修不扫面」反例）。
- learnings INDEX 命中：u-m2-08（计数判据/括注无实测锚）、u-r-01（恢复序/双引擎互喂）、proof-batch（runner 假绿/绿名单解析法）、bundle-first（点修不扫面）；known-issues.md 同域零命中；UI 信号不命中（docs/designs 存在但任务无页面/组件/视觉动词）。

## Global Constraints

- G1 触碰面白名单（此外一律禁动）：`crates/aerofold-wire/src/transfer.rs`、`crates/aerofold-recv/src/{partfile.rs,session.rs}`、`crates/aerofold-recv/tests/{vectors.rs,recv_loop.rs}`、`crates/aerofold-send/src/manifest.rs`、`wire/vectors/transfer-hello.json`、`docs/architecture/wire-contract-transfer.md`。
- G2 TDD：每任务先 RED（跑测试亲见预期形态的失败输出）后实现；RED 命令与输出摘录进 **ledger**（= `.caliber/exec/2026-10-01-sec-01-filename-traversal-plan/progress.md` 执行过程账，每任务即时追加；与收口证据文件是两物——ledger=过程账随写，证据文件=gate 汇总收口一次写；两者皆永不入 git）。
- G3 每任务恰一个 commit，显式路径暂存，禁 `git add -A` / `git add .`（CONVENTIONS G8）。
- G4 零新增依赖（CONVENTIONS G2 同源）：仅 std/wire 既有；禁 hex/regex 等 crate。
- G5 错误形态复用既有：wire=`TransferError::BadManifest(&'static str)`；recv=`RecvError::Protocol(&'static str)`；send=`SendError::Protocol(&'static str)`（"BadManifest: ..." 前缀既有形态）；禁新变体、禁动态拼接串。
- G6 契约页修订纪律：C-3 name 规则与 C-14 向量表随 T1 同窗改（同 commit）。
- G7 编辑后即时 `cargo fmt -p <本任务触碰 crate>`（GREEN 验证前；收口 `fmt --check` 仅兜底）——防 rustfmt 折行差在收口闸翻车（彩排二.9 隐含步显化）。

## Review Focus（spec 隐含但无任务验证覆盖的失效模式，≤5）

1. **恢复序兼容**：finalize 闸不得破坏 U-R-01 F6 分支一（verified=1 补 rename）/分支二（rename 已消费续判）——两分支 final_name 同出 HELLO（wire 已校验），闸只拒非法名；验证 = T2 中既存 partfile 测试（crash_window/re_finalize）全绿。
2. **合法名零误伤**：CJK（`报告 最终版 (2).txt`）、前导点（`.env.local`）、保留名边界（`COM10.txt`）、近保留名（`contact.txt`/`console.txt`）必须 accept——T1 向量 3 件 + wire 单测边界族 + T4 manifest accept 边界。
3. **R7 保留名判定不过杀**：`COM10`/`LPT10` 不在拒则集（集仅 COM1-9/LPT1-9）；`con .txt`（主干尾随空格）归一后拒——T1 wire 单测逐案钉。
4. **runner 假绿**：新 reject 向量名必须登记进两个 runner 的变体断言 match 臂（wire transfer.rs 测试 + recv vectors.rs），未登记臂 = panic 非静默过（proof-batch 绿名单解析法）；验证 = T1 登记先于实现，RED 形态 =「expect reject」而非「未登记」。
5. **闸位置**：finalize 纯名闸必须在函数首行（先于 sync_data/drop(file)），拒则时 .part 不被消费——T2 测试断言 part.exists()。

## 契约矩阵

| 契约 | 定义点 | 消费点 | 形态 |
|---|---|---|---|
| `fn validate_name(name: &str) -> Result<(), TransferError>`（签名不变，拒则集扩展） | crates/aerofold-wire/src/transfer.rs:224 | decode_hello（transfer.rs:289）；两 runner 经 decode 消费 | 既有函数改体 |
| `pub fn name_is_windows_device(name: &str) -> bool`（**新增导出谓词**：取首个 `.` 前主干→去尾随 `.`/` `→ASCII 大写→∈ {CON,PRN,AUX,NUL,COM1-9,LPT1-9}） | crates/aerofold-wire/src/transfer.rs（validate_name 同文件） | validate_name 内部调用；crates/aerofold-send/src/manifest.rs 镜像调用 | 新增 pub fn |
| `fn validate_hello_names(files: &[HelloFile]) -> Result<(), RecvError>`（**新增**：任一名命中会话内部件即 `RecvError::Protocol`） | crates/aerofold-recv/src/session.rs | session.rs run_recv HELLO ingest（decode_hello 成功后、hint 校验前） | 新增私有 fn |
| `fn is_session_internal_name(name: &str) -> bool`（**新增**：ASCII 小写化后 `=="recv.db"` 或 `starts_with("recv.db-")`，或 `f{≥1 位 ASCII 数字}.part` 形态） | crates/aerofold-recv/src/session.rs | validate_hello_names | 新增私有 fn |
| `pub fn finalize(self, final_name: &str) -> io::Result<()>`（签名不变；首行新增纯名闸：恰一 `Component::Normal`，否则 `io::ErrorKind::InvalidInput`） | crates/aerofold-recv/src/partfile.rs:80 | session.rs 三处（分支一补 rename/分支二经 final_path 存在性判断后/ok 转正） | 既有函数改体 |
| 向量信封 `{"name","frame_type":1,"payload_json","expect","note"}`（reject 变体名须登记 runner match 臂） | wire/vectors/transfer-hello.json | transfer.rs 测试 mod hello_vectors、recv tests/vectors.rs hello_vectors、recv tests/recv_loop.rs scenario7 计数锚 | 既有信封追加条目 |
| `RecvError::Protocol(&'static str)` / `SendError::Protocol(&'static str)` / `TransferError::BadManifest(&'static str)` | error.rs:14 / send error.rs / transfer.rs | 全部新拒则 | 复用既有变体 |

## 任务块

### T1：wire 拒则集扩展 + 向量 + 契约页 + 计数锚（C-3/C-14 耦合面同窗）

画像: 性质=修bug; 难度=集成; 领域词=[validate_name, wire vectors, 路径穿越, 契约页同步]
技能消费: test-driven-development(RED 形态钉) + rust-testing(约束面) + flash-model-code-discipline(编辑纪律)

**步骤**

1. **追加 11 条向量**：编辑 `wire/vectors/transfer-hello.json`，在末条 `hello-name-with-slash` 之后、收尾 `]` 之前追加（每条单行紧凑 JSON，与既有条目同形态；blake3 恒为 64 个 `0`、chunk_size 恒 8388608、size 恒 1）：

```
  {"name":"hello-name-cjk-utf8","frame_type":1,"payload_json":"{\"v\":1,\"session_id\":\"s1\",\"chunk_size\":8388608,\"files\":[{\"file_id\":0,\"name\":\"报告 最终版 (2).txt\",\"size\":1,\"blake3\":\"0000000000000000000000000000000000000000000000000000000000000000\"}]}","expect":"accept","note":"CJK+空格+括号合法（防白名单过杀）"},
  {"name":"hello-name-leading-dot","frame_type":1,"payload_json":"{\"v\":1,\"session_id\":\"s1\",\"chunk_size\":8388608,\"files\":[{\"file_id\":0,\"name\":\".env.local\",\"size\":1,\"blake3\":\"0000000000000000000000000000000000000000000000000000000000000000\"}]}","expect":"accept","note":"前导点合法（dot 段拒则不误伤）"},
  {"name":"hello-name-com10-not-reserved","frame_type":1,"payload_json":"{\"v\":1,\"session_id\":\"s1\",\"chunk_size\":8388608,\"files\":[{\"file_id\":0,\"name\":\"COM10.txt\",\"size\":1,\"blake3\":\"0000000000000000000000000000000000000000000000000000000000000000\"}]}","expect":"accept","note":"COM10 非保留名（保留集仅 COM1-9）"},
  {"name":"hello-name-drive-colon","frame_type":1,"payload_json":"{\"v\":1,\"session_id\":\"s1\",\"chunk_size\":8388608,\"files\":[{\"file_id\":0,\"name\":\"C:evil.dll\",\"size\":1,\"blake3\":\"0000000000000000000000000000000000000000000000000000000000000000\"}]}","expect":"reject","note":"BadManifest：盘符前缀冒号（Windows join 整替穿越）"},
  {"name":"hello-name-forbidden-star","frame_type":1,"payload_json":"{\"v\":1,\"session_id\":\"s1\",\"chunk_size\":8388608,\"files\":[{\"file_id\":0,\"name\":\"a*b.txt\",\"size\":1,\"blake3\":\"0000000000000000000000000000000000000000000000000000000000000000\"}]}","expect":"reject","note":"BadManifest：Windows 禁用字符 *"},
  {"name":"hello-name-control-char","frame_type":1,"payload_json":"{\"v\":1,\"session_id\":\"s1\",\"chunk_size\":8388608,\"files\":[{\"file_id\":0,\"name\":\"a\\u0001b\",\"size\":1,\"blake3\":\"0000000000000000000000000000000000000000000000000000000000000000\"}]}","expect":"reject","note":"BadManifest：C0 控制符 0x01"},
  {"name":"hello-name-reserved-con","frame_type":1,"payload_json":"{\"v\":1,\"session_id\":\"s1\",\"chunk_size\":8388608,\"files\":[{\"file_id\":0,\"name\":\"CON\",\"size\":1,\"blake3\":\"0000000000000000000000000000000000000000000000000000000000000000\"}]}","expect":"reject","note":"BadManifest：保留设备名裸形态"},
  {"name":"hello-name-reserved-con-ext","frame_type":1,"payload_json":"{\"v\":1,\"session_id\":\"s1\",\"chunk_size\":8388608,\"files\":[{\"file_id\":0,\"name\":\"con.txt\",\"size\":1,\"blake3\":\"0000000000000000000000000000000000000000000000000000000000000000\"}]}","expect":"reject","note":"BadManifest：保留名+扩展名+小写"},
  {"name":"hello-name-trailing-dot","frame_type":1,"payload_json":"{\"v\":1,\"session_id\":\"s1\",\"chunk_size\":8388608,\"files\":[{\"file_id\":0,\"name\":\"evil.\",\"size\":1,\"blake3\":\"0000000000000000000000000000000000000000000000000000000000000000\"}]}","expect":"reject","note":"BadManifest：尾随点（Win32 规范化吞除致碰撞）"},
  {"name":"hello-name-trailing-space","frame_type":1,"payload_json":"{\"v\":1,\"session_id\":\"s1\",\"chunk_size\":8388608,\"files\":[{\"file_id\":0,\"name\":\"evil \",\"size\":1,\"blake3\":\"0000000000000000000000000000000000000000000000000000000000000000\"}]}","expect":"reject","note":"BadManifest：尾随空格（同上）"},
  {"name":"hello-name-empty","frame_type":1,"payload_json":"{\"v\":1,\"session_id\":\"s1\",\"chunk_size\":8388608,\"files\":[{\"file_id\":0,\"name\":\"\",\"size\":1,\"blake3\":\"0000000000000000000000000000000000000000000000000000000000000000\"}]}","expect":"reject","note":"BadManifest：空名"}
```

注意：`hello-name-control-char` 的 payload_json 内写 `\\u0001`（外层向量 JSON 转义一层，serde 解出 payload 文本为 `\u0001`，decode_hello 再解出真实 0x01 字节）；其余 10 条无此双层转义。

逗号处理（隐含步显化，彩排二.3）：现末条 `hello-name-with-slash` 行尾原为 `}` 无逗号，追加前先补 `,`；新末条 `hello-name-empty` 行尾不带逗号。JSON 合法性由两 runner 的 serde 解析兜底——漏补逗号即解析红。

2. **登记 wire runner**（crates/aerofold-wire/src/transfer.rs 测试 mod `hello_vectors`）：
   - 计数钉 `assert_eq!(vectors.len(), 6, ...)` → `17`（断言消息内 `C-14 = 6` 改 `C-14 = 17`）；
   - reject match 臂把 `"hello-ten-files" | "hello-name-with-slash"` 扩展为 `"hello-ten-files" | "hello-name-with-slash" | "hello-name-drive-colon" | "hello-name-forbidden-star" | "hello-name-control-char" | "hello-name-reserved-con" | "hello-name-reserved-con-ext" | "hello-name-trailing-dot" | "hello-name-trailing-space" | "hello-name-empty"`（同断 `TransferError::BadManifest(_)`）；
   - 测试 doc 注释 `/// transfer-hello.json 六向量（C-14：accept×3 + reject×3）。` → `/// transfer-hello.json 十七向量（C-14：accept×6 + reject×11）。`
   - accept 臂**无需**登记：两 runner 的 accept 分支名字无关（已核 transfer.rs:576-581 / vectors.rs:86-91——只对 reject 逐名钉变体），本任务只扩 reject 臂（彩排四.6 隐含假设显化）。
3. **登记 recv runner + 全量计数同步**（crates/aerofold-recv/tests/vectors.rs，共 8 处，逐字锚已核）：
   - `hello_vectors`（:78 起）三处——① doc 注释 `/// transfer-hello.json 六向量（C-14：accept×3 + reject×3；reject 变体逐字钉死防假绿）。` → `/// transfer-hello.json 十七向量（C-14：accept×6 + reject×11；reject 变体逐字钉死防假绿）。`；② 计数钉 `assert_eq!(vectors.len(), 6, "向量数漂移：C-14 = 6");` → `17`/`C-14 = 17`；③ reject 臂（注意本文件为单行形态，与 wire 的块形态逐字不同）现文：
     ```rust
                    "hello-ten-files" | "hello-name-with-slash" => assert!(
                        matches!(err, TransferError::BadManifest(_)),
                        "{name}: {err:?}"
                    ),
     ```
     首行扩为 `"hello-ten-files" | "hello-name-with-slash" | "hello-name-drive-colon" | "hello-name-forbidden-star" | "hello-name-control-char" | "hello-name-reserved-con" | "hello-name-reserved-con-ext" | "hello-name-trailing-dot" | "hello-name-trailing-space" | "hello-name-empty" => assert!(`（rustfmt 若折行以 `cargo fmt` 为准）；
   - 文件头 :2 `//! 五件 29 向量（CARGO_MANIFEST_DIR 锚定…` → `五件 40 向量`；
   - 文件头 :6 `//! 向量清单（C-14 冻结）：hello 6 / bitmap 6 / chunk 6 / ack 5 / verify-done 6 = 29；` → `hello 17 / bitmap 6 / chunk 6 / ack 5 / verify-done 6 = 40`；
   - :339 doc `/// 向量账目总锚（GC-B 计数证据）：五件恰 29 向量——…` → `五件恰 40 向量`；
   - :341 测试函数重命名 `fn vector_inventory_counts_29()` → `fn vector_inventory_counts_40()`（#[test] 无调用方）；
   - 其体内 `("transfer-hello.json", 6)` → `("transfer-hello.json", 17)`；总和 `29,` → `40,`；断言消息 `"C-14 = 29"` → `"C-14 = 40"`。
4. **更新 recv_loop 计数锚**（crates/aerofold-recv/tests/recv_loop.rs `scenario7_vector_inventory_anchor_same_as_send_source`，三处全已核定位）：`("transfer-hello.json", 6)` → `("transfer-hello.json", 17)`；总和 `29` → `40`（`counts.iter().map(...).sum::<usize>(), 29,` 处的 29）；函数 doc 注释（:827，全文件「29 向量」grep 仅此一行）`/// 场景⑦（C-9 ⑦）向量双吃回归锚：五件 29 向量在本文件独立再钉一道——…` 中「五件 29 向量」→「五件 40 向量」。
5. **RED**：`cargo test -p aerofold-wire hello_vectors 2>&1 | tail -20`；`cargo test -p aerofold-recv --test vectors hello_vectors 2>&1 | tail -20`。**RED 形态钉**（runner 为循环内逐向量断言、遇首败即停——已核 transfer.rs:573-602 / vectors.rs:79-112 结构）：期望输出恰含一处 panic `hello-name-drive-colon: expect reject`（文件顺序上既有 6 向量与新 3 accept 先全过，首个失败 = 首条新 reject）。**不是** 8 条 panic 齐报——若见到 `reject 向量未登记变体断言` = 步骤 2/3 登记漏名（回修登记）；若首败名非 drive-colon = 向量追加错位（回查步骤 1）。两输出**摘录进 ledger**（G2 证据）。
6. **实现 validate_name 扩展**（crates/aerofold-wire/src/transfer.rs:223-236）：函数体改为（doc 注释同步扩写）：

```rust
/// 文件名规则（C-3）：纯文件名——非空；≤ 255 UTF-8 字节（按字节非字符计）；禁 `/` `\` NUL；
/// 禁 Windows 禁用字符 `: < > " | ? *` 与 C0 控制符（0x01-0x1F，协议跨平台落盘保证）；
/// 禁尾随 `.`/空格（Win32 规范化吞除致同名碰撞）；禁 Windows 保留设备名（SEC-01）。
fn validate_name(name: &str) -> Result<(), TransferError> {
    if name.is_empty() {
        return Err(TransferError::BadManifest("hello name must not be empty (C-3)"));
    }
    if name.len() > 255 {
        return Err(TransferError::BadManifest(
            "hello name exceeds 255 UTF-8 bytes",
        ));
    }
    if name.bytes().any(|b| matches!(b, b'/' | b'\\' | 0x00)) {
        return Err(TransferError::BadManifest(
            "hello name contains forbidden char ('/' '\\' NUL)",
        ));
    }
    if name
        .bytes()
        .any(|b| matches!(b, b':' | b'<' | b'>' | b'"' | b'|' | b'?' | b'*') || b < 0x20)
    {
        return Err(TransferError::BadManifest(
            "hello name contains Windows-forbidden or control char (C-3)",
        ));
    }
    if name.ends_with('.') || name.ends_with(' ') {
        return Err(TransferError::BadManifest(
            "hello name ends with dot or space (Win32 normalization hazard, C-3)",
        ));
    }
    if name_is_windows_device(name) {
        return Err(TransferError::BadManifest(
            "hello name is a Windows reserved device name (C-3)",
        ));
    }
    Ok(())
}

/// Windows 保留设备名判定（SEC-01 共享谓词：send manifest 镜像消费同源，防双副本漂移）。
/// 取首个 `.` 前主干 → 去尾随 `.`/空格（`"nul .txt"` 归一为 NUL）→ ASCII 大写 → 比对
/// 保留集 {CON,PRN,AUX,NUL,COM1-9,LPT1-9}（COM10/LPT10 不在集——Microsoft 命名约定
/// 保留集仅单位数序号）。
pub fn name_is_windows_device(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or(name);
    let stem = stem.trim_end_matches(|c| c == '.' || c == ' ');
    matches!(
        stem.to_ascii_uppercase().as_str(),
        "CON" | "PRN" | "AUX" | "NUL"
            | "COM1" | "COM2" | "COM3" | "COM4" | "COM5" | "COM6" | "COM7" | "COM8" | "COM9"
            | "LPT1" | "LPT2" | "LPT3" | "LPT4" | "LPT5" | "LPT6" | "LPT7" | "LPT8" | "LPT9"
    )
}
```

7. **补 wire 单测**（transfer.rs 测试 mod 新增，随实现同 commit）：

```rust
/// SEC-01 拒则边界族（向量外的细化面）：合法近界名 accept、归一保留名/空名 reject。
#[test]
fn validate_name_sec01_boundaries() {
    let ok = |n: &str| {
        if let Err(e) = validate_name(n) {
            panic!("{n:?} 应合法，got {e:?}");
        }
    };
    // 合法面（误杀即红）
    ok("报告 最终版 (2).txt");
    ok(".env.local");
    ok("COM10.txt");
    ok("LPT10.txt");
    ok("contact.txt");
    ok("console.txt");
    ok("a".repeat(255).as_str());
    // 拒则面
    let rej = |n: &str| assert!(matches!(validate_name(n), Err(TransferError::BadManifest(_))), "{n:?} 应拒");
    rej("");
    rej("C:evil.dll");
    rej("a<b");
    rej("a|b");
    rej("a\u{1f}b");
    rej("evil.");
    rej("evil ");
    rej(".");
    rej("..");
    rej("CON");
    rej("con.txt");
    rej("nul .txt"); // 主干尾随空格归一后命中 NUL
    rej("LPT9");
}
```

注①：`ok("a".repeat(255).as_str())` 用临时 String 的引用，闭包签名收 `&str` 合法（临时量活到语句末）；若编译器报生命周期错，改写为 `let long = "a".repeat(255);` + `ok(&long);` 两句。注②：闭包用 if-let+panic 而非 `.expect(&format!(...))`——后者触发 clippy::expect_fun_call（warn-by-default，收口 `-D warnings` 即红；彩排四.7 抓出）。
8. **GREEN**：`cargo test -p aerofold-wire 2>&1 | tail -5` 全绿；`cargo test -p aerofold-recv --test vectors 2>&1 | tail -3` 全绿；`cargo test -p aerofold-recv --test recv_loop scenario7 2>&1 | tail -3` 全绿。
9. **契约页同步**（docs/architecture/wire-contract-transfer.md，G6。注：C-3 替换文含 recv 引擎拒则句，该行为 c3 才落地——c1..c3 窗口文档先行系**有意**：G6 只许 C-3 行同窗改一次，窗口 ≤ 本单元时长（彩排一.4 裁定留痕））：
   - C-3 `name` 行（现文：`` - `name`：纯文件名，禁含 `/`、`\`、`NUL`；长度 ≤ 255 UTF-8 字节（接收方写入侧校验，格式违例 = BadManifest 协议错）。 ``）整行替换为：
```
- `name`：纯文件名，非空、长度 ≤ 255 UTF-8 字节；禁含 `/`、`\`、`NUL`；禁 Windows 禁用字符 `: < > " | ? *` 与 C0 控制符（0x01-0x1F）；禁尾随 `.` 或空格（Win32 规范化吞除致同名碰撞）；禁 Windows 保留设备名（CON/PRN/AUX/NUL/COM1-9/LPT1-9，取首个 `.` 前主干去尾随点空格后大小写不敏感比对，含带扩展名形态）（接收方写入侧校验，格式违例 = BadManifest 协议错）。接收端引擎追加拒则（SEC-01，非 codec 面）：name 命中会话目录内部件——`recv.db` 及其 `-` 后缀家族（-wal/-shm/-journal）、`f{数字}.part`，ASCII 大小写不敏感——= Protocol 会话错（防转正覆盖位图库与在写分片）。
```
   - C-14 表头行 `### C-14 向量名单（wire/vectors/transfer-*.json，5 件 29 向量）` → `### C-14 向量名单（wire/vectors/transfer-*.json，5 件 40 向量）`。
   - C-14 表 transfer-hello 行整行替换为：
```
| transfer-hello.json | 17 | accept×6（1 文件最小/9 文件上限/32MiB chunk_size/CJK 名/前导点/COM10 边界）+ reject×11（v=2 / 10 文件 / name 含 `/` / 空名 / 盘符冒号 / 禁用字符 * / 控制符 / 保留名裸 / 保留名带扩展 / 尾随点 / 尾随空格） |
```
   - 文件头注释面（crates/aerofold-wire/src/transfer.rs:4）`五件 29 向量` → `五件 40 向量`；recv_loop.rs scenario7 注释面同步（步骤 4 已含）。
10. **提交 c1**：`git add crates/aerofold-wire/src/transfer.rs crates/aerofold-recv/tests/vectors.rs crates/aerofold-recv/tests/recv_loop.rs wire/vectors/transfer-hello.json docs/architecture/wire-contract-transfer.md && git commit -m "fix(SEC-01): wire 文件名拒则扩展——非空/Windows 禁用字符/控制符/尾随点空格/保留设备名 + name_is_windows_device 共享谓词 + 向量 6→17 与契约页 C-3/C-14 同窗"`。

**Interfaces**
- Consumes：既有 `TransferError::BadManifest(&'static str)` 变体；向量信封契约（矩阵行 6）。
- Produces：扩展后 `validate_name`（矩阵行 1）；`pub fn name_is_windows_device`（矩阵行 2）；17 条向量（矩阵行 6）；更新后 C-3/C-14 契约页。

**验证期望**（逐字）
- `cargo test -p aerofold-wire 2>&1 | tail -3` 含 `test result: ok.` 且 FAILED=0；
- `cargo test -p aerofold-recv --test vectors 2>&1 | tail -3` 同上；
- `cargo test -p aerofold-recv --test recv_loop scenario7 2>&1 | tail -3` 同上；
- `grep -rn "29 向量" crates/ docs/architecture/` 输出为空；
- `grep -n "29" crates/aerofold-recv/tests/vectors.rs` 输出为空（该文件 6 处 29 全为计数相关、无合法残留——步骤 3 已枚举，本行机械兜底）；
- `grep -c "十七向量" crates/aerofold-wire/src/transfer.rs crates/aerofold-recv/tests/vectors.rs` 两行各为 1；
- `grep -c '"expect":' wire/vectors/transfer-hello.json` 输出 `17`（结构锚：envelope 键每向量恰一次，payload 内不含该键——免 python 环境依赖；JSON 整体合法性由两 runner serde 解析隐式兜底）。

### T2：partfile finalize 纯名硬闸 + 假注释修正

画像: 性质=修bug; 难度=集成; 领域词=[partfile finalize, Component::Normal, InvalidInput]
技能消费: test-driven-development + rust-testing + flash-model-code-discipline; rust-patterns(备案级)

**步骤**

1. **RED 测试**（crates/aerofold-recv/src/partfile.rs 测试 mod 追加）：

```rust
/// SEC-01 纯名闸（纵深第二闸）：非纯名（父目录段/根/前缀）= InvalidInput 且 .part 不被
/// 消费（闸在函数首行，先于 sync_data/drop(file)）。`..` 在现码下 rename 到目录报错
/// 但 ErrorKind 非 InvalidInput——RED 锚跨平台确定。
#[test]
fn finalize_rejects_non_pure_name_and_keeps_part() {
    let root = temp_dir("fin-gate");
    let mut pf = PartFile::open(&root, "sess-gate", 0).unwrap();
    pf.write_chunk(0, 4, b"data").unwrap();
    let part = pf.path().to_path_buf();
    let err = pf.finalize("..").unwrap_err();
    assert_eq!(err.kind(), io::ErrorKind::InvalidInput, "非纯名必须 InvalidInput");
    assert!(part.exists(), ".part 不得被消费");
    let _ = fs::remove_dir_all(&root);
}
```

   `cargo test -p aerofold-recv finalize_rejects_non_pure 2>&1 | tail -8` 期望 RED：断言失败输出 left=实际 kind（Windows=`PermissionDenied`，Linux=`IsADirectory`——assert_eq! 首参=实际值；现码 rename 文件到已存在目录的 OS 错映射，两平台均确定性 ≠ InvalidInput）。**摘录进 ledger**。若测试意外通过 = RED 假绿，停并回编排者，禁继续实现（彩排五.1 兜底）。
2. **实现闸 + 注释修正**（partfile.rs）：
   - finalize 函数体首行（`let Self { file, part_path } = self;` 之前）插入：

```rust
        // SEC-01 纯名闸（纵深第二闸，先于一切副作用）：final_name 必须恰为单个
        // Component::Normal——`..`/根/Windows 盘符前缀（join 整替基路径形态）一律
        // InvalidInput。wire decode 是协议层第一闸，本闸不依赖上游兜底。
        let pure = matches!(
            std::path::Path::new(final_name)
                .components()
                .collect::<Vec<_>>()
                .as_slice(),
            [std::path::Component::Normal(_)]
        );
        if !pure {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "final_name must be a single pure file name",
            ));
        }
```

   - doc 注释末两句（现文 `/// 事实续判，单向安全。final_name 来自 HELLO files[].name，wire decode 已挡\n    /// \`/\` \`\\\` NUL（C-3），同目录拼接无路径穿越面。`）替换为：
```
    /// 事实续判，单向安全。final_name 来自 HELLO files[].name：wire decode 为协议层
    /// 第一闸（C-3 拒则集），本函数首行纯名闸为纵深第二闸（SEC-01）——旧注释「同
    /// 目录拼接即安全」的断言在 Windows 盘符前缀名下不成立（join 整替基路径），
    /// 故立硬闸不依赖上游。
```
   （新注释刻意不复引旧句原文「同目录拼接无路径穿越面」——验证期望以该串 grep=0 收口，复引即自斥（learnings u-m2-08 形态③）。）
3. **GREEN + 回归**：`cargo test -p aerofold-recv 2>&1 | tail -5` 全绿（含既存 crash_window/re_finalize/finalize_renames 恢复面零回归，Review Focus ①）；新断言 GREEN 后补一条 GREEN 期 Windows 专测（随本 commit，非 RED 锚——D5）：

```rust
/// 盘符前缀名 = 非纯名（Windows join 整替穿越形态；GREEN 期断言——禁作物理 RED：
/// 现码在 Windows 会真把 .part rename 出会话目录制造游离文件）。
#[cfg(windows)]
#[test]
fn finalize_rejects_drive_prefixed_name() {
    let root = temp_dir("fin-gate-drive");
    let mut pf = PartFile::open(&root, "sess-gated", 0).unwrap();
    pf.write_chunk(0, 4, b"data").unwrap();
    let part = pf.path().to_path_buf();
    let err = pf.finalize("C:evil.txt").unwrap_err();
    assert_eq!(err.kind(), io::ErrorKind::InvalidInput);
    assert!(part.exists());
    let _ = fs::remove_dir_all(&root);
}
```

   补测后复跑 `cargo test -p aerofold-recv 2>&1 | tail -5` 全绿（含新 cfg(windows) 用例——补测代码本身也要过一次 GREEN，彩排二.4 隐含步显化）再提交。
4. **提交 c2**：`git add crates/aerofold-recv/src/partfile.rs && git commit -m "fix(SEC-01): partfile finalize 纯名硬闸（恰一 Component::Normal，InvalidInput）+ 修正同目录无穿越面假断言"`。

**Interfaces**
- Consumes：既有 `PartFile::open(root: &Path, session_id: &str, file_id: u8)` / `write_chunk(&mut self, idx: u32, chunk_size: u64, bytes: &[u8])` / `path(&self) -> &Path`；测试 mod 既有 `temp_dir(tag: &str) -> PathBuf` 助手（partfile.rs:104，两新用例直接复用，无需补建——彩排三.3 核实）。
- Produces：改体后 `finalize`（矩阵行 5——签名不变，新增首行闸语义）。

**验证期望**
- `cargo test -p aerofold-recv 2>&1 | tail -5` 含 `test result: ok.` 且 FAILED=0；
- `grep -n "同目录拼接无路径穿越面" crates/aerofold-recv/src/partfile.rs` 输出为空。

### T3：recv 会话内部件冲突名拒则

画像: 性质=新增; 难度=集成; 领域词=[HELLO ingest, 冲突名拒则, RecvError]
技能消费: test-driven-development(stub→真 RED) + rust-testing + flash-model-code-discipline; rust-patterns(备案级)

**步骤**

1. **RED 测试**（crates/aerofold-recv/src/session.rs 测试 mod :574 内追加）：

```rust
/// SEC-01 冲突名拒则：HELLO name 命中会话目录内部件（recv.db 家族 / f{数字}.part，
/// ASCII 大小写不敏感）= Protocol 会话错；近界合法名不误伤。
#[test]
fn validate_hello_names_rejects_session_internal_names() {
    let mk = |name: &str| HelloFile {
        file_id: 0,
        name: name.to_owned(),
        size: 1,
        blake3: "0".repeat(64),
    };
    for bad in ["recv.db", "RECV.DB", "recv.db-wal", "recv.db-shm", "f0.part", "F9.PART", "f123.part"] {
        assert!(
            matches!(validate_hello_names(&[mk(bad)]), Err(RecvError::Protocol(_))),
            "{bad} 应拒"
        );
    }
    for good in ["a.bin", "f.part", "f0.part.bak", "报告.txt", "recvdb", "recv.dbx"] {
        assert!(validate_hello_names(&[mk(good)]).is_ok(), "{good} 应合法");
    }
}
```

   作用域已核（彩排三.5）：`HelloFile` 经 session.rs 模块级 import（:25 `use aerofold_wire::transfer::{... HelloFile ...}`）+ 测试 mod `use super::*;` 可得，无需补 import。
   编译即 RED（函数不存在）——先加两处 fn 占位（`fn validate_hello_names(files: &[HelloFile]) -> Result<(), RecvError> { let _ = files; Ok(()) }` 与 `fn is_session_internal_name(name: &str) -> bool { let _ = name; false }`），跑 `cargo test -p aerofold-recv validate_hello_names 2>&1 | tail -8` 期望**恰一处**断言失败 `recv.db 应拒`（for 循环首个 bad 即 panic 停——与 T1 步骤 5 同语义，不是 7 条齐报，彩排一.2 修正）= 真 RED，**摘录进 ledger**。
2. **实现**（session.rs，两 fn 放在 `protocol_str` 邻近的私有助手区）：

```rust
/// 会话内部件冲突名拒则（SEC-01）：HELLO name 不得命中 recv 会话目录内部件——
/// store.rs 的 recv.db 及其 `-` 后缀家族（-wal/-shm/-journal）、partfile.rs 的
/// f{file_id}.part——命中即转正覆盖内部件（毁恢复态/毁在写分片）。ASCII 大小写不
/// 敏感（Windows 文件名语义：F0.PART 与 f0.part 同物）。
fn is_session_internal_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    if lower == "recv.db" || lower.starts_with("recv.db-") {
        return true;
    }
    let Some(rest) = lower.strip_prefix('f') else {
        return false;
    };
    let Some(digits) = rest.strip_suffix(".part") else {
        return false;
    };
    !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit())
}

/// HELLO 文件名校验（先于一切落盘动作，与 session_hint 校验同优先级类；SEC-01）。
fn validate_hello_names(files: &[HelloFile]) -> Result<(), RecvError> {
    if files.iter().any(|f| is_session_internal_name(&f.name)) {
        return Err(RecvError::Protocol(
            "hello name collides with recv session internals (recv.db / f*.part)",
        ));
    }
    Ok(())
}
```

   ingest 接线点：session.rs `let hello = decode_hello(&payload).map_err(|e| RecvError::Protocol(protocol_str(&e)))?;` 行之后、`// 调用方会话期望校验先于一切落盘动作` 注释块之前，插入：

```rust
    // 会话内部件冲突名拒则（SEC-01）：先于 hint 校验与一切落盘动作（不建库不碰状态面）
    validate_hello_names(&hello.files)?;
```

3. **GREEN**：`cargo test -p aerofold-recv 2>&1 | tail -5` 全绿。
4. **提交 c3**：`git add crates/aerofold-recv/src/session.rs && git commit -m "fix(SEC-01): recv 会话内部件冲突名拒则——recv.db 家族/f{数字}.part 大小写不敏感，HELLO ingest 先于落盘"`。

**Interfaces**
- Consumes：`HelloFile`（wire）、`RecvError::Protocol`（矩阵行 7）、`hello.files`（ingest 现场）。
- Produces：`validate_hello_names`（矩阵行 3）、`is_session_internal_name`（矩阵行 4）。

**验证期望**
- `cargo test -p aerofold-recv 2>&1 | tail -5` 含 `test result: ok.` 且 FAILED=0；
- `grep -n "validate_hello_names(&hello.files)?;" crates/aerofold-recv/src/session.rs` 恰 1 行。

### T4：send manifest 镜像同步（同判同源）

画像: 性质=修bug; 难度=机械; 领域词=[manifest 镜像, name_is_windows_device, 发送端校验]
技能消费: test-driven-development + rust-testing + flash-model-code-discipline(纪律3 模式复用先读谓词实现)

**步骤**

1. **RED 测试**（crates/aerofold-send/src/manifest.rs 测试 mod 追加——零 fs 依赖手法同既有 255B 用例：名字检查先于 metadata，路径无需真实存在；accept 边界期望 `Err(SendError::Io(_))` 证明越过名字门）：

```rust
/// SEC-01 镜像同步（wire validate_name 同判同源扩展集）：禁用字符/控制符/尾随点空格/
/// 保留设备名建清单期 fail-fast；COM10/CJK/前导点边界不误伤（越过名字门 = Io NotFound）。
#[test]
fn build_manifest_name_windows_safety_mirror() {
    let rej = |n: &str, msg: &'static str| assert!(
        matches!(build_manifest(&[PathBuf::from(n)], 8_388_608), Err(SendError::Protocol(m)) if m == msg),
        "{n:?} 应拒为 {msg}"
    );
    // 冒号用例必须用 "ab:cd.txt" 而非 "C:evil.dll"：Windows 上 file_name() 会剥掉单字母
    // 盘符前缀（"C:evil.dll" → "evil.dll"），冒号根本到不了名字门 → 实现后仍 Io = 永久假 RED；
    // 双字母主干不成盘符前缀，两平台 file_name 均保留完整串。盘符前缀拒则由 wire 层
    // 字符串级用例钉死（T1 向量 hello-name-drive-colon + 单测 rej("C:evil.dll")，不径 Path 解析）。
    rej("ab:cd.txt", "BadManifest: file name contains Windows-forbidden or control char (C-3)");
    rej("a*b.txt", "BadManifest: file name contains Windows-forbidden or control char (C-3)");
    rej("a\u{1}b", "BadManifest: file name contains Windows-forbidden or control char (C-3)");
    rej("evil.", "BadManifest: file name ends with dot or space (C-3)");
    rej("evil ", "BadManifest: file name ends with dot or space (C-3)");
    rej("CON", "BadManifest: file name is a Windows reserved device name (C-3)");
    rej("con.txt", "BadManifest: file name is a Windows reserved device name (C-3)");
    for good in ["COM10.txt", "报告.txt", ".env.local", "contact.txt"] {
        assert!(
            matches!(build_manifest(&[PathBuf::from(good)], 8_388_608), Err(SendError::Io(_))),
            "{good:?} 应越过名字门（Err=Io NotFound）"
        );
    }
}
```

   `cargo test -p aerofold-send build_manifest_name_windows_safety_mirror 2>&1 | tail -8` 期望**恰一处**断言失败 `"ab:cd.txt" 应拒为 BadManifest: ...`（rej 闭包首个用例即 panic 停；现码 7 条 rej 全越过名字门变 Io，首败即证 RED——彩排一.2 修正）。**摘录进 ledger**。
2. **实现**（文件头 use 区在 `use crate::error::SendError;` 之后新增独立行 `use aerofold_wire::transfer::name_is_windows_device;`——已核实：manifest.rs 现无 aerofold_wire 引用可并入（use 区 = std×4 + SendError），`aerofold-send/Cargo.toml` 已有 `aerofold-wire = { path = "../aerofold-wire" }` 依赖，G4 零新增成立。插入点逐字锚（已核 manifest.rs:78-84，彩排二.7 显化）：上界 = 分隔符/NUL 检查块（其 return 串为 `"BadManifest: file name contains path separator or NUL"`）的收尾 `        }`，下界 = 行 `        // size/mtime 快照：建清单时刻的源状态（C-9 重传源变判定的基准键）`——三段检查插在两者之间的 `for` 循环体内，`name: &str` 已在作用域）：

```rust
        // C-3 镜像判定（wire validate_name 同判同源，SEC-01 扩展集）：Windows 禁用字符
        // 与 C0 控制符——POSIX 发送端文件系统可造出此类名字，Windows 接收端落盘必炸，
        // 建清单期 fail-fast 优于对端会话期拒收
        if name
            .bytes()
            .any(|b| matches!(b, b':' | b'<' | b'>' | b'"' | b'|' | b'?' | b'*') || b < 0x20)
        {
            return Err(SendError::Protocol(
                "BadManifest: file name contains Windows-forbidden or control char (C-3)",
            ));
        }
        if name.ends_with('.') || name.ends_with(' ') {
            return Err(SendError::Protocol(
                "BadManifest: file name ends with dot or space (C-3)",
            ));
        }
        // 保留设备名共享谓词（wire 导出同源，防双副本漂移）
        if name_is_windows_device(name) {
            return Err(SendError::Protocol(
                "BadManifest: file name is a Windows reserved device name (C-3)",
            ));
        }
```

3. **GREEN + 镜像对账**：`cargo test -p aerofold-send 2>&1 | tail -5` 全绿；`cargo test -p aerofold-wire 2>&1 | tail -3` 仍全绿（谓词导出未破 wire 面）。
4. **提交 c4**：`git add crates/aerofold-send/src/manifest.rs && git commit -m "fix(SEC-01): send manifest 镜像同步 wire 拒则扩展集——禁用字符/尾随点空格/保留名（name_is_windows_device 同源消费）"`。

**Interfaces**
- Consumes：`pub fn name_is_windows_device`（矩阵行 2，T1 产出）；`SendError::Protocol`（矩阵行 7）；既有 `pub fn build_manifest(paths: &[PathBuf], chunk_size: u32) -> Result<Vec<FileEntry>, SendError>`（manifest.rs:38 已核，本任务不改签名；测试第二参 `8_388_608` 在 u32 域内——彩排三.4 补定义）。
- Produces：镜像扩展后名字门（无新签名）。

**验证期望**
- `cargo test -p aerofold-send 2>&1 | tail -5` 含 `test result: ok.` 且 FAILED=0；
- `grep -n "name_is_windows_device" crates/aerofold-send/src/manifest.rs` ≥ 2 行（use + 调用点）。

## 单元收口验证（全部任务完成后，单元 gate 证据源）

0. **开工前置**（T1 动手前第一件事）：`git rev-parse HEAD` 记入 ledger 为 `BASE`（本单元起点 commit——收口 diff 基线取它而非 main：直提 main 工作流下 `main...HEAD` 随每个 commit 落地恒空失真，learnings u-m2-08 形态④）；同时 `git status --porcelain` 确认无本单元外脏文件（有则先分流处置，禁混入 c1-c4——彩排二.6 显化；本单元工作流 = 直提 main，routing Ruling① 已折叠）。
1. `cargo test --workspace 2>&1 | grep -c "FAILED"` = 0；`cargo test --workspace 2>&1 | grep "test result:" | grep -cv "ok\."` = 0。
2. `cargo clippy --workspace --all-targets -- -D warnings 2>&1 | tail -3` 无 warning/error（DEBT-01 恢复的三闸口径）。
3. `cargo fmt --check --all 2>&1 | head -3` 无 diff 输出。
4. `git diff --stat "$BASE"..HEAD` 触碰文件 ⊆ G1 白名单（数据面铁律：server/、tools/、client/ 零改动）。
5. gate 证据文件 `.campaign/evidence/sec-ui-hardening/s01-filename-traversal.md` 落盘（先 `mkdir -p .campaign/evidence/sec-ui-hardening/`）：四处 RED 摘录（自 ledger 汇总）、GREEN 验证输出、commit 清单、收口步骤 1-4 全部命令输出。**只落盘不提交**——.campaign 永不入 git（红线），故不触步骤 4 的 G1 白名单闸（彩排二.2 显化）。

## 风险登记

| # | 触发条件 | 爆炸半径 | 可逆性 | 处置 |
|---|---|---|---|---|
| R1 | 向量先行后 runner 以「未登记变体断言」panic（非预期 RED 形态） | T1 RED 证据形态失真 | 可逆 | 修：T1 步骤 2/3 登记先于 RED 跑（已内建步骤序） |
| R2 | Windows 机跑盘符前缀名物理 RED | 现码把 .part rename 出会话目录=游离文件 | 半不可逆（需手工清） | 防：D5 裁定——盘符用例只做 GREEN 期断言（cfg(windows)），RED 锚只用 `..` |
| R3 | 拒则误伤合法名（CJK/前导点/COM10/contact/console/255B） | 正常文件传不了=产品事故 | 可逆 | 防：3 accept 向量 + wire 边界单测 + T4 accept 边界三重钉 |
| R4 | 计数注释/锚漏同步任一处（transfer.rs:4/runner 注释/recv_loop/契约页 C-14） | 测试红或契约漂移 | 可逆 | 修：T1 验证期望含残留 grep=0 + 计数实测=17/40 |
| R5 | `recv.db-` 前缀拒则误拒合法名（如 `recv.db-backup`） | 极端罕见名会话被拒 | 可逆 | 接受（挂起项带触发器：真用户碰撞报告时收窄为 -wal/-shm/-journal 精确族） |
| R6 | Linux 发送端发 `recv.db` 名 → 收端拒整个会话（互操作不对称） | 单会话失败，用户可改名重发 | 可逆 | 接受（挂起项带触发器：真实碰撞报告时议 send 镜像；契约页 C-3 已注明收端拒则） |
| R7 | verify_file 存在性检查 join（session.rs:323-326）不设闸被质疑 | 存在性 stat 出目录（信息面非写面） | — | 接受：rename 写面全走 finalize 已设闸；存在性检查由 wire+finalize 双闸覆盖，不重复设闸防恢复分支误判 |

## 技能消费裁定（工序 4 彩排后编排者回写，2026-10-02）

彩排回收检查：Phase 1 零组件名泄漏（G8 时序隔离 ✓）；建议表覆盖 T1-T4+收口全任务 ✓；全局清单来源建议均附 description 摘录 ✓；弃用建议两条均带理由 ✓；预分配席位对会话 Agent 在场清单核存在性 ✓（plan 审查槽=caliber:plan-reviewer、编码执行=caliber:coder、收口审查=caliber:code-reviewer 三席全在场，无需 2b 兜底链）。

| 组件 | 裁定 | 适用面 | 理由 |
|---|---|---|---|
| executing-plans | **采用** | 全任务执行框架（逐任务按步、验证即跑、阻塞即停不猜） | 彩排建议采纳；偏离备案：其 worktree 隔离/finishing-a-development-branch 子步被「直提 main + routing Ruling① 用户 DAG 全量批准」显式取代，不消费 |
| test-driven-development | **采用** | T1-T4 RED→GREEN 纪律；其 Verify RED「失败消息=预期形态」即各任务 RED 形态钉 | 与 G2 同构，彩排建议采纳 |
| verification-before-completion | **采用** | 各任务验证期望段 + 收口步骤 1-5 取证（evidence before assertions） | 彩排建议采纳；其 Red-Green 取证模式 = G2 RED 摘录的机制化 |
| code-review | **采用** | 收口 `BASE..HEAD` 双轴审查：Standards 轴=G1-G7/CONVENTIONS G8/G2；Spec 轴=道层条款+失败的形状+Review Focus 1-5 | ML 收尾钦定；fixed point=BASE 与收口步骤 0/4 同构（彩排建议采纳） |
| rust-testing | **采用（带约束）** | T1-T4 测试写法（matches! 变体断言/测试助手复用/占位 stub→真 RED 形态） | 彩排建议采纳；约束：其 rstest/proptest/mockall/criterion 模式违 G4 零新增依赖，禁用 |
| rust-patterns | **采用（备案级）** | 仅当逐字代码编译/clippy 需适配时（let-else/matches! 惯写法） | plan 已给逐字实现，正常路径不消费；禁引入 thiserror/anyhow（G4/G5） |
| flash-model-code-discipline | **采用** | T1-T4 全部编辑动作（纪律 1/3/4/5/6：读验改/模式复用先读实现/即时验证/两层唯一上下文/失败重读重试） | 主会话自执行按组件例外条款直接遵守正文；若 dispatch 编码 subagent 则注入 |
| security-review | **弃用** | — | 彩排弃用建议采纳：其 §2「Whitelist validation (not blacklist)」指引与 D1 已折叠冻结的定向拒则轨直接冲突，注入即引分歧；攻击面核对已由 Review Focus 1-5+R1-R7 内建；其余 checklist（SQLi/XSS/CSRF/secrets/限流）与本单元零交集 |
| rust-review | **弃用** | — | 彩排弃用建议采纳：自动闸四命令与收口步骤 1-3 逐字重合零增量；本体为 ECC rust-reviewer agent 调用命令，本环境无可装配；cargo audit 超 G4 授权面；review stage 由 code-review 双轴承接 |
