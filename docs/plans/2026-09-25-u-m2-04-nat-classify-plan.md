# U-M2-04 diag NAT 分类（RFC 5780-lite 三维判据）plan

> 状态：v6 执行版（R1 17+R2 14+R3 5+闸口 5+litmus 困惑 30 点全落修；§7 预绑定回写；审计=.caliber/review-logs/2026-09-25-u-m2-04-nat-classify-plan.md）；L 级；引擎=coding-forge
> 对齐快照来源：.caliber/exec/2026-09-25-u-m2-04-nat-classify/stage1-alignment.md（含挑战轨对照表）

## §0 对齐快照（五段）

**目标重推**：在既有 stunobs UDP 观测面（单公网 IP、双端口 3478/3479、Binding 子集响应器）上扩展 RFC 4787/5780-lite 行为发现，使 Go 探针对客户端 NAT 产出三维分类并映射为既有 `nat_type` 五值闭集（nat1|nat2|nat3|nat4|unknown），经既有 diag 面提交/暴露；判定结果三态=维度级判定值/unknown（附 reason）/维度 unavailable（附 reason），禁静默误标。
**道层条款**：价值排序=分类可执行性（喂打洞预判）>规范完整性（lite）>实现复杂度；不可妥协=单公网 IP 硬约束、不破坏 U-M2-03 Binding 子集语义与向量、落既有 diag 契约面、G4 脱敏；失败的形状=误分类（EIM 判成对称→放弃可行打洞）、不确定被静默标成某类。
**开放决策点+方案选定记录**：双轨收敛选定 **CHANGE-PORT-lite**（仅认 change-port 位，从兄弟口回包）；挑战案修正 filtering 维诚实枚举（单 IP 只能判 non-port-dependent vs port-dependent，EIF/ADF 不可分）；主案保留分配维（parity/随机）；对照表五条裁定详见 stage1-alignment.md。**落点勘误（闸口发现 1 闭环）**：快照对照表借鉴行原称「落点以 diag.* 事件族为主」——制坯期经 R3-1 反转为「nat_type 走 diag.checks 快照面，diag.* 事件族不触碰」（diag.completed 为客户端→UI/C 事件，服务端单元不可发），本行即追溯闭环。
**挂起项（带触发器）**：①对等客户端互当第二观测点（U-M2-05 需更细分型时）；②hairpin 可选观测（U-M2-07 验收矩阵需要时）；③ADM/ADPM、EIF/ADF 全分型（获得第二公网 IP 时）；④OTHER-ADDRESS 属性（真客户端需要显式备口通告时——lite 判定靠回包源端口可观测，无需此属性。**收窄出处：制坯期裁定**，快照前提①原含 OTHER-ADDRESS 冻结入向量义务，因 lite 不需要显式备口通告而解除，闸口发现 2 追认）。
**前提清单**：①CHANGE-REQUEST=0x0003、change-IP 位=0x04、change-port 位=0x02——**R2 审查已经 WebFetch rfc-editor 原文预核证实（属性定义在 RFC 5780 §7.2，R2-5），T0 保留形式复核步作双保险**；②ECS 单公网 IP 恒定；③per-源 IP 限流对全部扩展报文同样生效；④diag 契约字段增补为 MINOR 兼容（客户端忽略未知字段纪律，契约 §0）。

**制坯期自纠（勘误 stage1 稿）**：mapping 维单 IP 双端口语义按 RFC 4787 修正——同地址不同端口下映射端口变化 ⟹ **端口依赖映射（ADPM 族）**；端口稳定 ⟹ **非端口依赖映射（EIM|ADM 合并，ADM 跨地址不可分）**。stage1 稿「EIM vs 地址依赖」方向性表述作废，以本节为准。

## §1 Global Constraints

- G2 零新增 Go 依赖（CONVENTIONS）；G7 `go test -race -count=1 ./...` 全绿是门槛。
- G4：票据/payload 不入日志；stunobs 对端 IP 不入结构化日志（延续 T4 纪律）。
- 向量纪律：新向量 `wire/vectors/nat_discovery.json` 对齐 stun_binding.json 六键 schema（可选扩 `alt_response` 键）；**Go-only**（Rust wire 不消费 stunobs 向量——与 stun_binding.json 同例，plan 显式声明）。既有 `wire/vectors/stun_binding.json` 零改动、既有测试零回归。
- T4 契约延续：Serve「不代关 conn、只回源写」；codec.go 冻结面最小触碰（新逻辑进新文件 discovery.go）。
- 构建/测试缓存 F:\workspaces\AeroFold\.gotmp\（GOCACHE=F:/workspaces/AeroFold/.gotmp/.gocache）；禁写 C 盘；首次执行前 `mkdir -p F:/workspaces/AeroFold/.gotmp`（litmus D10）。既有仓库符号（IsBindingRequest/validAttrs/RateLimiter/SubmitInput.NATType/diagSnapshotResponse 等）为名引+执行时实读，选材期已核存在（litmus C7）。
- git：单元分支小步提交、显式路径、不 push 主线；不碰 .campaign/.caliber/。
- INDEX 扫描：命中 cgnat-direct-path（§6 L1=本单元产品化对象）、relay-integration-false-greens（真栈测试纪律）、u-m2-03-lessons（计数 stub 盲区/V6 口径）三篇已读全文并落措施（见 Review Focus 与风险表）。doc_graph.py 本工程不存在，涟漪核对以手工锚核替代——diag 契约面锚=contract-v1.md §3.9（§4.2 diag.* 事件族本单元**不触碰**，分类明细走探针 stdout 与 nat_type 字段）；C7/C10/D17 为 SRS 编号（出处 docs/AeroFold-需求规格 §0.4/§8.2），非本 plan 直接操作对象。
- 登记表：docs/known-issues.md 与 docs/TODO.md 存在性——选材期未读，T0 前执行者检查一次，open 项同域（diag/NAT）才消化，否则留一行「无同域项」。

