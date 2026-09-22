# U-M1-02 设备注册、密钥体系与白名单 — 实现计划（caliber ML）v2

> 单元：aerofold-m1 / U-M1-02。brief：`.campaign/program/U-M1-02-brief.md`。
> 引擎：caliber:coding-forge（代码主导 + git）。执行者按本 plan 逐字执行；歧义即停（NEEDS_CONTEXT）。
> 过程日志：**启用**（`<ws>/process-log.md`；2026-09-22 用户全权委托通宵执行，黑匣子价值升高——声明启用）。
> plan-stem = `2026-09-22-u-m1-02-device-auth-keys-allowlist-plan`。
> 选材出处：SRS §6.1.1–6.1.3（:1673-1741）、§6.4（:1856-1892）、FR-2/FR-3（:213-237）、限流（:1727-1731）；API 契约 v1.0（§1/§2.2 全 16 码/§2.3/§3.2-3.4）；挑战者对照表（双轨收敛 + F1-F8）；实测版本（2026-09-22，go 1.27.1）：pgx/v5 v5.11.0、goose/v3 v3.28.0、chi/v5 v5.3.2；jwt/v5 v5.3.1 与 x/crypto v0.57.0（实测 2026-09-22 回填）。
> learnings 命中：plan-dictated-text-propagation 规则 C/D/E/F/G/H 全应用。
> **v2 修正留痕（2026-09-22 工序 4 彩排 27 发现，逐条裁定全部采纳）**：A1 端点请求体逐字钉死；A2 IP 取法裁定（XFF 首跳 else RemoteAddr，8080 仅 dev/CI 直连）；A3 Config 注入 + nil 容忍语义；A4 补类型声明 + 合法 Go 签名；A5 措辞改「代码零 Redis import」；T1-1..6（goose 注释头/embed 路径/迁移 DB 通路/CI PG 端口/seed=32B/DATABASE_URL 默认值）；T2-1..4（U 拒绝、canonical 规范形、base32 填充规则、死类型 Codec 删除）；T3-1 测试包位；T4-1..8（Consume 签名、fixed 哨兵 expires、State 优先级、时钟注入、审计 ActorMeta、state/err 语义、FR-3.13 降级为数量上限、rotate 响应形状）；T5-1..6（Check/Record 拆分、显式 created_at、删 last_delivered_at、receiver 维挂 U-M1-03、验证命令补包、raw DB fixture）；T6-1..4（80/443 端口核对、远端部署附录 rsync + .env 入 gitignore、限流实录时序、push 与 CI workflow_dispatch）；粒度：6→7 任务重拆。

## 对齐快照节

**目标重推**：在 U-M1-01 骨架上交付服务端注册/鉴权/密钥/白名单全链：Ed25519 设备注册（幂等）+ 挑战-响应换 JWT device_token（600 s）+ 密钥生命周期（固定 26 字符/临时 8 字符 Crockford Base32、Argon2id(64MiB,3,4)+pepper 存储、轮换 grace 120 s/立即失效/吊销、原子单次消耗）+ 白名单 CRUD 与门控判定 + 限流锁定（PG 持久，Check/Record 两段）+ 同事务审计 + 解绑/改名/暂停接收/固定密钥 5 把数量上限。代码零 Redis import。

**道层条款**：
- 价值排序：安全防线「默认就对」（锁定跨重启持久、DB 泄露离线穷举不可行）> 契约合规（不私造错误码）> 门证据可实录 > 实现节俭。
- 不可妥协项（F1–F8，全采纳）：F1 存储 memory-hard+pepper；F2 限流锁定 PG 持久；F3 单次消耗条件 UPDATE 原子；F4 nonce 一次性+120 s TTL+原子消耗；F5 密钥状态派生自时间戳列（禁 state 列）；F6 每请求校验 devices.revoked_at；F7 审计与写路径同事务、列表 SQL 层剔除 key_hash；F8 私钥永不离开客户端（服务端只收公钥与签名）。

**开放决策点+方案选定记录**（2026-09-22 用户裁定 + 双轨对照表 + 彩排裁定）：
- 方案甲：JWT EdDSA 自包含 token（TTL 600 s）+ Argon2id+pepper + 全 PG（对照表收敛）。
- 分歧裁定：token TTL 裁 600 s（对齐 SRS §6.1.3 票据族）；过期归 `DEVICE_AUTH_FAILED`。
- Scope 裁定：`DELETE /devices/me` 立项；FR-3.9 与 FR-3.13 都立项。
- 彩排裁定：IP 取法 = `X-Forwarded-For` 第一跳存在则取之，否则 `RemoteAddr` host（8080 仅 dev/CI 直连、生产仅经 Caddy——XFF 伪造风险登记风险表）；fixed 密钥 `expires_at` 哨兵 `9999-12-31T23:59:59Z`（常量 `NeverExpires`）；State 优先级 revoked > used > expired > grace > active（宽限不延长有效期）；FR-3.13 降级为「固定密钥数量上限 5」（active+grace 计数）——槽位管理模型挂起触发器 = M3 客户端密钥管理 UI。
- 契约 REVISION v1.1（程序账本登记，物理回写 M1 收口）：① `POST /devices/auth/challenge`；② `POST /devices/auth/token`；③ `DELETE /devices/me`；④ `PATCH /devices/me`（{name?, receiving_paused?}）；⑤ 错误码 `KEY_SLOT_LIMIT_REACHED` 409；⑥ 语义注记：device_token TTL 600 s、过期归 DEVICE_AUTH_FAILED、认证失败纳入 §2.3 限流、GET /allowlist 响应形状不含 last_delivered_at（sessions 表 U-M1-03 后补）。

