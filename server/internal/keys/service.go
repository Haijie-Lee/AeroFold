package keys

// 密钥生命周期 Service（plan「内部包签名」keys Service 段逐字）：
// Create/Rotate/Revoke/VerifyPlaintext/Consume/List。状态不入库恒派生（F5），
// 写路径与审计同事务（F7），消耗走条件 UPDATE 原子完成（F3）。

import (
	"context"
	"crypto/rand"
	"encoding/base64"
	"errors"
	"fmt"
	"strings"
	"time"

	"github.com/jackc/pgx/v5"

	"github.com/Haijie-Lee/AeroFold/server/internal/audit"
	"github.com/Haijie-Lee/AeroFold/server/internal/store"
)

// NeverExpires 为 fixed 密钥 expires_at 哨兵（plan「常量」表 9999-12-31T23:59:59Z）；
// time.Time 无常量形态，以包级 var 作单一出处。
var NeverExpires = time.Date(9999, 12, 31, 23, 59, 59, 0, time.UTC)

// 五哨兵（plan「内部包签名」逐字）：调用方与 HTTP 层以 errors.Is 区分拒绝原因。
// ErrMalformedCursor 为契约映射所需的追加哨兵（判例同 store.Pool.Begin 的最小委托
// 扩展）：损坏游标是客户端可控输入，必须映射 VALIDATION_FAILED/400 而非 500——
// VALIDATION_FAILED 在契约码表内，无新造 HTTP 码（GC1）。
var (
	ErrSlotLimit       = errors.New("keys: fixed key slot limit reached")
	ErrNotFound        = errors.New("keys: not found")
	ErrUsed            = errors.New("keys: already used")
	ErrRevoked         = errors.New("keys: revoked")
	ErrExpired         = errors.New("keys: expired")
	ErrMalformedCursor = errors.New("keys: malformed cursor")
)

// 派生态字面值（State 注释五态）；不入库（F5），导出仅为 httpapi 渲染列表 state 字段。
const (
	StateActive  = "active"
	StateGrace   = "grace"
	StateExpired = "expired"
	StateUsed    = "used"
	StateRevoked = "revoked"
)

// keyID 形态 = key_ + 22 字符 base64url 随机（plan「请求体」节）；与 device_id 同构。
const keyIDPrefix = "key_"

// Record 为密钥行投影（plan 逐字）；无 state 字段——状态恒由 State() 现算。
type Record struct {
	ID, DeviceID, Type, Prefix string
	ExpiresAt, GraceExpiresAt  *time.Time
	UsedAt, RevokedAt          *time.Time
	RotatedFrom                *string
	CreatedAt                  time.Time
}

// State 按固定优先级派生态：revoked > used > expired > grace > active。
// 严格边界：expires_at < now 即过期（恰相等未过期）；now <= grace_expires_at 算宽限内。
// R-STATE-GRACE（编排者裁定，压过 brief 直译）：rotated 行（grace_expires_at 非空）
// 宽限滑出后派生 revoked，不回落 active——轮换是安全操作，旧明文不得复活。
func State(r Record, now time.Time) string {
	switch {
	case r.RevokedAt != nil:
		return StateRevoked
	case r.UsedAt != nil:
		return StateUsed
	case r.ExpiresAt.Before(now):
		return StateExpired
	case r.GraceExpiresAt != nil:
		if now.After(*r.GraceExpiresAt) {
			return StateRevoked // 宽限滑出：轮换替代语义下的终态
		}
		return StateGrace
	default:
		return StateActive
	}
}

// ActorMeta 为审计行动者三元组（plan 逐字）；由 HTTP 层按 A2 取法填充。
type ActorMeta struct{ IP, UA, RequestID string }

// Service 密钥生命周期服务（plan 逐字）；audit.Logger 由本服务按装配同参构造
// （KeyEvent 的连接由 tx 形参携带，实例无接收者状态）。
type Service struct {
	DB     *store.Pool
	Hasher *Hasher
}

// queryer 是 *store.Pool 与 pgx.Tx 的共同查询面：resolve 在池上跑（Argon2 校验
// 不进事务持锁窗口），也在事务内跑（Consume 双花败者重定态须见已提交新版本）。
type queryer interface {
	Query(ctx context.Context, sql string, args ...any) (pgx.Rows, error)
}

// recCols 为 List/rotate 读行的投影——刻意不含 key_hash（F7：列表 SQL 层剔除）；
// verifyCols 仅 resolve 使用（哈希校验必需，不出服务层）。
const (
	recCols    = `key_id, device_id, type, prefix, expires_at, grace_expires_at, used_at, revoked_at, rotated_from, created_at`
	verifyCols = recCols + `, key_hash`
)