## §2 Review Focus（审查者五条）

1. **位掩码反转**：change-IP=0x04 / change-port=0x02 若颠倒，分类全错——T0 金样向量 Python `struct` 独立编码互证钉死。
2. **判定矩阵错位**：三维枚举→nat_type 映射若与 §3 矩阵表不一致即错——T4 表驱动全枚举（27 组合）钉死。
3. **fallback 闸**：alt=nil（Serve 薄包装/单口退化）时 CHANGE-PORT 请求获得**同口回落响应**（计 respond 非 respond_alt）——探针据此判 server_unsupported 而非超时误判（R1-B1 裁定：drop 会造成 nat3 静默误分类）——T2 专测。
4. **respond_alt 枚举漂移**：obs help 文本/常量/测试哨兵三处同步——T2 名称哨兵测试。
5. **单口退化同口回落**：单口部署下 plain Serve 对 CHANGE-REQUEST 回同口响应（探针判 server_unsupported）——T3 退化用例 + T4 探针判读用例。

## §3 契约矩阵

### 3.1 三维枚举与判定矩阵（判断前置——本表为唯一权威）

| 维 | 枚举（探针输出值） | 判定方法 |
|---|---|---|
| MAPPING | `stable` \| `port_dependent` \| `unavailable` | 同 socket 对双口各发 5 次普通 Binding（间隔 ≥100ms）。**判定序（R2-2，按序短路）**：①任一口有效样本 <3→unavailable；②样本间出现任一端口差异→port_dependent；③全部相等→stable（R1-F8 门槛先决：防丢包整批静默误标） |
| FILTERING | `non_port_dependent` \| `port_dependent` \| `unavailable` | 同 socket 发 CHANGE-PORT 请求至主口（1s×3 次）：收到**源端口=备口**的响应→non_port_dependent（来源 alt_ok）；收到**源端口=主口**的响应→服务器不支持 discovery（来源 server_unsupported，判 unavailable）；超时后向主口**现发 1 次普通 Binding（1s 超时）判可达**（R2-9）：可达→port_dependent（来源 timeout），不可达→unavailable（来源 both_failed） |
| ALLOCATION | `parity_preserved` \| `random` \| `unavailable` | MAPPING 维 10 个样本端口：全偶或全奇→parity_preserved；奇偶混杂→random；有效样本<5→unavailable |

| MAPPING | FILTERING | nat_type | reason |
|---|---|---|---|
| port_dependent | （任意） | `nat4` | ok |
| stable | non_port_dependent | `nat2` | ok（nat1\|nat2 单 IP 不可分，保守取 nat2） |
| stable | port_dependent | `nat3` | ok |
| stable | unavailable | `unknown` | 来源=同口回落→`server_unsupported`；来源=both_failed→`filtering_unavailable`（R2-1：reason 由 classifyVerdict 第 4 入参 filterSource 决定，见 §3.3） |
| unavailable | （任意） | `unknown` | mapping_unavailable |

reason 闭集（唯一权威）：`ok \| mapping_unavailable \| filtering_unavailable \| server_unsupported \| invalid_input`。ALLOCATION 任何值不改变 nat_type，只进 DETAIL。

### 3.2 DETAIL 行模板（唯一权威）

`DETAIL=mapping=<v>;filtering=<v>;allocation=<v>;parity_note=<n偶m奇>;samples=<k>;reason=<code>`

- 恰 **6 键**（R2-3：勿臆造第 7 键）；`<v>` 取 §3.1 各维枚举值；`<code>` ∈ reason 闭集；`n偶m奇` 形如 `6偶4奇`（allocation=unavailable 时填 `0偶0奇`，B-R2-4）；`<k>`=有效样本数（mapping 双口合计，≤10）。
- 探针判据（T6）：NAT_TYPE/MAPPING/FILTERING/ALLOCATION 四行值 ∈ 对应闭集；DETAIL 行**六键**齐备且 reason ∈ 闭集（模板正则可判定）。

### 3.3 函数/常量签名（各任务 Interfaces 逐字一致）