**挂起项（带触发器）**：① Redis 引入 → U-M1-03 开工；② TOTP 种子派生密钥——已否决不复活；③ JWT kid 轮换 → 需要 key 轮换时；④ `AEROFOLD_AUTH_PRIVKEY`/`AEROFOLD_KEY_PEPPER` 生产 secret 化 → U-M1-06；⑤ FR-3.9 的消费门控（`/pair` 拒绝路径）→ U-M1-03；⑥ 密钥校验失败限流消费点 + receiver 维（10/60s）接线 → U-M1-03（本单元交付框架）；⑦ FR-3.13 槽位管理模型（启用/禁用/暂存区）→ M3 客户端密钥管理 UI；⑧ allowlist last_delivered_at → U-M1-03。

**前提清单**：① `/pair` 请求体带 device_id（SRS :2053）；② PG 时间一律 UTC（注入或 now()）；③ Argon2id 单次 verify ~50–100 ms 属预期摩擦；④ Redis 容器保留 compose 拓扑但本单元代码不连它；⑤ 本机 Windows 无 Docker——本地只跑无 tag 单测，集成测试在 CI 与 ecs-prod。

## Global Constraints

1. R-CONTRACT-1：契约 v1.0 + 本 plan REVISION v1.1 为唯一接口准绳；错误码字面值仅取契约 :44-61 表 + REVISION 新增 `KEY_SLOT_LIMIT_REACHED`，禁止任何新造码（U-M1-01 F4 先例）。
2. 私钥边界：设备私钥不出客户端；服务端 JWT 签名种子 env `AEROFOLD_AUTH_PRIVKEY` = **base64std(32 字节 ed25519 seed)**（`ed25519.NewKeyFromSeed`），`AEROFOLD_KEY_PEPPER` = ≥32 字节随机串；compose 提供 dev 默认值，生产覆盖（挂起④）。
3. C3 零存储：无文件存储；日志与审计 detail 不落密钥明文（仅 prefix）。
4. Go 单体：新包全部挂 `server/internal/`。
5. 时间：DB 列一律 `timestamptz`；注入/生成时间一律 `time.Now().UTC()` 或参数 `now`；auth_attempts INSERT **显式写 created_at**（窗口测试可注入时钟）。
6. 每任务 TDD（红→绿），验证通过后立即 commit 再进下一任务。
7. **代码零 Redis import**（go.mod 中预置的 go-redis indirect 条目由 Task 1 `go mod tidy` 自然剔除；门证据措辞 = 代码零 Redis import，逐字）。

## Review Focus（≤5）

1. **Crockford 编解码正确性**（alphabet 32 字符无 I/L/O/U；解码归并 I,L→1、O→0；**U → 解码报错**）→ Task 2 表驱动全字符覆盖。
2. **Argon2id 参数漂移/编码头**（`$argon2id$v=19$m=65536,t=3,p=4$` 逐字）→ Task 2 固定向量（首跑生成回填）。
3. **时间边界**（`expires_at < now()` 即过期；`now() <= grace_expires_at` 算宽限内；优先级 revoked > used > expired > grace > active）→ Task 5 边界表驱动。
4. **并发双花**（两 goroutine 同时 Consume 同一临时密钥恰一成功）→ Task 5 `-race` 并发测试。
5. **限流窗口边界**（device 维第 5 次失败即锁、窗口滑出解锁；INSERT 显式 created_at 注入）→ Task 6 边界测试。

## 契约矩阵

### 请求体（A1：逐字字段名 + 编码）

| 端点 | 请求体（JSON，字段逐字） |
|---|---|
| `POST /api/v1/devices/register` | `{public_key: base64std(32B ed25519 公钥), platform: string(≤64), name: string(≤128)}` |
| `POST /api/v1/devices/auth/challenge` | `{device_id: string}` |
| `POST /api/v1/devices/auth/token` | `{device_id: string, nonce: string, signature: base64std(64B ed25519 签名)}`；签名串 = UTF-8 字节 `"aerofold:device-auth:" + nonce`（CanonicalNonce，逐字） |
| `PATCH /api/v1/devices/me` | `{name?: string(≤128), receiving_paused?: bool}`；两字段全缺 → VALIDATION_FAILED；未知字段 → VALIDATION_FAILED |
| `DELETE /api/v1/devices/me` | 无 body |
| `POST /api/v1/receive/keys` | `{type: "fixed"|"temp", ttl_seconds?: int}`（temp 缺省 600，范围 60–3600；fixed 不得带 ttl_seconds → VALIDATION_FAILED） |
| `POST /api/v1/receive/keys/{id}/rotate` | `{immediate: bool}` |
| `POST /api/v1/allowlist` | `{sender_device_id: string, public_key_fingerprint: string(64 hex 小写)}`（契约 :114 逐字） |

`nonce` 编码 = base64std(32 字节随机)；device_id 形态 = `dev_` + 22 字符 base64url 随机；key_id = `key_` + 22 字符 base64url 随机。

### 常量（单一出处）

