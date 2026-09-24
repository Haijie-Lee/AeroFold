# U-M2-04 diag NAT 分类（RFC 5780-lite 三维判据）plan

> 状态：v1 初稿（工序 2 制坯，待工序 3 双声部）；L 级；引擎=coding-forge
> 对齐快照来源：.caliber/exec/2026-09-25-u-m2-04-nat-classify/stage1-alignment.md（含挑战轨对照表）

## §0 对齐快照（五段）

**目标重推**：在既有 stunobs UDP 观测面（单公网 IP、双端口 3478/3479、Binding 子集响应器）上扩展 RFC 4787/5780-lite 行为发现，使 Go 探针对客户端 NAT 产出三维分类并映射为既有 `nat_type` 五值闭集（nat1|nat2|nat3|nat4|unknown），经既有 diag 面提交/暴露；结果三态，禁静默误标。
**道层条款**：价值排序=分类可执行性（喂打洞预判）>规范完整性（lite）>实现复杂度；不可妥协=单公网 IP 硬约束、不破坏 U-M2-03 Binding 子集语义与向量、落既有 diag 契约面、G4 脱敏；失败的形状=误分类（EIM 判成对称→放弃可行打洞）、不确定被静默标成某类。
**开放决策点+方案选定记录**：双轨收敛选定 **CHANGE-PORT-lite**（仅认 change-port 位，从兄弟口回包）；挑战案修正 filtering 维诚实枚举（单 IP 只能判 non-port-dependent vs port-dependent，EIF/ADF 不可分）；主案保留分配维（parity/随机）；对照表五条裁定详见 stage1-alignment.md。
**挂起项（带触发器）**：①对等客户端互当第二观测点（U-M2-05 需更细分型时）；②hairpin 可选观测（U-M2-07 验收矩阵需要时）；③ADM/ADPM、EIF/ADF 全分型（获得第二公网 IP 时）；④OTHER-ADDRESS 属性（真客户端需要显式备口通告时——lite 判定靠回包源端口可观测，无需此属性）。
**前提清单**：①CHANGE-REQUEST=0x0003、change-IP 位=0x04、change-port 位=0x02——**T0 实现前以 RFC 5780 §4 原文复核，不符即停下上报（铁律 7）**；②ECS 单公网 IP 恒定；③per-源 IP 限流对全部扩展报文同样生效；④diag 契约字段增补为 MINOR 兼容（客户端忽略未知字段纪律，契约 §0）。

**制坯期自纠（勘误 stage1 稿）**：mapping 维单 IP 双端口语义按 RFC 4787 修正——同地址不同端口下映射端口变化 ⟹ **端口依赖映射（ADPM 族）**；端口稳定 ⟹ **非端口依赖映射（EIM|ADM 合并，ADM 跨地址不可分）**。stage1 稿「EIM vs 地址依赖」方向性表述作废，以本节为准。

## §1 Global Constraints

- G2 零新增 Go 依赖（CONVENTIONS）；G7 `go test -race -count=1 ./...` 全绿是门槛。
- G4：票据/payload 不入日志；stunobs 对端 IP 不入结构化日志（延续 T4 纪律）。
- 向量纪律：新向量 `wire/vectors/nat_discovery.json` 对齐 stun_binding.json 六键 schema（可选扩 `alt_response` 键）；**Go-only**（Rust wire 不消费 stunobs 向量——与 stun_binding.json 同例，plan 显式声明）。既有 `wire/vectors/stun_binding.json` 零改动、既有测试零回归。
- T4 契约延续：Serve「不代关 conn、只回源写」；codec.go 冻结面最小触碰（新逻辑进新文件 discovery.go）。
- 构建/测试缓存 F:\workspaces\AeroFold\.gotmp\（GOCACHE=F:/workspaces/AeroFold/.gotmp/.gocache）；禁写 C 盘。
- git：单元分支小步提交、显式路径、不 push 主线；不碰 .campaign/.caliber/。
- INDEX 扫描：命中 cgnat-direct-path（§6 L1=本单元产品化对象）、relay-integration-false-greens（真栈测试纪律）、u-m2-03-lessons（计数 stub 盲区/V6 口径）三篇已读全文并落措施（见 Review Focus 与风险表）。doc_graph.py 本工程不存在，涟漪核对以手工锚核替代（C7/C10/D17 契约面锚=contract-v1.md §3.9/§4.2 已在 §3 契约矩阵）。
- 登记表：docs/known-issues.md 与 docs/TODO.md 存在性——选材期未读，T0 前执行者检查一次，open 项同域（diag/NAT）才消化，否则留一行「无同域项」。