| 符号 | 定义 | 消费方 |
|---|---|---|
| `const attrChangeRequest = 0x0003` | stunobs/discovery.go（未导出） | T1 内部 |
| `const changeIPFlag = 0x04` / `const changePortFlag = 0x02` | stunobs/discovery.go（未导出） | T1 |
| `type HandlerV2 func(packet []byte, srcIP net.IP, srcPort int) (resp []byte, viaAlt bool, ok bool)` | stunobs/discovery.go（导出） | T2 ServeAlt、T3 装配 |
| `func ProcessRequestDiscovery(b []byte, srcIP net.IP, srcPort int) (resp []byte, viaAlt bool, ok bool)` | stunobs/discovery.go（导出）；判定序=报头闸→结构闸→IPv4 源闸（复用 IsBindingRequest/validAttrs）→CHANGE-REQUEST 解析（TLV 走查定位 0x0003，**attrLen≠4→decline（闸口发现 3）**，读 4B 值，值先按 0x06 掩码再判——保留位按 RFC 5780 忽略，R3-3）：属性缺失**或掩码后=0→委托既有 ProcessRequest 产出普通响应 viaAlt=false**（逐字节相等锚因此天然成立，litmus D7；R1-F9）；changePort&&!changeIP→响应=与普通响应**逐字节相同**（XOR-MAPPED-ADDRESS 单属性，不加不减任何属性；viaAlt 仅改发送 socket 不改内容——litmus B2 裁定）viaAlt=true；changeIP 参与（含双位）→(nil,false,false)=decline | T2/T3/T4 |
| `func ServeAlt(conn net.PacketConn, alt net.PacketConn, h HandlerV2, limiter *RateLimiter, stop <-chan struct{})` | stunobs/discovery.go（导出）；分流序同 Serve（限流→报头→h）；ok&&viaAlt&&alt!=nil→`alt.WriteTo(resp, addr)` 计 `respond_alt`；**ok&&viaAlt&&alt==nil→同口回落 `conn.WriteTo(resp, addr)` 计 respond**（R1-B1 裁定：探针据源端口判 server_unsupported，禁 drop——drop 会使探针超时误判 nat3）；ok&&!viaAlt→conn.WriteTo 计 respond；!ok→malformed（decline 亦落 malformed 桶——与既有「h 拒=malformed」同源；向量 expect=drop 表单元级无响应）；h==nil→ProcessRequestDiscovery | T2/T3 |
| `func Serve(conn, h, limiter, stop)` | 薄包装：`ServeAlt(conn, nil, adaptV2(h), limiter, stop)`；**adaptV2(nil) 必须返回 nil**（h==nil 直传，命中 ServeAlt 兜底——R1-F7） | 回归面 |
| `func BuildChangePortRequest(txnID [12]byte) []byte` | stunobs/decode.go 追加（导出）；20B 头+CHANGE-REQUEST 属性（4B 值=0x02，msgLen=8） | T4 探针 |
| `ProcessRequest`/`Serve`/`BuildBindingRequest`/`ParseXORMappedAddress` | **签名与行为零改动**（Serve 改薄包装，见上行） | 回归面 |
| `func adaptV2(h Handler) HandlerV2` | stunobs/discovery.go 未导出（litmus C1 补定义）：h==nil→返回 nil；否则包装 `func(p []byte, ip net.IP, port int) ([]byte, bool, bool) { r, ok := h(p, ip, port); return r, false, ok }` | T2 |
| obs `stunRequests` result 枚举 | `respond\|drop\|malformed` 扩 `respond_alt`；help 文本同步；常量 `resultRespondAlt = "respond_alt"`（handler.go） | T2 |
| `diag.Snapshot` | 末尾追加 `NATType *string`（**无 json tag**——Snapshot 实测无任何 tag，R1-F11）；SQL SELECT 增列 `nat_type`；`diagSnapshotResponse` 追加 `NATType *string` + tag `json:"nat_type"`（nil→null，与 recommended_path 同形）；**写路径已存在**（SubmitInput.NATType→既有列写入），本任务仅补读投影 | T5 |
| `stunprobe -scenario classify` | 输出恰 5 行 `NAME=value`：`NAT_TYPE=`、`MAPPING=`、`FILTERING=`、`ALLOCATION=`、`DETAIL=`（顺序固定；DETAIL=§3.2 模板）；**exit 语义（R2-8）**：已分类（含 unknown）exit 0；exit 1=本机资源失败（DNS 解析失败/ListenPacket 失败——对端不可达不走此分支，一律矩阵→unknown→exit 0；listen 步抽包内可注入变量，测试注入 error stub——litmus B7）；`-scenario classify` 且 `-ports` 解析出端口数≠2→exit 2；**classify 时 `-ports` 缺省值=`3478,3479`（既有 flag 默认即此值，classify 不改写 flag 默认——实现零特殊分支，litmus B8；第 1 口=主口、第 2 口=备口）——T6②③ 命令省略 `-ports` 即用此缺省（B-R3-1）**；**classify 序列钉死非连接 socket：net.ListenPacket + WriteTo 双口 + ReadFrom，以 ReadFrom 返回源 addr 判响应源端口；禁止 Dial 连接式形态（OS 源过滤会吃掉兄弟口回包，R1-F1/B2）** | T6 实链 |
| `nat_discovery.json` 向量 schema | stun_binding.json 六键 + respond 条可选 `alt_response: true\|false`（缺省 false）；expect 闭集仍 respond\|drop；drop 条 response_hex=null（沿用 stun_binding.json 惯例，litmus B4）；drop=单元级无响应，obs 计数层 decline 落 malformed——分层语义（R1-F10/B3） | T0 产、T1 消费 |
| `classifyVerdict(mapping, filtering, allocation, filterSource string) (natType string, reason string)` | cmd/stunprobe 包内纯函数（探针判读核心，R2-1：第 4 入参 filterSource ∈ `alt_ok\|timeout\|server_unsupported\|both_failed`——filtering 判定来源，(stable,unavailable) 行的 reason 由它决定，见 §3.1 矩阵；非法输入→`unknown`+`invalid_input`，R2-7；表驱动非 (stable,unavailable) 组合的 filterSource 取 canonical 配对：non_port_dependent→alt_ok、port_dependent→timeout、mapping=unavailable 行→both_failed——litmus B5 | T4 |

