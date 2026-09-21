# U-M1-02 设备注册、密钥体系与白名单 — 实现计划（caliber ML，plan-forge 工序 1-2 产出）

> 单元：aerofold-m1 / U-M1-02。brief：`.campaign/program/U-M1-02-brief.md`。
> 引擎：caliber:coding-forge（代码主导 + git）。执行者按本 plan 逐字执行；歧义即停（NEEDS_CONTEXT）。
> 过程日志：**启用**（<ws>/process-log.md；2026-09-22 用户全权委托通宵执行，黑匣子价值升高——声明启用）。
> 选材出处：SRS §6.1.1–6.1.3（:1673-1741）、§6.4 表结构（:1856-1892）、FR-2/FR-3（:213-237）、限流（:1727-1731）；
> API 契约 v1.0（§1/§2.2 全 16 码/§2.3 限流/§3.2-3.4）；挑战者对照表（2026-09-22，JWT/Argon2id/全 PG 双轨收敛 + F1-F8 失败形状）；
> 实测版本（2026-09-22，go 1.27.1）：pgx/v5 v5.11.0、goose/v3 v3.28.0、go-redis 不引入、chi/v5 v5.3.2、jwt/v5 与 x/crypto 版本执行时 `go get` 后回填本行。
> learnings 命中：plan-dictated-text-propagation 规则 C/D/E/F/G/H 全应用（断言实测、FAIL 分诊、commit 时点、无绝对行号、负断言）。

## 对齐快照节

**目标重推**：在 U-M1-01 骨架上交付服务端注册/鉴权/密钥/白名单全链：Ed25519 设备注册（幂等）+ 挑战-响应换 JWT device_token + 密钥生命周期（固定 26 字符/临时 8 字符 Crockford Base32、Argon2id(64MiB,3,4)+pepper 存储、轮换 grace 120 s/立即失效/吊销、单次消耗）+ 白名单 CRUD 与门控判定 + 限流锁定（PG 持久）+ 同事务审计 + 解绑/改名/暂停接收/5 槽位上限。零 Redis 依赖。

**道层条款**：
- 价值排序：安全防线「默认就对」（锁定跨重启持久、DB 泄露离线穷举不可行）> 契约合规（不私造错误码）> 门证据可实录 > 实现节俭。
- 不可妥协项（挑战者失败形状 F1–F8，全采纳）：F1 存储 memory-hard+pepper；F2 限流锁定 PG 持久（禁 Redis fail-open）；F3 单次消耗条件 UPDATE 原子；F4 nonce 一次性+120 s TTL+原子消耗；F5 密钥状态**派生**自时间戳列（禁 state 列）；F6 每请求校验 devices.revoked_at；F7 审计与写路径同事务、列表 SQL 层剔除 key_hash；F8 私钥永不离开客户端（服务端只收公钥与签名）。

**开放决策点+方案选定记录**（2026-09-22 用户裁定 + 双轨对照表）：
- 方案甲：JWT EdDSA 自包含 token（TTL 600 s）+ Argon2id+pepper + 全 PG。挑战者独立生成同构方案 → 收敛。
- 对照表借鉴：状态派生态、条件 UPDATE 原子消耗、nonce/限流/锁定全 PG（Redis 本单元零依赖）、`/devices/auth/challenge`+`/devices/auth/token` 两端点（补主轨「后续 nonce 来源」缺口）、限流实录通路（认证失败计入限流）。
- 分歧裁定：token TTL 挑战者 1 h vs 主轨 600 s → **裁 600 s**（对齐 SRS §6.1.3 票据族；过期归 `DEVICE_AUTH_FAILED`）。
- Scope 裁定：`DELETE /devices/me` 立项；FR-3.9（暂停接收）与 FR-3.13（5 槽位上限）**都立项**。
- 契约 REVISION v1.1（程序账本登记，物理回写 M1 收口）：① `POST /devices/auth/challenge`；② `POST /devices/auth/token`；③ `DELETE /devices/me`；④ `PATCH /devices/me`（{name?, receiving_paused?}，覆盖 FR-2.3 改名 + FR-3.9 开关）；⑤ 错误码 `KEY_SLOT_LIMIT_REACHED` 409（固定密钥第 6 把拒发）；⑥ 语义注记：device_token TTL 600 s、过期归 DEVICE_AUTH_FAILED、认证失败纳入 §2.3 限流。