## §2 Review Focus（审查者五条）

1. **位掩码反转**：change-IP=0x04 / change-port=0x02 若颠倒，分类全错——T0 金样向量 Python `struct` 独立编码互证钉死。
2. **判定矩阵错位**：三维枚举→nat_type 映射若与 §3 矩阵表不一致即错——T4 表驱动全枚举（27 组合）钉死。
3. **viaAlt 双闸**：viaAlt=true 且 alt=nil 时必须落 drop，不得回主口（会污染判定）——T2 专测。
4. **respond_alt 枚举漂移**：obs help 文本/常量/测试哨兵三处同步——T2 名称哨兵测试。
5. **单口退化静默**：单口部署下 plain Serve 对 CHANGE-REQUEST 回同口响应（探针须判「服务器不支持」而非误判过滤维）——T3 退化用例 + T4 探针判读用例。

## §3 契约矩阵

### 3.1 三维枚举与判定矩阵（判断前置——本表为唯一权威）

| 维 | 枚举（探针输出值） | 判定方法 |
|---|---|---|
| MAPPING | `stable` \| `port_dependent` \| `unavailable` | 同 socket 对双口各发 5 次普通 Binding（间隔 ≥100ms）：全部 XOR-MAPPED 端口相等→stable；出现任一差异→port_dependent；零响应→unavailable |
| FILTERING | `non_port_dependent` \| `port_dependent` \| `unavailable` | 同 socket 发 CHANGE-PORT 请求至主口：收到**源端口=备口**的响应→non_port_dependent；超时（1s×3 次）但普通 Binding 仍可达→port_dependent；两者皆败→unavailable |
| ALLOCATION | `parity_preserved` \| `random` \| `unavailable` | MAPPING 维 10 个样本端口：全偶或全奇→parity_preserved；奇偶混杂→random；样本<5→unavailable |

| MAPPING | FILTERING | nat_type | detail 备注 |
|---|---|---|---|
| port_dependent | （任意） | `nat4` | 对称族；filtering/allocation 进 detail |
| stable | non_port_dependent | `nat2` | nat1\|nat2 单 IP 不可分，保守取 nat2 |
| stable | port_dependent | `nat3` | 端口受限锥 |
| stable | unavailable | `unknown` | detail=filtering_unavailable |
| unavailable | （任意） | `unknown` | detail=mapping_unavailable |
| stable | non_port_dependent | `nat2`（同上） | ALLOCATION 任何值不改变 nat_type，只进 detail |

detail 字符串格式（探针 DETAIL 行，分号分隔键值）：`mapping=<v>;filtering=<v>;allocation=<v>;parity_note=<n偶m奇>;samples=<k>`。

### 3.2 函数/常量签名（各任务 Interfaces 逐字一致）