// Create 签发密钥并同事务落审计。fixed → 16B 随机（128 位熵）零位填充为 26 字符、
// ttl=0、expires_at=NeverExpires；temp → 5B 随机恰 8 字符（40 位）、expires_at=now+ttl
// （ttl 合法性由 HTTP 层按「缺省 600、范围 60–3600」校验后到达）。槽位上限仅约束
// fixed：active+grace 占位、used/revoked 不占、expired 不占（fixed 恒不 expired，
// 口径自洽）。返回的 plaintext 为 canonical 裸大写串，仅此一次（响应体唯一出口）。
func (s *Service) Create(ctx context.Context, deviceID, typ string, ttlSeconds int, now time.Time, meta ActorMeta) (plaintext, id string, err error) {
	var chars int
	var expiresAt time.Time
	switch typ {
	case "fixed":
		chars, expiresAt, ttlSeconds = FixedKeyChars, NeverExpires, 0
	case "temp":
		chars, expiresAt = TempKeyChars, now.Add(time.Duration(ttlSeconds)*time.Second)
	default:
		return "", "", fmt.Errorf("keys: unknown key type %q", typ)
	}
	plaintext, err = randomCanonical(chars)
	if err != nil {
		return "", "", err
	}
	// key_hash 只落 canonical 形态的哈希；prefix 取 canonical 前 4 字符（brief 逐字）
	keyHash, err := s.Hasher.Hash(plaintext)
	if err != nil {
		return "", "", err
	}
	id, err = newKeyID()
	if err != nil {
		return "", "", err
	}

	tx, err := s.DB.Begin(ctx)
	if err != nil {
		return "", "", err
	}
	defer func() { _ = tx.Rollback(ctx) }()

	if typ == "fixed" {
		// devices 行锁串行化同设备的并发 Create：否则两请求可在对方 INSERT 前同读
		// count=4 双双过检，突破 FixedKeyMaxSlots（计数+插入的 TOCTOU 闭环）
		if _, err := tx.Exec(ctx, `SELECT 1 FROM devices WHERE device_id = $1 FOR UPDATE`, deviceID); err != nil {
			return "", "", err
		}
		// 槽位占位口径（brief 逐字 + R-STATE-GRACE 裁定）：revoked_at IS NULL AND
		// used_at IS NULL 且宽限未滑出——滑出行派生 revoked 不占位，即 active +
		// 窗口内 grace 计数
		var used int
		if err := tx.QueryRow(ctx,
			`SELECT count(*) FROM receive_keys
			   WHERE device_id = $1 AND type = 'fixed' AND revoked_at IS NULL AND used_at IS NULL
			     AND (grace_expires_at IS NULL OR grace_expires_at >= $2)`,
			deviceID, now).Scan(&used); err != nil {
			return "", "", err
		}
		if used >= FixedKeyMaxSlots {
			return "", "", ErrSlotLimit
		}
	}
	if _, err := tx.Exec(ctx,
		`INSERT INTO receive_keys (key_id, device_id, type, key_hash, prefix, ttl_seconds, created_at, expires_at)
		 VALUES ($1, $2, $3, $4, $5, $6, $7, $8)`,
		id, deviceID, typ, keyHash, plaintext[:prefixChars], ttlSeconds, now, expiresAt); err != nil {
		return "", "", err
	}
	// F7：审计与 INSERT 同事务；C3：detail 只落 prefix，不落明文
	if err := s.logKeyEvent(tx, meta, deviceID, id, "create", StateActive, map[string]any{"prefix": plaintext[:prefixChars]}); err != nil {
		return "", "", err
	}
	if err := tx.Commit(ctx); err != nil {
		return "", "", err
	}
	return plaintext, id, nil
}

// prefixChars = prefix 长度（canonical 前 4 字符）。
const prefixChars = 4

// List 按 keyset 游标返回本设备密钥（新→旧），投影不含 key_hash（F7）。
// cursor 形态 `<created_at RFC3339Nano>,<key_id>`（与 Task 6 allowlist 同口径）；
// limit 钳制（默认 50、上限 200）在此单一出处。游标损坏报 ErrMalformedCursor
// （errors.Is 可判，含缺逗号形态），由 HTTP 层映射 VALIDATION_FAILED/400。
func (s *Service) List(ctx context.Context, deviceID, cursor string, limit int) ([]Record, string, error) {
	if limit <= 0 {
		limit = 50
	}
	if limit > 200 {
		limit = 200
	}
	query := `SELECT ` + recCols + ` FROM receive_keys WHERE device_id = $1`
	args := []any{deviceID}
	if cursor != "" {
		at, id, err := decodeCursor(cursor)
		if err != nil {
			return nil, "", err
		}
		query += ` AND (created_at, key_id) < ($2, $3)`
		args = append(args, at, id)
	}
	// 多取一行探测「还有下一页」，避免额外 count 查询
	query += ` ORDER BY created_at DESC, key_id DESC LIMIT $` + itoa(len(args)+1)
	args = append(args, limit+1)

	rows, err := s.DB.Query(ctx, query, args...)
	if err != nil {
		return nil, "", err
	}
	defer rows.Close()
	records := make([]Record, 0, limit+1)
	for rows.Next() {
		var r Record
		if err := rows.Scan(&r.ID, &r.DeviceID, &r.Type, &r.Prefix, &r.ExpiresAt, &r.GraceExpiresAt, &r.UsedAt, &r.RevokedAt, &r.RotatedFrom, &r.CreatedAt); err != nil {
			return nil, "", err
		}
		records = append(records, r)
	}
	if err := rows.Err(); err != nil {
		return nil, "", err
	}
	next := ""
	if len(records) > limit {
		records = records[:limit]
		last := records[len(records)-1]
		// UTC 归一非必需（游标为不透明串、解析保绝对时刻），统一形态便于跨端排查
		next = last.CreatedAt.UTC().Format(time.RFC3339Nano) + "," + last.ID
	}
	return records, next, nil
}