| 常量 | 值 | 出处 |
|---|---|---|
| `crockfordAlphabet` | `"0123456789ABCDEFGHJKMNPQRSTVWXYZ"` | Crockford；SRS :1678 |
| `FixedKeyChars=26 / FixedKeyEntropyBits=128`、`TempKeyChars=8 / TempKeyEntropyBits=40` | 26/8 字符 | SRS :1677-1678/:1701 |
| 展示分组 | 全随机字符 4 字符连字符分组（`XXXX-XXXX-…`） | 程序注记 S1（SRS 分组串与 26 字符矛盾，熵优先；AF 系示例巧合） |
| `Argon2Memory=64*1024*1024 / Argon2Time=3 / Argon2Threads=4` | 64 MiB/3/4 | SRS :1679 |
| `TempKeyTTLDefault=600s / TempKeyTTLMin=60s / TempKeyTTLMax=3600s` | 契约 :104 |  |
| `GracePeriod=120s` / `TokenTTL=600s` / `NonceTTL=120s` | FR-3.6a / 用户裁定 / SRS :1842 |  |
| `FixedKeyMaxSlots=5`（active+grace 计数；used/revoked/expired 不占位） | FR-3.13 降级裁定 |  |
| `NeverExpires` | `9999-12-31T23:59:59Z`（fixed 密钥 expires_at 哨兵） | 彩排 T4-2 |
| `DeviceFailLimit=5/60s→Lock=900s`、`IPLimit=20/60s`、`ReceiverLimit=10/60s`、`BackoffSteps=[0,2,5,15,60]s` | 契约 :63-67 |  |
| base32 编码规则 | MSB-first，零位填充至 chars×5；Decode 严格——尾部填充位非零 = 非规范码报错；往返不变量 `Decode(Encode(b,n))==b` 当 `len(b)*8<=n*5` 且尾部填充位为零 | 彩排 T2-3 |

> **执行期裁定（2026-09-22，编排者，U-M1-02 Task 5 实现期生效；与下文冲突处以下列为准）**
> - **R-STATE-GRACE**：rotated 密钥（grace_expires_at 非空）宽限滑出后派生态 = `revoked`，不回落 active。State() 优先级细化：revoked_at → used_at → expired → grace（`now <= grace_expires_at`）/ 窗口已过 → `revoked`；槽位计数 SQL 同步补 `(grace_expires_at IS NULL OR grace_expires_at >= $now)`，使口径与本表「FixedKeyMaxSlots=5（active+grace 计数；used/revoked/expired 不占位）」一致。理由：State 直译 × NeverExpires 产生旧密钥复活（rotate 失去意义、永久占槽），与 FR-3.13 降级裁定语义冲突。
> - **R-KEYS-ROUTES-4**：keys HTTP 路由 = 端点表 4 行（POST/GET/rotate/DELETE）；Task 5 步骤②「五端点」系笔误，GC1 契约矩阵优先。
> - **R-ROTATE-SLOT-EXEMPT**：Rotate 不做槽位校验（轮换=替换语义：immediate 净 0 占位；grace 短暂 +1、120s 后随 R-STATE-GRACE 归还）；FixedKeyMaxSlots 防的是 Create 侧累积。
> - **R-RATELIMIT-SURFACE**：Check 命中 lockouts 行 → retryAfter=until-now（device 维主路径）；无 lockouts 行但窗口计数超限（IP/receiver 维主路径）→ retryAfter=BackoffSteps[min(n,4)]（BackoffSteps 唯一外露点）。Record 的「超限 → lockouts INSERT」仅 device 维执行（Lock=900s 为唯一定义时长的维；IP/receiver 不落 lockouts 行）。第 5 次失败请求本身响应 401，锁自下一请求起经 Check 生效（与测试链「5 次错签 → 第 6 次 429」一致）。

### 内部包签名（合法 Go；各任务 Interfaces 与此逐字一致）