| 符号 | 定义 | 消费方 |
|---|---|---|
| `const attrChangeRequest = 0x0003` | stunobs/discovery.go（未导出） | T1 内部 |
| `const changeIPFlag = 0x04` / `const changePortFlag = 0x02` | stunobs/discovery.go（未导出） | T1 |
| `type HandlerV2 func(packet []byte, srcIP net.IP, srcPort int) (resp []byte, viaAlt bool, ok bool)` | stunobs/discovery.go（导出） | T2 ServeAlt、T3 装配 |
| `func ProcessRequestDiscovery(b []byte, srcIP net.IP, srcPort int) (resp []byte, viaAlt bool, ok bool)` | stunobs/discovery.go（导出）；判定序=报头闸→结构闸→IPv4 源闸（复用 IsBindingRequest/validAttrs）→CHANGE-REQUEST 解析：无属性→普通响应 viaAlt=false；changePort&&!changeIP→MappedAddress 同内容 viaAlt=true；changeIP 参与（含双位）→(nil,false,false)=decline | T2/T3/T4 |
| `func ServeAlt(conn net.PacketConn, alt net.PacketConn, h HandlerV2, limiter *RateLimiter, stop <-chan struct{})` | stunobs/discovery.go（导出）；分流序同 Serve（限流→报头→h）；ok&&viaAlt&&alt!=nil→`alt.WriteTo(resp, addr)` 计 `respond_alt`；ok&&viaAlt&&alt==nil→drop；ok&&!viaAlt→conn.WriteTo 计 respond；!ok→malformed（注：h 拒绝=malformed、报头闸败=drop，与 Serve 逐字同源）；h==nil→ProcessRequestDiscovery | T2/T3 |
| `func BuildChangePortRequest(txnID [12]byte) []byte` | stunobs/decode.go 追加（导出）；20B 头+CHANGE-REQUEST 属性（4B 值=0x02，msgLen=8） | T4 探针 |
| `ProcessRequest`/`Serve`/`BuildBindingRequest`/`ParseXORMappedAddress` | **签名与行为零改动**（Serve 内部改为调 ServeAlt 薄包装：`func Serve(conn, h, limiter, stop) { ServeAlt(conn, nil, adaptV2(h), limiter, stop) }`，adaptV2 未导出适配器） | 回归面 |
| obs `stunRequests` result 枚举 | `respond\|drop\|malformed` 扩 `respond_alt`；help 文本同步；常量 `resultRespondAlt = "respond_alt"`（handler.go） | T2 |
| `diag.Snapshot` | 追加字段 `NATType *string`（放末尾，json `nat_type,omitempty`）；SQL SELECT 增列 `nat_type`；`diagSnapshotResponse` 同步 | T5 |
| `stunprobe -scenario classify` | 输出恰 5 行 `NAME=value`：`NAT_TYPE=`、`MAPPING=`、`FILTERING=`、`ALLOCATION=`、`DETAIL=`（DETAIL 键值串见 3.1）；已分类（含 unknown）exit 0；硬网络错误 exit 1；用法错误 exit 2 | T6 实链 |
| `nat_discovery.json` 向量 schema | stun_binding.json 六键 + respond 条可选 `alt_response: true\|false`（缺省 false）；expect 闭集仍 respond\|drop | T0 产、T1 消费 |

### 3.3 判定序列资源常数（探针）

- 映射维：每口 5 发、间隔 100ms（实测值：本地回环，2026-09-25 定）；读超时单发 1s。
- 过滤维：CHANGE-PORT 重试 3 次、每次等 1s。
- 总包数 ≤16/次分类：低于 AEROFOLD_STUN_RATE(10/s)×burst(30) 单 IP 桶容量，限流不触。

## §4 任务块

### T0 契约+向量（文档/机械）
画像: 性质=文档; 难度=机械; 领域词=[RFC5780, 向量, 契约修订, C.12]
步骤：①以 RFC 5780 §4（https://www.rfc-editor.org/rfc/rfc5780）原文复核 CHANGE-REQUEST 属性号=0x0003、change-IP/change-port 位掩码——与 §3.1 不符即停（铁律 7）。②docs/architecture/wire-contract-relay.md C.12 STUN 观测口径段追加 `[MODIFIED 2026-09-25]` 引用块：CHANGE-PORT-lite 口径（filtering 维修订为「可判 non_port_dependent vs port_dependent；EIF/ADF、ADM/ADPM 不可分挂起维持」；mapping 维补「端口稳定=非端口依赖映射(EIM|ADM)，端口变化=ADPM」）；注册 `wire/vectors/nat_discovery.json`；注明 alt 回包仍只回源、限流不变量。③docs/api/contract-v1.md §3.9 GET `/diag/checks/{id}` 载荷加 `nat_type`（既有五值闭集；MINOR 兼容注明），页脚追加一行修订记录（REVISION 线：U-M2-04）。④Python `struct` 独立编码生成 `wire/vectors/nat_discovery.json` 五条：change-port-ok（respond, alt_response=true）、change-ip-only（drop）、change-both（drop）、plain-binding-regression（respond, alt_response=false）、change-port-bad-attrlen（drop）；request_hex/response_hex 用 Python 编码后与 Go 实现互证（T1 消费断言）；**既有 stun_binding.json 零改动**。⑤检查 docs/known-issues.md 与 docs/TODO.md 同域 open 项（diag/NAT）——有则本任务消化或转风险行，无则在 plan 勘误表留一行。
验证期望：`test -f wire/vectors/nat_discovery.json && python -c "import json;d=json.load(open('wire/vectors/nat_discovery.json'));print(len(d))"` 输出 `5`；`grep -c "MODIFIED 2026-09-25" docs/architecture/wire-contract-relay.md` ≥1；`grep -c "nat_type" docs/api/contract-v1.md` ≥3（§3.9 行+修订注+既有）；RFC 复核结论一行写入本任务完成注释（ compliant/not compliant）。
Interfaces: Produces C.12 修订、nat_discovery.json（T1 消费）、契约 §3.9 增列。