### 3.4 判定序列资源常数（探针）

- 映射维：每口 5 发、间隔 100ms（实测值：本地回环，2026-09-25 定）；读超时单发 1s。
- 过滤维：CHANGE-PORT 重试 3 次、每次等 1s。
- 总包数 ≤16/次分类：低于 AEROFOLD_STUN_RATE(10/s)×burst(30) 单 IP 桶容量，限流不触。

## §4 任务块

> **运行上下文（R1-F13）**：全部 go 命令 cwd=`F:\workspaces\AeroFold\server`，且执行前 `export GOCACHE=F:/workspaces/AeroFold/.gotmp/.gocache GOTMPDIR=F:/workspaces/AeroFold/.gotmp`（禁写 C 盘）；任务块内验证性 grep 等杂项命令 cwd 同 go 命令（R2/B-R2-5）；文档/git/向量命令 cwd=仓库根 `F:\workspaces\AeroFold`。任务块内模块内路径不带 `server/` 前缀，跨区路径带。

### T0 契约+向量（文档/机械）
画像: 性质=文档; 难度=机械; 领域词=[RFC5780, 向量, 契约修订, C.12]
技能消费: [contract-first]
步骤：①以 RFC 5780 原文复核 CHANGE-REQUEST 属性号=0x0003、change-IP/change-port 位掩码（**属性定义在 §7.2 New Attributes，R2-5**；§4 为发现流程背景——R2 审查已 WebFetch 预核证实 0x0003/0x04/0x02，本步为双保险形式复核，不符即停止执行并上报——caliber 铁律 7，语义就地自足）。②docs/architecture/wire-contract-relay.md C.12 STUN 观测口径段追加 `[MODIFIED 2026-09-25]` 引用块：CHANGE-PORT-lite 口径（filtering 维修订为「可判 non_port_dependent vs port_dependent；EIF/ADF、ADM/ADPM 不可分挂起维持」；mapping 维补「端口稳定=非端口依赖映射(EIM|ADM)，端口变化=ADPM」）；注册 `wire/vectors/nat_discovery.json`；注明 alt 回包仍只回源、限流不变量。③docs/api/contract-v1.md §3.9 GET `/diag/checks/{id}` 载荷加 `nat_type`（既有五值闭集；MINOR 兼容注明），**该行尾注「（与 `diag.completed` 载荷同构）」整段删除（litmus B3 裁定=删除非改写；nat_type 不进 diag.completed，§4.2 本单元不触碰，R3-1）**；页脚追加一行修订记录**须含 `nat_type` 字面**（样例：`> 2026-09-25 U-M2-04（REVISION/MINOR）：§3.9 GET 快照载荷增 nat_type。`——B-R2-3）。④前置步：先读 wire/vectors/stun_binding.json 既有 respond 样例与 stunobs MappedAddress 封套布局（类型/cookie/XOR/TLV 对齐）——封套**复刻既有基准**，位掩码与属性集为本单元新事实从 RFC 独立推导（独立编码的边界=litmus B6/D1）；随后 Python `struct` 生成 `wire/vectors/nat_discovery.json` **六条**：change-port-ok（respond, alt_response=true）、change-ip-only（drop）、change-both（drop）、**change-zero-flags（respond, alt_response=false——value=0x00000000 视同无属性，R1-F9）**、plain-binding-regression（respond, alt_response=false）、change-port-bad-attrlen（drop）；request_hex/response_hex 用 Python 编码后与 Go 实现互证（T1 消费断言）；**既有 stun_binding.json 零改动**。⑤检查 docs/known-issues.md 与 docs/TODO.md 同域 open 项（diag/NAT）——有则本任务消化或转风险行，无则在 plan 勘误表留一行。
验证期望：`test -f wire/vectors/nat_discovery.json && python -c "import json;d=json.load(open('wire/vectors/nat_discovery.json'));print(len(d))"` 输出 `6`；`grep -c "MODIFIED 2026-09-25" docs/architecture/wire-contract-relay.md` ≥1；`grep -c "nat_type" docs/api/contract-v1.md` **=2**（§3.9 GET 载荷行 + 页脚修订行——实测既有 0 处，R1-F2）；RFC 复核结论一行（compliant/not compliant）写入台账 .caliber/exec/2026-09-25-u-m2-04-nat-classify/progress.md 的 T0 行。
Interfaces: Produces C.12 修订、nat_discovery.json（T1 消费）、契约 §3.9 增列。