```go
package store // internal/store
type Pool struct{ /* pgxpool.Pool 包装 */ }
func NewPool(ctx context.Context, dsn string) (*Pool, error)
func (p *Pool) Close()
func (p *Pool) SQLDB() (*sql.DB, error) // pgx stdlib 通路（迁移与测试 fixture 用）
const MigrationsDir = "migrations"      // embed 目录 = internal/store/migrations/
func Migrate(ctx context.Context, db *sql.DB) error
// Migrate 内部：goose.SetDialect("postgres") + goose.SetBaseFS(embedFS) + goose.UpContext(ctx, db, MigrationsDir)

package keys // internal/keys
const (
    crockfordAlphabet = "0123456789ABCDEFGHJKMNPQRSTVWXYZ"
    FixedKeyChars     = 26
    TempKeyChars      = 8
    Argon2Memory      = 64 * 1024 * 1024
    Argon2Time        = 3
    Argon2Threads     = 4
    TempKeyTTLDefault = 600 * time.Second
    TempKeyTTLMin     = 60 * time.Second
    TempKeyTTLMax     = 3600 * time.Second
    GracePeriod       = 120 * time.Second
    FixedKeyMaxSlots  = 5
)
func EncodeCrockford(b []byte, chars int) (string, error) // 零位填充；熵超 chars*5 位报错
func DecodeCrockford(s string) ([]byte, error)            // 归并 I,L→1、O→0；U 报错；非规范填充位报错
func Canonicalize(s string) (string, error)               // 去连字符+大写+Decode 校验，返回裸大写串
type Hasher struct{ Pepper []byte }
func (h *Hasher) Hash(canonical string) (string, error)   // "$argon2id$v=19$m=65536,t=3,p=4$<b64salt>$<b64tag>"
func (h *Hasher) Verify(encoded, canonical string) (bool, error)
type Record struct {
    ID, DeviceID, Type, Prefix string
    ExpiresAt, GraceExpiresAt  *time.Time
    UsedAt, RevokedAt          *time.Time
    RotatedFrom                *string
    CreatedAt                  time.Time
}
func State(r Record, now time.Time) string // revoked > used > expired > grace > active（expires_at < now 即过期；now <= grace_expires_at 算宽限内）
var ErrSlotLimit = errors.New("keys: fixed key slot limit reached")
var ErrNotFound  = errors.New("keys: not found")
var ErrUsed      = errors.New("keys: already used")
var ErrRevoked   = errors.New("keys: revoked")
var ErrExpired   = errors.New("keys: expired")
type ActorMeta struct{ IP, UA, RequestID string }
type Service struct{ DB *store.Pool; Hasher *Hasher }
func (s *Service) Create(ctx context.Context, deviceID, typ string, ttlSeconds int, now time.Time, meta ActorMeta) (plaintext, id string, err error)
func (s *Service) List(ctx context.Context, deviceID, cursor string, limit int) ([]Record, string, error)
func (s *Service) Rotate(ctx context.Context, deviceID, keyID string, immediate bool, now time.Time, meta ActorMeta) (plaintext, newID string, err error)
func (s *Service) Revoke(ctx context.Context, deviceID, keyID string, now time.Time, meta ActorMeta) error
func (s *Service) VerifyPlaintext(ctx context.Context, deviceID, plaintext string, now time.Time) (state string, keyID string, err error)
// state 恒返回派生态；err 语义：state∈{active,grace} → nil（可消费）；used/revoked/expired → 对应 Err*（errors.Is 可判）
func (s *Service) Consume(ctx context.Context, deviceID, plaintext string, now time.Time, meta ActorMeta) (state, keyID string, err error)
// 条件 UPDATE SET used_at WHERE key_id=$1 AND used_at IS NULL AND revoked_at IS NULL AND <state 可消费> RETURNING；0 行 → 以 VerifyPlaintext 定态返回对应 Err*
```

```go
package auth // internal/auth
type NonceStore struct{ DB *store.Pool }
func (n *NonceStore) Issue(deviceID string, now time.Time) (nonce string, expiresAt time.Time, err error)
func (n *NonceStore) Consume(nonce string, now time.Time) (deviceID string, err error) // UPDATE SET used_at WHERE used_at IS NULL AND expires_at > now RETURNING；0 行 → ErrNonce
var ErrNonce      = errors.New("auth: nonce invalid or consumed")
var ErrDeviceAuth = errors.New("auth: device auth failed")
type Signer struct{ Key ed25519.PrivateKey }
func NewSignerFromSeedB64(b64 string) (*Signer, error) // base64std 解码须恰 32 字节 → NewKeyFromSeed
func (s *Signer) Issue(deviceID string, now time.Time) (token string, expiresAt time.Time, err error) // JWT alg=EdDSA claims{sub,jti,iat,exp}
func (s *Signer) Verify(token string, now time.Time) (deviceID string, err error) // 过期/坏签 → ErrDeviceAuth
func Middleware(signer *Signer, db *store.Pool) func(http.Handler) http.Handler
// Bearer 解析 + Signer.Verify + SELECT 1 FROM devices WHERE device_id=$1 AND revoked_at IS NULL；
// 任一失败 → 401 DEVICE_AUTH_FAILED 信封；成功 → device_id 注入 context（ContextKey string 类型常量 "device_id"）
const CanonicalNoncePrefix = "aerofold:device-auth:" // 签名串 = prefix + nonce（UTF-8 字节）

package ratelimit // internal/ratelimit
type Limiter struct{ DB *store.Pool }
func (l *Limiter) Check(ctx context.Context, subjectKind, subject string, now time.Time) (allowed bool, retryAfter time.Duration, err error)
// 只读：lockouts 命中 → allowed=false + until-now；否则查窗口计数判断是否已超限
func (l *Limiter) Record(ctx context.Context, subjectKind, subject string, ok bool, now time.Time) error
// INSERT auth_attempts(subject_kind, subject, ok, created_at=$now) 显式 created_at；
// 计数规则：device 维仅 ok=false 计数；ip/receiver 维全计数；超限 → lockouts INSERT ON CONFLICT UPDATE(until=now+Lock, reason)
// 退避：窗口内连续失败数 n → BackoffSteps[min(n,4)] 作 retry_after_seconds 建议

package allowlist // internal/allowlist
type Entry struct{ SenderDeviceID, Fingerprint string; CreatedAt time.Time }
type Service struct{ DB *store.Pool }
func (s *Service) List(ctx context.Context, ownerDeviceID, cursor string, limit int) ([]Entry, string, error)
func (s *Service) Add(ctx context.Context, ownerDeviceID, senderDeviceID, fingerprint string) error
func (s *Service) Remove(ctx context.Context, ownerDeviceID, senderDeviceID string) error
func (s *Service) Allows(ctx context.Context, ownerDeviceID, senderFingerprint string) (bool, error)

package audit // internal/audit
type Logger struct{ DB *store.Pool }
func (l *Logger) KeyEvent(tx pgx.Tx, actorDeviceID, keyID, action, result, ip, ua, requestID string, detail map[string]any) error
```

### HTTP 端点 × 方法 × 鉴权 × 响应（REVISION v1.1 全量；响应 JSON 逐字）