**挂起项（带触发器）**：① Redis 引入 → U-M1-03 开工（在线状态/进度缓存）；② TOTP 种子派生密钥——**已否决不复活**（种子=万能预言机，2026-09-22 挑战者）；③ JWT kid 轮换 → 需要 key 轮换时；④ `AEROFOLD_AUTH_PRIVKEY`/`AEROFOLD_KEY_PEPPER` 生产 secret 化 → U-M1-06 部署；⑤ FR-3.9 的消费门控（`/pair` 拒绝路径）→ U-M1-03；⑥ 密钥校验失败限流的消费点 → U-M1-03（本单元交付框架 + 认证失败演示通路）。

**前提清单**：① `/pair` 请求体带 device_id（SRS :2053 示例），白名单/限流按设备圈定候选行；② PG `now()` 时钟可信（UTC，NTP），全部状态派生建在其上；③ Argon2id 单次 verify ~50–100 ms 属预期摩擦（SRS 参数决定）；④ compose 里 server 将真实连线 PG/Redis 服务——Redis 容器保留给 U-M1-03，本单元代码不连它。

## Global Constraints

1. R-CONTRACT-1：契约 v1.0 + 本 plan REVISION v1.1 为唯一接口准绳；错误码字面值仅取契约 :44-61 表 + REVISION 新增 `KEY_SLOT_LIMIT_REACHED`，禁止任何新造码（U-M1-01 F4 先例）。
2. 私钥/签名种子的处理边界：设备私钥不出客户端；服务端 JWT 私钥与 pepper 经 env 注入（`AEROFOLD_AUTH_PRIVKEY` base64 ed25519 seed 64 字节、`AEROFOLD_KEY_PEPPER` ≥32 字节随机串；compose 提供 dev 默认值，生产覆盖——挂起项④）。
3. C3 零存储：无文件存储；PG 只存业务表；日志不落密钥明文（仅 prefix）。
4. Go 单体：新包全部挂 `server/internal/`，不拆服务。
5. 时间：DB 时间一律 `timestamptz` + `now()`（UTC）；Go 侧 `time.Now().UTC()`。
6. 每任务 TDD（红→绿），验证通过后立即 commit 再进下一任务（规则 F）。

## Review Focus（spec 隐含但无任务验证覆盖即高危的失效模式，≤5）

1. **Crockford Base32 编解码表错误**（I/L/O/U 排除、0/O 与 1/I/L 归并）→ T2 表驱动测试覆盖全部 32 字符 + 归并对。
2. **Argon2id 参数漂移或 verify 用错哈希**（编码格式自含参数 vs 手拆）→ T2 固定向量测试：同一输入两次 hash 验证不同盐、verify(正确)=true、verify(错码)=false、参数写死常量。
3. **时间戳派生态的边界**（grace 边界值 now()==grace_expires_at 时刻算宽限内还是外）→ T4 边界测试钉死：`expires_at < now()` 即过期（严格小于）；`now() <= grace_expires_at` 算宽限内。
4. **并发双花**（两请求同时消费同一临时密钥）→ T4 `go test -race` + 两 goroutine 并发消耗断言恰一成功。
5. **限流窗口边界**（第 5 次失败锁、第 6 次直接 429 不再计数错乱）→ T5 窗口边界测试。

## 契约矩阵

### 常量（包级，单一出处 `internal/keys` / `internal/auth` / `internal/ratelimit`）