// resolve 按 canonical 逐一 Verify 候选行（40 位熵下候选量级个位数，无盲索引需求——
// plan 裁定）；形态坏与查无同归 ErrNotFound（不泄露失败原因差异）。命中终态行返回
// 对应 Err*（state 仍返回，err 语义见 plan VerifyPlaintext 注释）。
func (s *Service) resolve(ctx context.Context, q queryer, deviceID, plaintext string, now time.Time) (state, keyID, prefix string, err error) {
	canonical, cerr := Canonicalize(plaintext)
	if cerr != nil {
		return "", "", "", ErrNotFound
	}
	rows, err := q.Query(ctx, `SELECT `+verifyCols+` FROM receive_keys WHERE device_id = $1`, deviceID)
	if err != nil {
		return "", "", "", err
	}
	defer rows.Close()
	for rows.Next() {
		var r Record
		var keyHash string
		if err := rows.Scan(&r.ID, &r.DeviceID, &r.Type, &r.Prefix, &r.ExpiresAt, &r.GraceExpiresAt, &r.UsedAt, &r.RevokedAt, &r.RotatedFrom, &r.CreatedAt, &keyHash); err != nil {
			return "", "", "", err
		}
		ok, verr := s.Hasher.Verify(keyHash, canonical)
		if verr != nil {
			// 库内哈希串损坏属服务端数据问题：吞成「不匹配」会静默拒绝合法密钥
			return "", "", "", verr
		}
		if !ok {
			continue
		}
		state = State(r, now)
		return state, r.ID, r.Prefix, stateErr(state)
	}
	if err := rows.Err(); err != nil {
		return "", "", "", err
	}
	return "", "", "", ErrNotFound
}

// stateErr 把派生态映射为 plan err 语义：active/grace → nil（可消费），
// used/revoked/expired → 对应哨兵。
func stateErr(state string) error {
	switch state {
	case StateUsed:
		return ErrUsed
	case StateRevoked:
		return ErrRevoked
	case StateExpired:
		return ErrExpired
	default:
		return nil
	}
}

// logKeyEvent 经 audit.Logger 写一行密钥审计。F7 纪律：tx 必须是业务写所在的同一事务。
func (s *Service) logKeyEvent(tx pgx.Tx, meta ActorMeta, actorDeviceID, keyID, action, result string, detail map[string]any) error {
	return (&audit.Logger{DB: s.DB}).KeyEvent(tx, actorDeviceID, keyID, action, result, meta.IP, meta.UA, meta.RequestID, detail)
}

// randomCanonical 生成 chars 字符的 canonical 裸密钥（展示分组属客户端职责，S1 程序注记）。
func randomCanonical(chars int) (string, error) {
	// chars*5/8 整除恰好成立：26→16B（128 位 ≤ 130 位容量）、8→5B（40 位恰满）
	b := make([]byte, chars*5/8)
	if _, err := rand.Read(b); err != nil {
		return "", fmt.Errorf("keys: read random: %w", err)
	}
	return EncodeCrockford(b, chars)
}

// newKeyID 生成 key_+22 字符 base64url 随机 id；crypto/rand 失败直接报错不降级。
func newKeyID() (string, error) {
	raw := make([]byte, 16) // base64.RawURLEncoding 16B → 恰 22 字符无填充
	if _, err := rand.Read(raw); err != nil {
		return "", err
	}
	return keyIDPrefix + base64.RawURLEncoding.EncodeToString(raw), nil
}

// decodeCursor 解析 `<created_at RFC3339Nano>,<key_id>`；缺逗号与坏时间戳统一
// errors.Is 到 ErrMalformedCursor，HTTP 层据以映射 VALIDATION_FAILED/400。
func decodeCursor(cursor string) (time.Time, string, error) {
	at, id, ok := strings.Cut(cursor, ",")
	if !ok {
		return time.Time{}, "", fmt.Errorf("%w: %q", ErrMalformedCursor, cursor)
	}
	t, err := time.Parse(time.RFC3339Nano, at)
	if err != nil {
		return time.Time{}, "", fmt.Errorf("%w: %q (%v)", ErrMalformedCursor, cursor, err)
	}
	return t, id, nil
}

// itoa 避免 strconv 仅为一处调用的导入（占位符序号拼装）。
func itoa(n int) string { return fmt.Sprintf("%d", n) }