| 端点 | 方法 | 鉴权 | 成功响应 | 错误（码/HTTP） |
|---|---|---|---|---|
| `/api/v1/devices/register` | POST | 免 | 200 `{"device_id","server_nonce"}`（幂等：同公钥回原 device_id + revoked_at 置空 + platform/name 覆盖 + 新 nonce） | `VALIDATION_FAILED`/400；`INTERNAL_ERROR`/500 |
| `/api/v1/devices/auth/challenge` | POST | 免（IP 维 Check+Record） | 200 `{"nonce","expires_at"}` | `DEVICE_AUTH_FAILED`/401（device_id 不存在或已 revoked）；`RATE_LIMITED`/429 |
| `/api/v1/devices/auth/token` | POST | 免（device+IP 维） | 200 `{"device_token","token_type":"Bearer","expires_at"}` | `DEVICE_AUTH_FAILED`/401（验签失败/nonce 无效·已用·过期/token 过期同码）；`RATE_LIMITED`/429 |
| `/api/v1/devices/me` | GET | Bearer | 200 `{"device_id","name","platform","receiving_paused","created_at"}` | `DEVICE_AUTH_FAILED`/401 |
| `/api/v1/devices/me` | PATCH | Bearer | 200 同 GET | `VALIDATION_FAILED`/400；`DEVICE_AUTH_FAILED`/401 |
| `/api/v1/devices/me` | DELETE | Bearer | 200 `{}`（revoked_at=now） | `DEVICE_AUTH_FAILED`/401 |
| `/api/v1/receive/keys` | POST | Bearer | 201 `{"key_id","type","prefix","plaintext","expires_at"}`（plaintext 仅此一次） | `KEY_SLOT_LIMIT_REACHED`/409；`VALIDATION_FAILED`/400 |
| `/api/v1/receive/keys` | GET | Bearer | 200 `{"keys":[{"key_id","type","prefix","created_at","expires_at","state","rotated_from"}],"cursor"}`（SQL 投影无 key_hash） | `DEVICE_AUTH_FAILED`/401 |
| `/api/v1/receive/keys/{id}/rotate` | POST | Bearer | 200 `{"key":{"key_id","type","prefix","plaintext","expires_at"},"old_key":{"key_id","state"}}` | `KEY_INVALID`/403；`VALIDATION_FAILED`/400 |
| `/api/v1/receive/keys/{id}` | DELETE | Bearer | 200 `{}` | `KEY_INVALID`/403 |
| `/api/v1/allowlist` | GET | Bearer | 200 `{"entries":[{"sender_device_id","fingerprint","created_at"}],"cursor"}` | `DEVICE_AUTH_FAILED`/401 |
| `/api/v1/allowlist` | POST | Bearer | 201 `{}` | `VALIDATION_FAILED`/400 |
| `/api/v1/allowlist/{sender_device_id}` | DELETE | Bearer | 200 `{}` | `DEVICE_AUTH_FAILED`/401 |

`/api/v1/health`、`/healthz`、`/metrics` 维持 U-M1-01 现状。`RATE_LIMITED` 响应 `details.retry_after_seconds`（int 秒）。错误响应一律骨架 `writeError` 信封。

### DB DDL（goose 迁移 `internal/store/migrations/0001_init.sql`，首行 `-- +goose Up`）

```sql
-- +goose Up
CREATE TABLE devices (
  device_id TEXT PRIMARY KEY,
  public_key BYTEA UNIQUE NOT NULL,
  fingerprint TEXT NOT NULL,
  platform TEXT NOT NULL, name TEXT NOT NULL,
  receiving_paused BOOLEAN NOT NULL DEFAULT false,
  revoked_at TIMESTAMPTZ, created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
  last_seen_at TIMESTAMPTZ
);
CREATE TABLE device_auth_challenges (
  nonce TEXT PRIMARY KEY, device_id TEXT NOT NULL REFERENCES devices,
  expires_at TIMESTAMPTZ NOT NULL, used_at TIMESTAMPTZ
);
CREATE TABLE receive_keys (
  key_id TEXT PRIMARY KEY,
  device_id TEXT NOT NULL REFERENCES devices, type TEXT NOT NULL CHECK (type IN ('fixed','temp')),
  key_hash TEXT NOT NULL, prefix TEXT NOT NULL,
  ttl_seconds INT NOT NULL, created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
  expires_at TIMESTAMPTZ NOT NULL, grace_expires_at TIMESTAMPTZ,
  used_at TIMESTAMPTZ, revoked_at TIMESTAMPTZ, rotated_from TEXT REFERENCES receive_keys
);
CREATE INDEX idx_keys_device ON receive_keys(device_id, type);
CREATE TABLE sender_allowlist (
  owner_device_id TEXT NOT NULL REFERENCES devices, sender_device_id TEXT NOT NULL,
  fingerprint TEXT NOT NULL, created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
  PRIMARY KEY (owner_device_id, sender_device_id)
);
CREATE TABLE auth_attempts (
  subject_kind TEXT NOT NULL, subject TEXT NOT NULL, ok BOOLEAN NOT NULL,
  created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE INDEX idx_attempts ON auth_attempts(subject_kind, subject, created_at);
CREATE TABLE lockouts (
  subject_kind TEXT NOT NULL, subject TEXT NOT NULL, until TIMESTAMPTZ NOT NULL,
  reason TEXT NOT NULL, PRIMARY KEY (subject_kind, subject)
);
CREATE TABLE key_audit_log (
  seq BIGSERIAL PRIMARY KEY, actor_device_id TEXT, key_id TEXT, action TEXT NOT NULL,
  result TEXT NOT NULL, ip TEXT, ua TEXT, request_id TEXT,
  detail JSONB, created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);
```