### T1 stunobs discovery.go（新增/集成）
画像: 性质=新增; 难度=集成; 领域词=[STUN 编解码, RFC5780, TDD, 表驱动]
技能消费: [golang-testing]
步骤：新文件 server/internal/stunobs/discovery.go：按 §3.3 实现 attrChangeRequest/changeIPFlag/changePortFlag、HandlerV2、ProcessRequestDiscovery（解析走 validAttrs 已保证 TLV 骨架后，自行走查定位 0x0003 属性读 4B 值；属性缺失或值=0→普通路径）。decode.go 追加 BuildChangePortRequest（「探针侧禁止二次声明协议常量」头注延续——位掩码从 discovery.go 引用或导出未导出常量的包内引用均可，跨文件同包合法）。discovery_test.go：向量文件读取沿用 TestBindingVectors 的既有读法（路径解析一致，litmus D2）；表驱动用例消费 wire/vectors/nat_discovery.json 六条（读文件逐条：ProcessRequestDiscovery 断言 resp/viaAlt/ok 与 expect+alt_response 一致；hex 断言逐字节；**change-port-ok 条另断言 `BuildChangePortRequest(txnID)` 输出==request_hex 逐字节相等——构造侧位掩码直接锚（R1-F12）**）+ 手工用例：change-ip-only→decline、双位→decline、无属性普通包→与 ProcessRequest 输出逐字节相等（零回归锚）。
验证期望：`go test -race -count=1 ./internal/stunobs/` ok 且 `-run TestDiscovery` verbose 全 PASS；既有六向量测试（TestBindingVectors）零改动仍 PASS。
Interfaces: Consumes T0 向量+C.12；Produces ProcessRequestDiscovery/HandlerV2/BuildChangePortRequest（T2/T3/T4 消费）。

### T2 ServeAlt + 计数（新增/集成）
画像: 性质=新增; 难度=集成; 领域词=[UDP lifecycle, 令牌桶, 计数, graceful]
技能消费: [golang-patterns, security-review(审查覆盖)]
步骤：discovery.go 加 ServeAlt（§3.3 行为逐字，含同口回落分支；读循环骨架照抄 handler.go Serve：stop→SetReadDeadline→ReadFrom→ErrClosed 退出/Timeout continue/瞬态 warn continue 不记 IP→限流先于解析→报头闸）。handler.go：`resultRespondAlt = "respond_alt"` 常量 + Serve 改薄包装（§3.3 逐字；adaptV2(nil)→nil）。obs/metrics_business.go：stunRequests help 文本补 `respond_alt`（自备口回包）语义。测试：handler_test.go 增——①本地双 socket 互指：两 UDP conn 交叉 ServeAlt，发 CHANGE-PORT 断言响应到达且**源端口=兄弟口**、计数 respond_alt=1/respond 不动；②fallback 闸：Serve（alt=nil 路径）+ CHANGE-PORT 断言**同口响应到达**、计数 respond=1/respond_alt=0（R1-B1）；③plain Serve 薄包装回归：普通 Binding 行为与计数不变（respond 桶）；④decline（change-ip-only）：无响应 + malformed=1。obs 测试：名称哨兵扩枚举值（metrics_business_test.go 既有 stun_requests_total 哨兵断言处同族扩展，litmus D3）。
验证期望：`go test -race -count=1 ./internal/stunobs/ ./internal/obs/` 全 ok；`-run TestServeAlt` verbose ≥4 个具名 PASS；grep 断言 `grep -c "respond_alt" internal/obs/metrics_business.go` ≥1 且 `grep -c "resultRespondAlt" internal/stunobs/handler.go` =1。
Interfaces: Consumes T1；Produces ServeAlt（T3 消费）。

### T3 startSTUN 装配互指（重构/集成）
画像: 性质=重构; 难度=集成; 领域词=[graceful shutdown, 装配, 退化路径]
技能消费: [golang-patterns]
步骤：cmd/server/main.go startSTUN 重构：先全部 ListenPacket 成功收集 conns slice（单口失败 warn+跳过不变）→ 恰 2 口时：`go stunobs.ServeAlt(conns[0], conns[1], stunobs.ProcessRequestDiscovery, limiter, stop)` 与 `go stunobs.ServeAlt(conns[1], conns[0], …)` 交叉互指；口数≠2 时维持 `go stunobs.Serve(conn, nil, limiter, stop)`（退化路径；0 口=不启动任何 serve，现状不变——litmus D9）。停机序不变（close(stop)→逐 conn.Close()，ServeAlt 双触发安全同 Serve）。main_test.go 增退化用例：①单口配置下普通 Binding 仍 respond（退化零回归）；②单口配置下 CHANGE-PORT 得**同口响应**（fallback 闸端到端——探针可判 server_unsupported，R1-B1）；③双口配置下 CHANGE-PORT 得兄弟口响应（真装配集成锚）。
验证期望：`go test -race -count=1 ./cmd/server/` ok；`-run TestStartSTUN -v` 具名 PASS 总数 ≥5（3 既有 + ≥2 本任务新增，新增名以 TestStartSTUNAlt*/TestStartSTUNDegraded* 前缀——闸口发现 5：泛 ≥2 锚被既有用例满足钉不住新用例）；`go vet ./...` 干净。
Interfaces: Consumes T2；Produces 生产装配（T6 实链消费）。