| 常量 | 值 | 出处 |
|---|---|---|
| `crockfordAlphabet` | `"0123456789ABCDEFGHJKMNPQRSTVWXYZ"` | RFC Crockford；SRS :1678 |
| `FixedKeyChars=26 / FixedKeyEntropyBits=128` | 26 字符 | SRS :1677-1678 |
| `TempKeyChars=8 / TempKeyEntropyBits=40` | 8 字符 | SRS :1701 |
| 展示分组 | 全随机字符按 4 字符连字符分组（`XXXX-XXXX-…`），**不采用** SRS :1678 的 `AF-XXXX-…` 分组串 | **程序注记 S1（2026-09-22 自审发现）**：SRS 该分组串仅 20 槽，与自身「26 字符」矛盾；且若 `AF` 为固定前缀则熵仅 120/30 bit，违反 ≥128/40 bit 硬约束——裁定熵优先、AF 系示例巧合非固定前缀；SRS 修正随 REVISION 汇总 |
| `Argon2Memory=64*1024*1024 / Argon2Time=3 / Argon2Threads=4` | 64 MiB/3/4 | SRS :1679 |
| `TempKeyTTLDefault=600s / TempKeyTTLMin=60s / TempKeyTTLMax=3600s` | 契约 :104 |  |
| `GracePeriod=120s` | FR-3.6a |  |
| `FixedKeyMaxSlots=5` | FR-3.13/C14 |  |
| `TokenTTL=600s` / `NonceTTL=120s` | 用户裁定/SRS :1842 窗口 |  |
| `DeviceFailLimit=5/60s→Lock=900s` `IPLimit=20/60s` `ReceiverLimit=10/60s` | 契约 :63-67 |  |
| `BackoffSteps=[0,2,5,15,60]s` | SRS :1730 |  |

### HTTP 端点 × 方法 × 鉴权 × 成功/错误映射（REVISION v1.1 全量）

| 端点 | 方法 | 鉴权 | 成功 | 错误（码/HTTP） |
|---|---|---|---|---|
| `/api/v1/devices/register` | POST | 免 | 200 `{device_id, server_nonce}`（幂等：同公钥回原 device_id+新 nonce） | VALIDATION_FAILED/400；INTERNAL_ERROR/500 |
| `/api/v1/devices/auth/challenge` | POST | 免（IP 限流） | 200 `{nonce, expires_at}` | DEVICE_AUTH_FAILED/401（device_id 不存在） |
| `/api/v1/devices/auth/token` | POST | 免（限流） | 200 `{device_token, token_type:"Bearer", expires_at}` | DEVICE_AUTH_FAILED/401（验签失败/nonce 无效·已用·过期/token 过期同码）；RATE_LIMITED/429 |
| `/api/v1/devices/me` | GET | Bearer | 200 `{device_id, name, platform, receiving_paused, created_at}` | DEVICE_AUTH_FAILED/401 |
| `/api/v1/devices/me` | PATCH | Bearer | 200 同 GET | VALIDATION_FAILED/400；DEVICE_AUTH_FAILED/401 |
| `/api/v1/devices/me` | DELETE | Bearer | 200 `{}`（置 revoked_at） | DEVICE_AUTH_FAILED/401 |
| `/api/v1/receive/keys` | POST | Bearer | 201 `{key_id, type, prefix, plaintext(仅此次), expires_at}` | KEY_SLOT_LIMIT_REACHED/409；VALIDATION_FAILED/400 |
| `/api/v1/receive/keys` | GET | Bearer | 200 `{keys:[{key_id,type,prefix,created_at,expires_at,state,rotated_from}],cursor}` | DEVICE_AUTH_FAILED/401 |
| `/api/v1/receive/keys/{id}/rotate` | POST | Bearer | 200 `{new_key 同 POST 体, old:{state}}` | KEY_INVALID/403（不存在/已吊销·已用）；VALIDATION_FAILED/400 |
| `/api/v1/receive/keys/{id}` | DELETE | Bearer | 200 `{}`（revoked_at=now） | KEY_INVALID/403 |
| `/api/v1/allowlist` | GET | Bearer | 200 `{entries:[{sender_fingerprint, created_at, last_delivered_at?}],cursor}` | DEVICE_AUTH_FAILED/401 |
| `/api/v1/allowlist` | POST | Bearer | 201 `{}` `{sender_device_id, public_key_fingerprint}` | VALIDATION_FAILED/400 |
| `/api/v1/allowlist/{sender_device_id}` | DELETE | Bearer | 200 `{}` | VALIDATION_FAILED/400 |