### T1 stunobs discovery.go（新增/集成）
画像: 性质=新增; 难度=集成; 领域词=[STUN 编解码, RFC5780, TDD, 表驱动]
步骤：新文件 server/internal/stunobs/discovery.go：按 §3.2 实现 attrChangeRequest/changeIPFlag/changePortFlag、HandlerV2、ProcessRequestDiscovery（解析走 validAttrs 已保证 TLV 骨架后，自行走查定位 0x0003 属性读 4B 值；属性缺失→普通路径）。decode.go 追加 BuildChangePortRequest（「探针侧禁止二次声明协议常量」头注延续——位掩码从 discovery.go 引用或导出未导出常量的包内引用均可，跨文件同包合法）。discovery_test.go：表驱动用例消费 wire/vectors/nat_discovery.json 五条（读文件逐条：ProcessRequestDiscovery 断言 resp/viaAlt/ok 与 expect+alt_response 一致；hex 断言逐字节）+ 手工用例：change-ip-only→decline、双位→decline、无属性普通包→与 ProcessRequest 输出逐字节相等（零回归锚）。
验证期望：`go test -race -count=1 ./internal/stunobs/` ok 且 `-run TestDiscovery` verbose 全 PASS；既有六向量测试（TestBindingVectors）零改动仍 PASS。
Interfaces: Consumes T0 向量+C.12；Produces ProcessRequestDiscovery/HandlerV2/BuildChangePortRequest（T2/T3/T4 消费）。

### T2 ServeAlt + 计数（新增/集成）
画像: 性质=新增; 难度=集成; 领域词=[UDP lifecycle, 令牌桶, 计数, graceful]
步骤：discovery.go 加 ServeAlt（§3.2 行为逐字；读循环骨架照抄 handler.go Serve：stop→SetReadDeadline→ReadFrom→ErrClosed 退出/Timeout continue/瞬态 warn continue 不记 IP→限流先于解析→报头闸）。handler.go：`resultRespondAlt = "respond_alt"` 常量 + Serve 改薄包装（§3.2 逐字）。obs/metrics_business.go：stunRequests help 文本补 `respond_alt`（自备口回包）语义。测试：handler_test.go 增——①本地双 socket 互指：两 UDP conn 交叉 ServeAlt，发 CHANGE-PORT 断言响应到达且**源端口=兄弟口**、计数 respond_alt=1/respond 不动；②viaAlt+alt=nil：发 CHANGE-PORT 断言无响应、计数 drop=1；③plain Serve 薄包装回归：普通 Binding 行为与计数不变（respond 桶）。obs 测试：名称哨兵扩枚举值。
验证期望：`go test -race -count=1 ./internal/stunobs/ ./internal/obs/` 全 ok；`-run TestServeAlt` verbose ≥3 个具名 PASS；grep 断言 `grep -c "respond_alt" internal/obs/metrics_business.go` ≥1 且 `grep -c "resultRespondAlt" internal/stunobs/handler.go` =1。
Interfaces: Consumes T1；Produces ServeAlt（T3 消费）。

### T3 startSTUN 装配互指（重构/集成）
画像: 性质=重构; 难度=集成; 领域词=[graceful shutdown, 装配, 退化路径]
步骤：cmd/server/main.go startSTUN 重构：先全部 ListenPacket 成功收集 conns slice（单口失败 warn+跳过不变）→ 恰 2 口时：`go stunobs.ServeAlt(conns[0], conns[1], stunobs.ProcessRequestDiscovery, limiter, stop)` 与 `go stunobs.ServeAlt(conns[1], conns[0], …)` 交叉互指；口数≠2 时维持 `go stunobs.Serve(conn, nil, limiter, stop)`（退化路径，Review Focus 5）。停机序不变（close(stop)→逐 conn.Close()，ServeAlt 双触发安全同 Serve）。main_test.go 增退化用例：单口配置下普通 Binding 仍 respond（证明退化路径零回归）；双口配置下 CHANGE-PORT 得兄弟口响应（真装配集成锚）。
验证期望：`go test -race -count=1 ./cmd/server/` ok；`-run TestStartSTUN` ≥2 具名 PASS；`go vet ./...` 干净。
Interfaces: Consumes T2；Produces 生产装配（T6 实链消费）。