### T4 探针 classify 场景（新增/判断）
画像: 性质=新增; 难度=判断; 领域词=[UDP 探针, 判定矩阵, CLI, NAT]
技能消费: [golang-testing]
步骤：cmd/stunprobe/main.go 加 `-scenario`（默认 `""`=现行为零改动；`classify`=新序列）。**classify 面钉死非连接 socket：`net.ListenPacket("udp", "")` + `WriteTo` 发双口 + `ReadFrom` 收，以 ReadFrom 返回源 addr 判响应源端口；禁止复用既有 `net.Dial` 连接式 `probePort`（OS 源过滤吃掉兄弟口回包，R1-F1/B2）**。classifyVerdict 纯函数按 §3.3 签名（4 入参含 filterSource）实现 §3.1 矩阵——**表驱动：27 组合断言，其中 (stable,unavailable,×) 3 例各断言双来源（filterSource=server_unsupported→reason=server_unsupported；=both_failed→reason=filtering_unavailable），另加非法输入 ≥1 例（→`unknown`+`invalid_input`，R2-7）→ 合计 ≥31 例**。序列按 §3.1 判定方法与 §3.4 资源常数（mapping 门槛与判定序 R1-F8/R2-2；响应源端口==请求目标口→来源=server_unsupported；==兄弟口→alt_ok）。stdout 恰 5 行 NAME=value（NAT_TYPE/MAPPING/FILTERING/ALLOCATION/DETAIL，顺序固定；DETAIL=§3.2 模板含 reason 键；parity_note/samples 由 classify 序列阶段的样本数据拼装，非 classifyVerdict 职责——litmus D8）；诊断走 stderr；exit 语义按 §3.3。main_test.go：①classifyVerdict 表驱动 ≥31 例（R2-1/R2-7）；②本地回环端到端：in-process 双 socket 跑 ServeAlt（T2 形态）+ classify 序列 → 断言 NAT_TYPE=nat2、reason=ok、5 行格式（回环无 NAT——管线锚非 NAT 语义锚，R2 登记）；**③负例判读用例（R2-4，RF5 承诺兑现）：in-process 假服务器 a) CHANGE-PORT 得同口响应→断言 filtering=unavailable+reason=server_unsupported+NAT_TYPE=unknown；b) 双口但异映射端口→断言 mapping=port_dependent+nat4**。脚手架前提（litmus D4）：假服务器须同时满足 mapping 判定可达性——a 例映射端口恒定且每口 ≥3 样本（否则门槛短路成 unavailable 掩蔽 filtering 断言）、b 例每口样本端口互异。
验证期望：`go test -race -count=1 ./cmd/stunprobe/` ok；`-run TestClassifyVerdict` 表驱动全 PASS（≥31 例）；`-run TestClassifyLoopback` PASS 且 stdout 断言 5 行格式+reason=ok；`-run TestClassifyNegative`（③负例）PASS；**exit 码表驱动用例（B-R3-2）：把 exit 判定抽成纯函数 decideExit(scenario string, portsN int, listenErr error, verdictOK bool) int 后表驱动——classify+ports≠2→2、listenErr≠nil→1、正常分类→0（litmus D5）**；`go build ./...` ok。
Interfaces: Consumes T1/T2；Produces classify 面向 T6。

### T5 diag nat_type 投影（新增/机械）
画像: 性质=新增; 难度=机械; 领域词=[REST, SQL, 快照, 闭集]
技能消费: [contract-first, golang-testing(次)]
步骤：server/internal/diag/service.go：Snapshot 末尾追加 `NATType *string`（无 json tag，§3.3 逐字）；SELECT 列与扫描增 `nat_type`。server/internal/httpapi/diag.go：diagSnapshotResponse 追加 `NATType *string` + tag `json:"nat_type"`（nil→null 与 recommended_path 同形）。**写路径已存在**（SubmitInput.NATType→既有列写入，选材期实测），本任务仅补读投影——T5 执行时以 diag store 实读复核一遍写入绑定，若发现写入缺失即停下上报（铁律 7）。测试：**两例落 diag_integration_test.go（integration tag——DB 路径用例归 integration 是仓库测试基建惯例，R1-F3）**：「Submit 带 NATType=nat2 → Snapshot.NATType=nat2」「不带→nil」两例为下限；httpapi 集成测试（integration tag）增 GET 快照含 nat_type 断言为第三例，三例全部须 PASS（litmus B9）。
验证期望：`go vet -tags integration ./...` 干净（integration 用例编译锚）；**integration 真跑由编排层在阶段 4 末统一取证：`gh workflow run server-ci.yml --ref 2026-09-25-u-m2-04-nat-classify` + `gh run watch <id>`，两例 PASS 的 run 编号入 T7 证据（本地无 PG 真跑不可得，R1-F3；litmus C6）**；`go test -race -count=1 ./internal/diag/` 既有用例零回归。
Interfaces: Consumes 既有 SubmitInput.NATType；Produces 快照投影（契约 §3.9 T0 已同步）。