错误响应一律走骨架 `writeError` 信封（`{error,message,details,request_id}`）。`DEVICE_AUTH_FAILED` 同时是 JWT 中间件失败响应码。

### 内部包签名（各任务 Interfaces 与此逐字一致）

```go
// internal/store
type Pool struct{ /* pgxpool.Pool 包装 */ }
func NewPool(ctx context.Context, dsn string) (*Pool, error)         // T1
func (p *Pool) Close()
func Migrate(ctx context.Context, db *sql.DB) error                  // T1：goose.UpContext(embed)

// internal/keys
type Codec struct{}                                                  // T2
func EncodeCrockford(b []byte, chars int) (string, error)            // T2；b 为 RawEntropy
func DecodeCrockford(s string) ([]byte, error)                       // T2；归并 I→1? 否：Crockford 解码把 I,L→1、O→0、U→剔除
type Hasher struct{ Pepper []byte }                                  // T2
func (h *Hasher) Hash(plaintext string) (encoded string, err error)  // T2；$argon2id$v=19$m=65536,t=3,p=4$<salt>$<tag>
func (h *Hasher) Verify(encoded, plaintext string) (bool, error)     // T2
type Record struct { ID, DeviceID, Type, Prefix string; ExpiresAt, GraceExpiresAt, UsedAt, RevokedAt *time.Time; RotatedFrom *string; CreatedAt time.Time }
func State(r Record, now time.Time) string                           // T4："active"|"grace"|"expired"|"used"|"revoked"
func (s *Service) Create(deviceID, typ string, ttl time.Duration) (plaintext, prefix, id string, err error)      // T4；fixed 超槽位 → ErrSlotLimit
func (s *Service) List(deviceID, cursor string, limit int) ([]Record, string, error)                             // T4
func (s *Service) Rotate(deviceID, keyID string, immediate bool) (newPlaintext, newPrefix, newID string, err error) // T4
func (s *Service) Revoke(deviceID, keyID string) error                                                            // T4
func (s *Service) VerifyPlaintext(deviceID, plaintext string, now time.Time) (state string, keyID string, err error) // T4；供 U-M1-03 消费
var ErrSlotLimit / ErrNotFound / ErrRevoked / ErrUsed — errors.Is 可判

// internal/auth
type NonceStore struct{ DB *store.Pool }                             // T3
func (n *NonceStore) Issue(deviceID string, now time.Time) (nonce, expiresAt, error)   // challenge
func (n *NonceStore) Consume(nonce string, now time.Time) (deviceID string, err error) // 条件 UPDATE 原子
type Signer struct{ Key ed25519.PrivateKey }                         // T3
func NewSignerFromSeedB64(b64 string) (*Signer, error)
func (s *Signer) Issue(deviceID string, now time.Time) (token string, expiresAt time.Time, err error) // JWT EdDSA claims{sub,jti,iat,exp}
func (s *Signer) Verify(token string, now time.Time) (deviceID string, err error)
func Middleware(signer *Signer, db *store.Pool) func(http.Handler) http.Handler  // T3；401 DEVICE_AUTH_FAILED；校验 devices.revoked_at IS NULL
type CanonicalNonce = string // 签名串 = "aerofold:device-auth:" + nonce（逐字钉死，两端实现一致）

// internal/ratelimit
type Limiter struct{ DB *store.Pool }                                // T5
func (l *Limiter) CheckAndRecord(subjectKind, subject string, ok bool, now time.Time) (allowed bool, retryAfter time.Duration, err error)
// subjectKind ∈ "device"|"ip"|"receiver"；策略内嵌：device 5 fail/60s→lock 900s；ip 20/60s；receiver 10/60s；退避 BackoffSteps

// internal/allowlist
type Service struct{ DB *store.Pool }                                // T5
func (s *Service) List(ownerDeviceID, cursor string, limit int) ([]Entry, string, error)
func (s *Service) Add(ownerDeviceID, senderDeviceID, fingerprint string) error   // fingerprint = hex(sha256(ed25519 公钥)) 64 小写
func (s *Service) Remove(ownerDeviceID, senderDeviceID string) error
func (s *Service) Allows(ownerDeviceID, senderFingerprint string) (bool, error)  // 供 U-M1-03 门控

// internal/audit
type Logger struct{ DB *store.Pool }                                 // T5
func (l *Logger) KeyEvent(tx pgx.Tx, actorDeviceID, keyID, action, result, ip, ua, requestID string, detail map[string]any) error // 同事务写入
```