### 路由装配（A3：Config 扩展与 nil 容忍——语义逐字）

`httpapi.Config` 增字段：`Pool *store.Pool; Signer *auth.Signer; Limiter *ratelimit.Limiter; Keys *keys.Service; Allowlist *allowlist.Service; Auditor *audit.Logger`。
**nil 容忍**：`Pool == nil` 时只注册 health/healthz/metrics（现有 `health_test.go` 零值 Config 用法不变、全绿）；`Pool != nil` 时注册全部业务路由。`main.go`：`DATABASE_URL` env → NewPool → Migrate → Signer（env 缺失 → 启动报错退出，compose dev 默认值兜底）→ Limiter/keys/allowlist/audit 装配 → NewRouter。
客户端 IP 取法（A2 裁定）：`X-Forwarded-For` 首跳存在则取首跳，否则 `RemoteAddr` host 部分；UA = `User-Agent` 头原值。`router.go` 注释「真实客户端 IP 提取属后续单元」由本任务兑现更新。

## 任务块（TDD；每任务验证通过后立即 commit；集成测试文件放对应包 `*_integration_test.go`，构建 tag `//go:build integration`）

### Task 1 — 数据层与部署基线
`画像: 性质=配置; 难度=集成; 领域词=[goose 迁移, pgxpool, compose, PostgreSQL, CI]`
- 步骤：① `go get github.com/golang-jwt/jwt/v5@latest golang.org/x/crypto@latest`，**回填 plan 头部版本行**；`go mod tidy`（剔除 go-redis indirect——GC7 验证）；② `server/internal/store/migrations/0001_init.sql`（上 DDL，首行 `-- +goose Up`）+ `migrations.go`（`//go:embed migrations/*.sql`）+ store.go（Pool/SQLDB/Migrate：`sql.Open("pgx", dsn)` → `goose.SetDialect("postgres")` → `goose.SetBaseFS` → `goose.UpContext`）；③ main.go 接线（装配段见上）；④ compose：server 增 `depends_on: {postgres: {condition: service_healthy}, redis: {condition: service_healthy}}`、`environment: DATABASE_URL: ${DATABASE_URL:-postgres://aerofold:aerofold_dev@postgres:5432/aerofold?sslmode=disable}`；postgres 增 `ports: ["5432:5432"]`（CI integration 直连）与持久卷 `pgdata:/var/lib/postgresql/data`；⑤ 仓根 `.gitignore` 追加一行 `.env`；⑥ CI 新 job `integration`：ubuntu → checkout/setup-go(1.27) → `docker compose -f server/compose.yaml up -d --wait postgres` → `DATABASE_URL=postgres://aerofold:aerofold_dev@localhost:5432/aerofold?sslmode=disable go test -tags=integration ./...`（working-directory=server）→ compose down。
- Interfaces Produces：store.Pool / Migrate / SQLDB；env 契约（DATABASE_URL / AEROFOLD_AUTH_PRIVKEY / AEROFOLD_KEY_PEPPER）。
- 验证期望：`go test ./... -count=1` 全绿（本地无 PG，单测仅 DSN 错误路径）；`go mod why github.com/redis/go-redis/v9` 输出不含任何本仓包（GC7 成对证据）；push 后 CI 三 job（test/integration/compose-smoke）绿。commit `feat(server): 数据层基线（goose 迁移 + pgxpool + env 接线）`。

### Task 2 — Crockford 编解码与 Argon2id 哈希器（纯函数）
`画像: 性质=新增; 难度=机械; 领域词=[Crockford Base32, Argon2id, 表驱动测试]`
- 步骤：① codec.go（Encode/Decode/Canonicalize 按矩阵）+ hasher.go（Hash/Verify）；② 表驱动测试：全 32 字符 Encode/Decode 往返；归并对（`1↔I↔L`、`0↔O` 等价解码）；`"U"` 与含 U 串 Decode 报错；26/8 字符长度与熵位断言（130≥128、40=40）；非规范填充位报错用例；Hasher：同输入两盐异 tag、verify 正/反、编码头逐字 `$argon2id$v=19$m=65536,t=3,p=4$`、Canonicalize(`"af7k-2m9q"`) == `"AF7K2M9Q"`；③ 固定向量：plaintext=`"AF7K-2M9Q"`、pepper=`"0123456789abcdef0123456789abcdef"` 的完整 encoded 串——**执行期首跑生成后回填测试**（规则 C 授权）。
- 验证期望：`go test ./internal/keys/ -count=1 -v` 全 PASS；`go test -race ./internal/keys/ -count=1` 干净。commit `feat(server): Crockford 编解码与 Argon2id 哈希器`。