### T6 ECS 实链 + 家宽侧真 NAT 实证（操作/集成）
画像: 性质=操作; 难度=集成; 领域词=[ecs, deploy, 实链, NAT 分类]
技能消费: [deployment-patterns]
步骤：总则同 docs/plans/2026-09-24-u-m2-03-rendezvous-plan.md §4-T6（ssh 别名 ecs-prod、备份锚 /opt/aerofold/backup-m2d/【m2-04 独立目录，勿与 m2c 混放】、compose.override 锁步检查——docs/learnings/u-m2-03-rendezvous-lessons.md §2）。①部署（git archive → tar → compose config → up -d --build server → healthz）。②ECS 宿主自测：先镜像预拉 `ssh ecs-prod 'docker pull golang:1.27'`（经 daemon registry-mirrors，失败停下诊断——R2-6 补 ssh 宿主限定），再 `ssh ecs-prod 'docker run --rm -v /opt/aerofold:/ao -w /ao/server --network host -e GOPROXY=https://goproxy.cn,direct golang:1.27 go run ./cmd/stunprobe -host 172.17.0.1 -scenario classify'`（**-host 用 docker0 网关地址而非 127.0.0.1——回环目标被 Docker OUTPUT DNAT 排除后由 userland docker-proxy 接管，其 connected 后端 socket 会吞掉兄弟口回包（闸口发现 4）；172.17.0.1 走 DNAT 路径，兄弟口回包源端口 3479 保真，判读只看源端口不看源 IP**；U-M2-03 勘误口径：-w /ao/server + --network host；ECS 无 NAT：期望 NAT_TYPE=nat2、reason=ok、mapping=stable、filtering=non_port_dependent——若分类异常即代码缺陷，停下诊断）。③**家宽侧真 NAT 实证**：Windows 开发机 `go run ./cmd/stunprobe -host 203.0.113.10 -scenario classify`（SG=云安全组 Security Group；未放行则按 R6 降级：ECS 宿主侧 + 证据注明「公网面待放行」并上报用户）。④回归：默认模式 `stunprobe -host 127.0.0.1 -ports 3478,3479` 两行不变；conformance 复用 **U-M2-03 T6③ 形态**（ECS 侧 wsprobe -scenario rendezvous 五行取票→eval 注入→conformance 单跑——U-M2-02 T8⑤ 双跑+爬坡形态不用，**但 T8⑤ 全段命令形态含 base64 rsproxy cargo config 前缀照旧继承（docker run 不持久 CARGO_HOME，缺此步必挂死，R3-2）**）键名级 5 PASS+1 skipped；G4 逐字沿用 U-M2-03 形态 `ssh ecs-prod 'cd /opt/aerofold/server && docker compose logs server | grep -c "eyJhbGciOi" || true'` 输出恰 0（R1-F6）。⑤五行实录脱敏入证据；wsprobe/conformance 重跑与前次间隔 >60s（HTTP 面限流，R1-F14）。
验证期望：②③各五行逐条对照 §3.1 枚举闭集（NAT_TYPE/MAPPING/FILTERING/ALLOCATION 四行值 ∈ 对应闭集；DETAIL 行**六键**齐备且 reason ∈ 闭集——模板正则，R1-F10/R2-3）；④conformance 键名级 5 PASS+1 skipped、G4 输出恰 0；⑤/ao 构建残留用毕即清。
Interfaces: Consumes T3/T4；Produces 证据主体（T7）。

### T7 gate 证据 + 收尾（文档/机械）
画像: 性质=文档; 难度=机械; 领域词=[证据, gate, 收尾]
技能消费: 无
步骤：写 .campaign/evidence/m2/u04-nat-classify.md：交付面/T6 实链五行（脱敏）/三维+nat_type 判定实录/V1-V8 核销表/C.12+契约修订注记/差异与待办；progress.md 收尾行。
验证期望：`test -f .campaign/evidence/m2/u04-nat-classify.md`；V 核销表八行齐。
Interfaces: Produces gate 证据。

## §5 验证总清单（V1-V8）