### DB DDL（goose 迁移 0001，全部 timestamptz；状态无 state 列）

```sql
CREATE TABLE devices (
  device_id TEXT PRIMARY KEY,                 -- "dev_" || 22 字符随机 base64url
  public_key BYTEA UNIQUE NOT NULL,           -- ed25519 公钥 32B
  fingerprint TEXT NOT NULL,                  -- hex(sha256(public_key)) 64 小写
  platform TEXT NOT NULL, name TEXT NOT NULL,
  receiving_paused BOOLEAN NOT NULL DEFAULT false,
  revoked_at TIMESTAMPTZ, created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
  last_seen_at TIMESTAMPTZ                    -- U-M1-03 心跳更新；本单元 register 时写
);
CREATE TABLE device_auth_challenges (
  nonce TEXT PRIMARY KEY, device_id TEXT NOT NULL REFERENCES devices,
  expires_at TIMESTAMPTZ NOT NULL, used_at TIMESTAMPTZ
);
CREATE TABLE receive_keys (
  key_id TEXT PRIMARY KEY,                    -- "key_" || 22 字符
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

## 任务块（TDD；每任务验证通过后立即 commit）

### Task 1 — 数据层与部署基线
`画像: 性质=配置; 难度=集成; 领域词=[goose 迁移, pgxpool, compose, PostgreSQL]`
- 步骤：① `go get` jwt/v5 与 x/crypto，**回填 plan 头部版本行**；② `server/internal/store`：NewPool + Close + goose embed 迁移（`server/migrations/0001_init.sql` = 上 DDL）；③ main.go 接线：`DATABASE_URL` env → NewPool → 迁移启动执行 → 失败退出；新增 env `AEROFOLD_AUTH_PRIVKEY`、`AEROFOLD_KEY_PEPPER`（透传，T3/T2 消费）；④ compose：server 增 `depends_on: postgres/redis (service_healthy)` + `environment: DATABASE_URL`；postgres 增持久卷 `pgdata:/var/lib/postgresql/data`；⑤ smoke 断言不变。
- Interfaces Produces：store.Pool / Migrate。
- 验证期望：`go test ./... -count=1` 全绿（store 包测试用 CI-only tag？——不：本地单测不依赖 PG，NewPool 单测只测 DSN 解析错误路径）；`docker compose -f server/compose.yaml config` 由 CI compose-smoke 承载；**新 CI job `integration`**：ubuntu 上 `docker compose up -d postgres` → `DATABASE_URL=... go test -tags=integration ./...`（T1 起建骨架，T4/T5 补集成测试）→ down。commit `feat(server): 数据层基线（goose 迁移 + pgxpool + env 接线）`。

### Task 2 — Crockford 编解码 + Argon2id 哈希（纯函数，本地全绿）
`画像: 性质=新增; 难度=机械; 领域词=[Crockford Base32, Argon2id, 表驱动测试]`
- 步骤：① internal/keys/codec.go + hasher.go 按矩阵实现；② 表驱动测试：Encode/Decode 全 32 字符往返、归并对（`1↔I/L`、`0↔O`、U 拒绝）、26/8 字符长度与熵位断言（26×5=130≥128、8×5=40）；Hasher：同输入两盐不同 tag、verify 正/反、编码串自含参数头逐字 `$argon2id$v=19$m=65536,t=3,p=4$`；固定向量：plaintext=`"AF7K-2M9Q"` pepper=`"0123456789abcdef0123456789abcdef"` 的完整 encoded 串**执行期首跑生成后回填测试**（规则 C：不预写未实测值）。
- 验证期望：`go test ./internal/keys/ -count=1 -v` 全 PASS；`go test -race ./internal/keys/` 干净。commit `feat(server): Crockford 编解码与 Argon2id 哈希器`。

### Task 3 — 设备注册与挑战-响应鉴权
`画像: 性质=新增; 难度=集成; 领域词=[Ed25519, JWT EdDSA, 挑战-响应, chi 中间件]`
- 步骤：① internal/auth（NonceStore/Signer/Middleware 按矩阵）+ internal/httpapi 新增 devices.go 处理器（register 幂等 upsert：同公钥回原 device_id + revoked_at 清空 + 新 nonce；challenge；token：Consume nonce 原子 → ed25519.Verify(公钥, CanonicalNonce) → Signer.Issue）；② 路由挂载（router.go 挂载位注释兑现）+ Bearer 中间件套 me/keys/allowlist；③ `/devices/me` GET/PATCH/DELETE（PATCH 只接受 name/receiving_paused 字段，未知字段 VALIDATION_FAILED）；④ 集成测试（`-tags=integration`，起真实 PG）：register→challenge→token→me 全链 + 重放 nonce 第二次 401 + 伪造签名 401 + 解绑后旧 token 401 + 同公钥重注册幂等。
- Interfaces Consumes：store.Pool；Produces：auth.* / 端点。
- 验证期望：`go test -tags=integration ./internal/auth/ -count=1` 全 PASS；`go test -race ./...` 干净；本地无 PG 时 `go test ./...`（无 tag）保持全绿。commit `feat(server): 设备注册与挑战-响应鉴权（JWT EdDSA）`。

### Task 4 — 密钥生命周期
`画像: 性质=新增; 难度=集成; 领域词=[密钥轮换, 宽限期, 状态派生, 条件 UPDATE]`
- 步骤：① internal/keys Service 按矩阵（Create：temp 默认 600s、范围校验 60–3600、fixed 槽位 count≥5 → ErrSlotLimit→409 `KEY_SLOT_LIMIT_REACHED`；Rotate：同事务插新行+旧行 grace_expires_at=now()+120s / immediate→revoked_at；Revoke；VerifyPlaintext 按派生态矩阵）；② httpapi keys.go 端点（POST 201 只此次回 plaintext；rotate 路径参数）；③ 审计同事务（create/rotate/revoke/verify-fail 全落 key_audit_log）；④ 集成测试：生成→列表（**断言响应体不含 plaintext 与 key_hash**——负断言，规则 H）→rotate grace（State 旧="grace"）→immediate（"revoked"）→VerifyPlaintext 边界（`expires_at < now()` 过期；`now() <= grace_expires_at` 宽限内返回 "grace"）→ **并发双花：两 goroutine 同时 VerifyPlaintext+Consume 语义仅其一 "used"**（race 下跑）→ 第 6 把 fixed 409。
- 验证期望：`go test -tags=integration -race ./internal/keys/ -count=1` 全 PASS；审计行数断言与操作数逐条相等。commit `feat(server): 接收密钥生命周期与槽位上限`。

### Task 5 — 白名单 + 限流锁定 + 审计
`画像: 性质=新增; 难度=集成; 领域词=[白名单门控, 限流窗口, 退避阶梯]`
- 步骤：① internal/allowlist + httpapi allowlist.go（cursor 分页：`created_at,id` 游标、limit 默认 50 上限 200）；② internal/ratelimit Limiter：CheckAndRecord 写 auth_attempts + 查 60s 窗口计数 + 超限写 lockouts + 退避计算；③ 接线：challenge（IP 维 20/60s）、auth/token（device 维 5 失败/60s→锁 900s + IP 维）——**锁定命中直接 429 `RATE_LIMITED` + `details.retry_after_seconds`**；④ Allows() + audit.Logger 完成；⑤ 集成测试：白名单 CRUD + 未授权设备 Allows=false + **锁定实录链：5 次错签 → 第 6 次 429 带 retry_after_seconds → 锁内正确签名也 429 → 锁过期（UPDATE until 回拨）恢复**；窗口边界（59s 内 5 次 vs 61s 后第 6 次不锁）。
- 验证期望：`go test -tags=integration ./internal/ratelimit/ ./internal/allowlist/ -count=1` 全 PASS。commit `feat(server): 白名单、限流锁定与审计`。

### Task 6 — 全链集成实测与门证据
`画像: 性质=操作; 难度=集成; 领域词=[compose 部署, ecs-prod, curl 实录]`
- 步骤：① CI 全绿（test + integration + compose-smoke 三 job）；② ecs-prod（`ssh ecs-prod`）`git pull` + `docker compose -f server/compose.yaml up -d --wait`（8080 空闲已核，避开 1883/8883/5010/8083/18090）；③ curl 全链实录：register→challenge→token（错签 1 次留痕）→me→keys(fixed×5+第 6 把 409)→temp 生成→rotate→allowlist 增删→错签×5→429 实录→解绑→旧 token 401；④ 门证据 `.campaign/evidence/m1/u02-keys-allowlist.md`：上述实录 + 本地/CI 测试输出 + REVISION v1.1 登记全文 + 结论行。
- 验证期望：CI run URL 绿；实录含逐字断言串（`"device_id"`、`KEY_SLOT_LIMIT_REACHED`、`RATE_LIMITED` 与 `retry_after_seconds`、401）。commit：无（部署实测不产码；若 compose 有修补随 `fix(server):` 提交）。

## 执行编排预分配表

**免产**——引擎 = caliber:coding-forge（代码主导 + git），角色分配由引擎自带；阶段 4 入口以本节代替批量确认。

## 风险登记

| 风险 | 触发条件 | 爆炸半径 | 可逆性 | 处置 |
|---|---|---|---|---|
| Argon2id 64 MiB × 并发 verify 内存放大 | 高并发校验 | OOM（CI runner 7G） | 可逆 | verify 路径加信号量（上限 4 并发，常量 `MaxConcurrentVerify=4`）；实测 QPS 低，预期不触发 |
| goose v3 API 与嵌入迁移摩擦 | T1 实现期 | 任务延期 | 可逆 | 兜底：手写 60 行 forward-only runner（`schema_migrations` 表 + 按序执行），记 ledger Ruling |
| Windows 本地无法跑 PG 集成测试 | 全程 | 假绿风险 | 可逆 | 三层验证：本地单测（无 PG 依赖，接口已隔离）+ CI integration job + ecs-prod 实测；`go test ./...` 无 tag 必须全绿是硬门 |
| REVISION 漂移（契约文档与实现脱节） | M1 后期 | 对账返工 | 可逆 | REVISION 全文进门证据文档；物理回写契约 M1 收口执行（挂起） |
| `now()` 时钟回拨/时区 | 生产 | 状态派生错乱 | 可逆 | timestamptz+UTC 纪律；NTP 由云主机默认保障；集成测试显式用 UTC 断言 |
| 挑战/限流表膨胀 | 长期 | 慢查询 | 可逆 | auth_attempts 定期清理挂起项（触发器 = M5 压测）；本期仅索引保障 |

## 技能消费裁定节

（占位——plan-forge 工序 4 彩排 Phase 2 映射 + 编排者裁定后回写预绑定；当前路由表候选见 `.caliber/routing.yaml`。）