### Task 3 — 设备注册与挑战-响应鉴权
`画像: 性质=新增; 难度=集成; 领域词=[Ed25519, JWT EdDSA, 挑战-响应, chi 中间件]`
- 步骤：① internal/auth（NonceStore/Signer/Middleware/Err* 按矩阵）；② internal/httpapi devices.go：register（upsert by public_key：存在 → 复用 device_id + revoked_at 置空 + 覆盖 platform/name + 新 nonce；不存在 → 新 device_id）、challenge（device 查无/revoked → 401）、token（Limiter.Check device+IP → NonceStore.Consume → ed25519.Verify(公钥, CanonicalNonce 字节) → Signer.Issue → Limiter.Record）；③ 路由挂载 + Config 扩展 + nil 容忍；④ IP/UA 提取 helper（A2）；⑤ 集成测试（`internal/httpapi` 集成文件）：register→challenge→token→me 全链 200；重放 nonce 第二次 401；篡改签名 401；伪造 device_id 401；同公钥重注册幂等（device_id 不变）。
- Interfaces Consumes：store.Pool；Produces：auth.* / 端点 / Middleware。
- 验证期望：`go test -tags=integration ./internal/httpapi/ ./internal/auth/ -count=1` 全 PASS；`go test ./... -count=1` 全绿（无 tag）。commit `feat(server): 设备注册与挑战-响应鉴权（JWT EdDSA）`。

### Task 4 — 设备自管理端点（me GET/PATCH/DELETE）
`画像: 性质=新增; 难度=集成; 领域词=[REST 端点, 鉴权中间件, 契约信封]`
- 步骤：① me.go：GET/PATCH/DELETE 按端点表（PATCH 白名单字段校验：出现未知字段或全缺 → VALIDATION_FAILED）；DELETE 置 revoked_at；② 集成测试：GET 形状逐字断言；PATCH name 生效；PATCH receiving_paused 生效；PATCH 空体 400；DELETE 后旧 token 401（F6 中间件 revoked 校验）；DELETE 后重注册幂等回原 device_id。
- 验证期望：`go test -tags=integration ./internal/httpapi/ -count=1` 全 PASS。commit `feat(server): 设备自管理端点（me/改名/暂停/解绑）`。

### Task 5 — 密钥生命周期（含槽位上限与原子消耗）
`画像: 性质=新增; 难度=集成; 领域词=[密钥轮换, 宽限期, 状态派生, 条件 UPDATE, Argon2id]`
- 步骤：① internal/keys Service 全方法按矩阵（Create：fixed→26 字符、ttl=0、expires_at=NeverExpires；temp→8 字符、ttl 校验；**槽位占位口径：revoked_at IS NULL AND used_at IS NULL**（grace 占位、expired 不占——expired 由时间派生不入计数）count>=5 → ErrSlotLimit；key_hash=Hash(Canonical) + prefix=canonical 前 4 字符；同事务 audit.KeyEvent(action="create")）；Rotate（同事务插新行+旧行 grace_expires_at=now+120s 或 immediate→revoked_at=now；audit action="rotate"/"rotate_immediate"）；Revoke（action="revoke"）；VerifyPlaintext/Consume（派生态+条件 UPDATE）；② httpapi keys.go 五端点（响应形状逐字；plaintext 仅 POST/rotate 响应含）；③ 集成测试：fixed 生成 26 字符且响应体含 plaintext；GET 列表 **负断言：响应体不含 `"plaintext"` 与 `"key_hash"` 子串**（规则 H）；rotate 后 old state="grace"、immediate 后="revoked"；VerifyPlaintext 边界（`expires_at == now` 未过期、`expires_at < now` 过期、grace 内 state="grace" 且 err=nil）；**并发双花：两 goroutine 同时 Consume 同一 temp 密钥恰一 err=nil 一 err=ErrUsed**（-race）；第 6 把 fixed → 409 `KEY_SLOT_LIMIT_REACHED`；audit 行数 = 操作数（每操作后 `SELECT count(*) FROM key_audit_log WHERE key_id=$1` 成对断言）。
- 验证期望：`go test -tags=integration -race ./internal/keys/ ./internal/httpapi/ -count=1` 全 PASS。commit `feat(server): 接收密钥生命周期与槽位上限`。

### Task 6 — 白名单 + 限流锁定
`画像: 性质=新增; 难度=集成; 领域词=[白名单门控, 限流窗口, 退避阶梯, PostgreSQL]`
- 步骤：① internal/allowlist（CRUD + Allows）+ httpapi allowlist.go（cursor=`<created_at RFC3339Nano>,<sender_device_id>`、limit 默认 50 上限 200 超出钳制）；② internal/ratelimit Check/Record 按矩阵（receiver 维常量与计数规则就绪——接线挂 U-M1-03，挂起⑥）；③ 接线：challenge = IP 维 Check→…→Record(ok)；token = device 维 + IP 维 Check→验签→Record(ok=验签结果)；锁定/超限 → 429 `RATE_LIMITED` + `details.retry_after_seconds`；④ 集成测试：白名单增删列 + Allows true/false + fingerprint 64 hex 小写校验；**锁定实录链**：同一窗口内 5 次错签 → 第 6 次 429 且 details 含 retry_after_seconds → 锁内正确签名也 429 → 测试直连 `SQLDB()` UPDATE lockouts 回拨 until → 正确签名恢复 200；窗口边界（device 维 59s 内 5 次失败已锁、61s 后新失败不计旧窗——显式 created_at 注入构造）；IP 维 20 次尝试（含成功）触发。
- 验证期望：`go test -tags=integration ./internal/httpapi/ ./internal/ratelimit/ ./internal/allowlist/ -count=1` 全 PASS。commit `feat(server): 白名单、限流锁定与审计接线`。