- V1 契约冻结：C.12 [MODIFIED 2026-09-25] ≥1 处 + nat_discovery.json 存在且 **6 条** + Go 测试消费（T1）；stun_binding.json 零改动（`git diff main -- wire/vectors/stun_binding.json` 为空）；contract-v1.md `grep -c nat_type` =2。
- V2 discovery 正确性：六向量逐字节 PASS + BuildChangePortRequest 构造逐字节锚 + 普通包与 ProcessRequest 逐字节相等锚（T1）。
- V3 ServeAlt 三闸：viaAlt 兄弟口回包（respond_alt）/alt=nil 同口回落（respond）/decline（malformed）三锚（T2）。
- V4 装配：恰 2 口交叉互指 + 单口退化（普通 Binding respond + CHANGE-PORT 同口回落）双用例（T3）。
- V5 判定矩阵：≥31 例表驱动（27 组合 + (stable,unavailable) 双来源 + 非法）natType+reason 双断言 + 回环端到端管线锚（reason=ok）+ **负例判读锚（server_unsupported/nat4 两向，R2-4）**（T4）。
- V6 实链：ECS 自测五行 + 家宽侧五行（或 R6 降级注记）+ conformance 回归（U-M2-03 T6③ 形态 5 PASS+1 skipped）+ G4 恰 0（T6）。
- V7 diag 投影：nat_type 提交→快照读出两向锚（integration 用例）+ CI workflow_dispatch run 两例 PASS（run 编号入证据，R1-F3）（T5）。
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
| R7 | 探针重跑撞 STUN 令牌桶（10/s×burst30，被拒不扣 token——R1-F14 实测 limiter.go） | T6 | 假阴性 | 可逆 | 单次分类 ≤16 包 < 桶容量；连续重跑间隔数秒即恢复；20 次/60s 口径仅适用于 HTTP 面（wsprobe/conformance，间隔 >60s） |

## §7 技能消费裁定节（工序 4 彩排后回写，2026-09-25）

litmus Phase 2 建议表编排者逐条裁定（采用/调整/弃用+理由）；预绑定=默认消费，dispatch 边界偏离须记 ledger Ruling。

| 任务 | litmus 建议 | 裁定 | 理由 |
|---|---|---|---|
| T0 | contract-first | 采用 | 先改权威工件（C.12/契约/向量）再改实现的结构与正文变更协议逐条对应 |
| T1 | golang-testing（表驱动/黄金文件）；弃用 test-driven-development | 采用/弃用确认 | 向量金样互证+零回归锚即 golden file 模式；TDD 映射路径缺失且测试契约已由 plan 写死、无先红后绿工序位 |
| T2 | golang-patterns + security-review（审查覆盖）；弃用 error-handling | 采用/弃用确认 | 读循环骨架=goroutine 退出条款；R4 限流不变量与 G4 与 security-review §7/§8 交集真实；「哨兵」是指标名测试非 Go error，弃用成立 |
| T3 | golang-patterns（graceful shutdown/goroutine leaks） | 采用 | 停机序与双触发安全的模式来源 |
| T4 | golang-testing（table-driven 双断言/exit 表驱动） | 采用 | 纯函数全枚举矩阵标准用例 |
| T5 | contract-first + golang-testing（次）；弃用 api-design | 采用/弃用确认 | 可加性契约变更 nullable 双态验证对应正文条款；MINOR 加列无设计决策残留，api-design 的路由 reason 指向 U-M2-03 relay-offer 面非本单元 |
| T6 | deployment-patterns；弃用 systematic-debugging | 采用/弃用确认 | 健康检查闸+回滚件先备与备份锚/R6 交集真实；debugging 映射路径缺失且 plan 已内联停下诊断纪律 |
| T7 | 无 | 显式空 | 零 keywords 命中 |
| 阶段级 | code-review（整支 diff 审查槽 T7 后 gate 前） | 以流程为准 | 本管线终审=独立审查槽（exec-reviewer）已覆盖该职能，不重复设岗 |

## §8 执行期勘误（预留）

（T0⑤ 同域登记表检查结果与收尾期勘误回写落点。）

- 2026-09-25 执行期勘误（T7/gate）：§4 T7 两处证据文件名 u04-nat-classify.md 系 plan 期笔误——program.yaml:39 gate 锚为 u04-diag-nat.md（机械事实源），证据文件已按后者落盘；此处不改历史文本，以本勘误行为准。
- 2026-09-25 T0⑤：docs/known-issues.md（19 条）与 docs/TODO.md（4 条）同域（diag/NAT）open 项检查——**无同域项**。相邻项 = TODO 2026-09-22「Idempotency-Key 机制三端点统补」（涉 /diag/checks 字面，属幂等机制实现域非 NAT 分类语义域，与 nat_type 增列无冲突），按其既有触发条件（M2 客户端联调或契约 REVISION 轮）另案处置，本单元不消化。

---
*审查总结：R1 24 项（A14+B10，去重 17）→R2 14 项（A9+B5，去重 11）→R3 5 项（A3+B2）→闸口 5 项 P2（放行）→litmus 困惑 30 点；全部落修，User Challenge 0；技能消费裁定 8 任务+1 阶段级；收敛轮次 R3 过程收敛+闸口工件放行。审计全文=.caliber/review-logs/2026-09-25-u-m2-04-nat-classify-plan.md。NO UNRESOLVED。*