### T4 探针 classify 场景（新增/判断）
画像: 性质=新增; 难度=判断; 领域词=[UDP 探针, 判定矩阵, CLI, NAT]
步骤：cmd/stunprobe/main.go 加 `-scenario`（默认 `""`=现行为零改动；`classify`=新序列）。classify 内部纯函数 `classifyVerdict(mapping, filtering, allocation string) (natType string, detail string)`（§3.1 矩阵逐字实现——**表驱动全枚举 27 组合单测**，非法枚举输入→unknown+detail=invalid_input）。序列按 §3.1 判定方法与 §3.3 资源常数：复用 BuildBindingRequest/ParseXORMappedAddress/BuildChangePortRequest；响应源端口用 `conn.RemoteAddr()` 判别（区分兄弟口回包/同口回包/无响应——Review Focus 5：同口回包=「服务器不支持 discovery」→filtering=unavailable+detail=server_unsupported）。stdout 恰 5 行 NAME=value（NAT_TYPE/MAPPING/FILTERING/ALLOCATION/DETAIL，顺序固定）；诊断走 stderr；exit 语义按 §3.2。main_test.go：①classifyVerdict 表驱动 27+非法；②本地回环端到端：in-process 双 socket 跑 ServeAlt（T2 形态）+ classify 序列 → 断言 NAT_TYPE=nat2（回环无 NAT：mapping=stable、filtering=non_port_dependent——真 NAT 路径由矩阵单测覆盖，端到端只验序列与判读管线，learnings 假绿纪律：此锚为管线锚非 NAT 语义锚，风险表 R2 登记）。
验证期望：`go test -race -count=1 ./cmd/stunprobe/` ok；`-run TestClassifyVerdict` 表驱动全 PASS（输出组合数 ≥28）；`-run TestClassifyLoopback` PASS 且 stdout 断言 5 行格式；`go build ./...` ok。
Interfaces: Consumes T1/T2；Produces classify 面向 T6。

### T5 diag nat_type 投影（新增/机械）
画像: 性质=新增; 难度=机械; 领域词=[REST, SQL, 快照, 闭集]
步骤：server/internal/diag/service.go：Snapshot 末尾追加 `NATType *string`（json tag `nat_type,omitempty`——结构体若带 json tag 则同步；若 Snapshot 无 json tag 由 httpapi 层映射则只改 httpapi）；SELECT 列与扫描增 `nat_type`。server/internal/httpapi/diag.go：diagSnapshotResponse 增 `nat_type`。测试：diag service_test 增「Submit 带 NATType=nat2 → Snapshot.NATType 断言 =nat2」「不带→nil」两例；httpapi 集成测试（integration tag）增 GET 快照含 nat_type 断言。
验证期望：`go test -race -count=1 ./internal/diag/` ok（两具名新例 PASS）；`go vet -tags integration ./...` 干净；integration 真跑入 CI（提交后 workflow_dispatch）。
Interfaces: Consumes 既有 SubmitInput.NATType；Produces 快照投影（契约 §3.9 T0 已同步）。