### Task 7 — 全链集成实测与门证据
`画像: 性质=操作; 难度=集成; 领域词=[compose 部署, ecs-prod, curl 实录, CI]`
- 步骤：① push 分支到 origin（**分支 push 非主分支**）→ `gh workflow run server-ci --ref <branch>` → CI 三 job 绿（run URL 进证据）；② ecs-prod 部署（远端部署附录）：核对端口 80/443/5432/8080 空闲 → rsync → 远端 env → `docker compose up -d --wait`；③ curl 实录（**时序裁定：成功路径全部先行，限流链最后集中执行**）：register→challenge→token→me→PATCH→keys fixed×5（第 6 把 409 实录）→temp 生成→rotate（grace）→rotate immediate→allowlist 增→列→删→DELETE me→旧 token 401 实录→**新注册设备做限流链**（错签×5 同一 60s 窗口内）→429 实录（含 retry_after_seconds）→锁内正确签名 429 实录；④ 门证据 `.campaign/evidence/m1/u02-keys-allowlist.md`：实录 + 本地/CI 测试输出 + REVISION v1.1 登记全文（含 S1 注记与「代码零 Redis import」措辞）+ 结论行；⑤ K21 result：`.campaign/program/U-M1-02-result.md`。
- 验证期望：CI run URL 绿；实录含逐字断言串：`"device_id"`、`KEY_SLOT_LIMIT_REACHED`、`RATE_LIMITED`、`"retry_after_seconds"`、401；`docker compose ps` 四容器 healthy。commit：无（部署实测不产码；修补走 `fix(server):`）。

### 远端部署附录（Task 7 唯一来源）
- 远端主机：`ssh ecs-prod`（root@203.0.113.10，Ubuntu 22.04，Docker 29.8.1 已核）。**仅用于集成实测**（用户既有裁定），不做生产部署。
- 目录：`/opt/aerofold/server/`（rsync 前创建）。远端无需 git 凭证（rsync 推送）。
- 端口核对：`ss -tlnp | grep -E ':(80|443|5432|8080)\b'` 期望空输出；非空 → 停，调整 compose 端口映射后重试（记 Ruling）。
- env 生成：`AEROFOLD_AUTH_PRIVKEY` = base64std(32B seed)（`openssl genpkey -algorithm ed25519 | openssl pkey -outform DER | tail -c 32 | base64 -w0`）；`AEROFOLD_KEY_PEPPER` = `openssl rand -base64 32`。写入 `/opt/aerofold/server/.env`（chmod 600），compose 自动加载；本地 `.env` 已入 .gitignore（Task 1 ⑤），远端文件永不回传。

## 执行编排预分配表

**免产**——引擎 = caliber:coding-forge；实现者 = 每任务 fresh dispatch（agent_type 链 `coder`→`general-purpose`），审查者 = fresh 独立 reviewer，终审 = fresh 独立 agent。

## 技能消费裁定节（工序 4 彩排 Phase 2 映射 + 编排者裁定回写 = 预绑定，默认消费；偏离须 ledger Ruling）

| 任务 | 预绑定组件（指令化注入摘录） | 裁定说明 |
|---|---|---|
| Task 1 | `database-migrations`、`postgres-patterns` | 迁移安全清单 + 连接池/索引实践 |
| Task 2 | `tdd`、`go-test`（横切基线：tdd/go-test 亦覆盖 Task 3-6 全部 TDD 循环） | 纯函数表驱动向量 |
| Task 3 | `security-review`、`error-handling` | 认证检查表 + 错误信封一致化 |
| Task 4 | `error-handling` | 信封一致化 |
| Task 5 | `security-review`、`postgres-patterns`、`golang-patterns` | 原子消耗/脱敏 + 索引 + 并发纪律 |
| Task 6 | `security-review`、`postgres-patterns` | 限流启用检查 + 白名单校验 |
| Task 7 | `verification-before-completion` | 新鲜实测证据纪律 |

剔除：`redis-patterns`（与零 Redis 裁定冲突——routing.yaml 已注记不适用）；阶段级：`code-review`/`go-review`（审查面 constraints 进审查包）、`systematic-debugging`（失败时触发）、`api-design`（plan 期已消费）。

## 风险登记

| 风险 | 触发条件 | 爆炸半径 | 可逆性 | 处置 |
|---|---|---|---|---|
| Argon2id 64 MiB × 并发 verify 内存放大 | 高并发校验 | OOM（CI runner 7G） | 可逆 | verify 路径信号量 `MaxConcurrentVerify=4`。**终审执行期裁定（2026-09-22）：本期未实现（无裁定即丢弃 = 缺陷，终审抓出）；强制触发器 = U-M1-03 将 VerifyPlaintext/Consume 接入 HTTP /pair 之前必须实现（derive 路径 buffered chan 信号量 ~10 行），U-M1-06 公网暴露前复核** |
| goose v3 API 摩擦 | Task 1 | 延期 | 可逆 | 兜底：手写 forward-only runner + ledger Ruling |
| XFF 伪造（8080 直连场景） | 恶意直连 dev/测试端口 | 限流主体污染 | 可逆 | 生产仅经 Caddy 暴露（8080 发布仅 dev——U-M1-06 部署时移除）；风险留痕 |
| REVISION 漂移 | M1 后期 | 对账返工 | 可逆 | REVISION 全文进门证据；物理回写 M1 收口 |
| `now()` 注入遗漏致边界测试不可判定 | Task 5/6 | 测试失效 | 可逆 | 签名已全参数化 now；reviewer 专查 |
| auth_attempts/lockouts 表膨胀 | 长期 | 慢查询 | 可逆 | 挂起（触发器 = M5 压测）；本期索引保障 |
| 远端主机端口冲突 | Task 7 | compose up 失败 | 可逆 | 附录核对清单前置；冲突则改映射并记 Ruling |