### T6 ECS 实链 + 家宽侧真 NAT 实证（操作/集成）
画像: 性质=操作; 难度=集成; 领域词=[ecs, deploy, 实链, NAT 分类]
步骤：总则同 U-M2-03 T6（ssh 别名 ecs-prod、备份锚 /opt/aerofold/backup-m2c/、compose.override 锁步检查——learnings ②）。①部署（git archive → tar → compose config → up -d --build server → healthz）。②ECS 宿主自测：`ssh ecs-prod 'docker run --rm -v /opt/aerofold:/ao -w /ao/server --network host -e GOPROXY=https://goproxy.cn,direct golang:1.27 go run ./cmd/stunprobe -host 127.0.0.1 -scenario classify'`（U-M2-03 勘误口径：-w /ao/server + --network host；ECS 无 NAT：期望 mapping=stable、filtering=non_port_dependent、NAT_TYPE=nat2——若分类异常即代码缺陷，停下诊断）。③**家宽侧真 NAT 实证**：Windows 开发机 `go run ./cmd/stunprobe -host 203.0.113.10 -scenario classify`（SG 未放行则按 R6 降级：ECS 宿主侧 + 证据注明「公网面待放行」并上报用户）。④回归：默认模式 `stunprobe -host 127.0.0.1 -ports 3478,3479` 两行不变；既有 conformance 复用 U-M2-02 T8⑤ 形态跑一遍全 PASS；G4 `docker compose logs server | grep -c "eyJhbGciOi"` 恰 0。⑤五行实录脱敏入证据。
验证期望：②③各五行逐条对照 §3.1 枚举闭集（grep 每行值 ∈ 闭集）；④conformance 键名级 5 PASS+1 skipped、G4=0；⑤stash 清理探针构建残留（/ao 用毕即清）。
Interfaces: Consumes T3/T4；Produces 证据主体（T7）。

### T7 gate 证据 + 收尾（文档/机械）
画像: 性质=文档; 难度=机械; 领域词=[证据, gate, 收尾]
步骤：写 .campaign/evidence/m2/u04-nat-classify.md：交付面/T6 实链五行（脱敏）/三维+nat_type 判定实录/V1-V8 核销表/C.12+契约修订注记/差异与待办；progress.md 收尾行。
验证期望：`test -f .campaign/evidence/m2/u04-nat-classify.md`；V 核销表八行齐。
Interfaces: Produces gate 证据。

## §5 验证总清单（V1-V8）

- V1 契约冻结：C.12 [MODIFIED 2026-09-25] ≥1 处 + nat_discovery.json 存在且 5 条 + Go 测试消费（T1）；stun_binding.json 零改动（`git diff main -- wire/vectors/stun_binding.json` 为空）。
- V2 discovery 正确性：五向量逐字节 PASS + 普通包与 ProcessRequest 逐字节相等锚（T1）。
- V3 ServeAlt 双闸：viaAlt 兄弟口回包/alt=nil drop/respond_alt 计数三锚（T2）。
- V4 装配：恰 2 口交叉互指 + 单口退化零回归（T3）。
- V5 判定矩阵：27 组合表驱动 + 回环端到端管线锚（T4）。
- V6 实链：ECS 自测五行 + 家宽侧五行（或 R6 降级注记）+ conformance 回归 + G4=0（T6）。
- V7 diag 投影：nat_type 提交→快照读出两向锚 + integration 真跑（CI run 编号入证据）（T5）。
- V8 G7+G2：全模块 -race 绿 + `git diff --stat main -- server/go.mod server/go.sum` 空。

## §6 风险登记

| # | 风险 | 触发 | 半径 | 可逆 | 处置 |
|---|---|---|---|---|---|
| R1 | RFC 位掩码/属性号记忆错误 | T0 | 分类全错 | 可逆 | 原文复核+Python 金样互证；不符即停 |
| R2 | 回环无 NAT → 端到端锚测不了 nat3/nat4 | T4 | 语义锚缺失 | 接受 | 矩阵纯函数全枚举补位；T6 家宽实证真 NAT；证据如实标注管线锚 vs 语义锚 |
| R3 | 家宽 NAT=CGNAT 双层，分类只反映外层行为 | T6 | 判定口径误解 | 接受 | detail 标注「面向本服务」口径（L1 实验同口径） |
| R4 | CHANGE-REQUEST 反射滥用 | 上线后 | 放大攻击 | 可逆 | 不变量=响应只回源地址（仅换源端口）；限流先于解析不豁免；C.12 注记 |
| R5 | 单口/多口退化路径行为漂移 | T3 | 部署面回归 | 可逆 | 退化用例钉死（Review Focus 5） |
| R6 | SG 3478/3479 未放行 | T6 | 家宽侧不可达 | 可逆 | 降级 ECS 宿主侧+证据注明+上报用户（U-M2-03 同款） |
| R7 | 探针重跑撞限流 20 次/60s（被拒也计数） | T6 | 假阴性 | 可逆 | 序列 ≤16 包/次；重跑间隔 >60s（U-M2-03 勘误沿用） |

## §7 技能消费裁定节

（占位——工序 4 彩排后回写。）
