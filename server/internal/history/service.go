// Package history 历史会话投影（UR-01，契约 §3.8 GET /history 首个实现）：
// 当事方双向（sender/receiver）sessions 只读投影 + keyset 分页。纯 SELECT 面，
// 零迁移零状态写入（plan §1 选材实证：sessions 列集全在）。
package history

import (
	"context"
	"errors"
	"fmt"
	"strconv"
	"strings"
	"time"

	"github.com/Haijie-Lee/AeroFold/server/internal/store"
)

// ErrMalformedCursor 游标缺逗号或时间戳非法时统一返回（errors.Is 可判，HTTP 层
// 映射 400 VALIDATION_FAILED 而非 500）。哨兵在本包内同型自持——allowlist 有同名
// 哨兵，勿 import（避免包耦合，plan §3/彩排 F4）。
var ErrMalformedCursor = errors.New("history: malformed cursor")

// Row 单条历史投影。Role/PeerDeviceID 由 SQL CASE 从当事方两列派生（非库表列，
// 请求方视角）；State 为 13 态闭集原样出口不新增映射层（plan §3）；PathType/
// AcceptedAt/EndedAt 可空指针直承列（NULL = 未发生，session.Record 同惯例）。
type Row struct {
	SessionID        string
	Role             string // "sender"|"receiver"——视角值，非库中状态
	PeerDeviceID     string
	KeyType          string
	State            string
	PathType         *string
	TotalBytes       int64
	TransferredBytes int64
	CreatedAt        time.Time
	AcceptedAt       *time.Time
	EndedAt          *time.Time
}

// Service 历史会话只读服务。
type Service struct{ DB *store.Pool }

// List 按 keyset 游标返回 deviceID 为当事方的会话投影（新→旧）。可见性谓词
// `$1 IN (sender_device_id, receiver_device_id)` 与 files.ByIDForParty 判例同型
// ——只出当事方行，禁全表、不泄露第三方（plan §3 Review Focus）。cursor 形态
// `<created_at RFC3339Nano>,<session_id>`（allowlist 同构纯逗号串，彩排 F4）；
// limit 钳制（缺省 50、上限 200）经 clampLimit 单一出处，超出钳制不报错。
// 返回 nextCursor 空串 = 无更多页（HTTP 层转 null）。
func (s *Service) List(ctx context.Context, deviceID, cursor string, limit int) ([]Row, string, error) {
	limit = clampLimit(limit)
	query := `SELECT session_id,
	                 CASE WHEN sender_device_id = $1 THEN 'sender' ELSE 'receiver' END,
	                 CASE WHEN sender_device_id = $1 THEN receiver_device_id ELSE sender_device_id END,
	                 key_type, state, path_type, total_bytes, transferred_bytes,
	                 created_at, accepted_at, ended_at
	            FROM sessions
	           WHERE $1 IN (sender_device_id, receiver_device_id)`
	args := []any{deviceID}
	if cursor != "" {
		at, id, err := decodeCursor(cursor)
		if err != nil {
			return nil, "", err
		}
		// 行值比较（PG 支持）：复合键同刻多行不重不漏（allowlist.List 判例同型，
		// plan §7 风险锚）；cursor 用 created_at（NOT NULL 列，无 NULL 排序面）
		query += ` AND (created_at, session_id) < ($2, $3)`
		args = append(args, at, id)
	}
	// 多取一行探测「还有下一页」，避免额外 count 查询（allowlist/keys 同法）；
	// LIMIT 必须走 $n 占位符——字面量会让 pgx 参数数校验报错且分页语义脱钩
	query += ` ORDER BY created_at DESC, session_id DESC LIMIT $` + strconv.Itoa(len(args)+1)
	args = append(args, limit+1)

	rows, err := s.DB.Query(ctx, query, args...)
	if err != nil {
		return nil, "", err
	}
	defer rows.Close()
	out := make([]Row, 0, limit+1)
	for rows.Next() {
		var r Row
		if err := rows.Scan(&r.SessionID, &r.Role, &r.PeerDeviceID, &r.KeyType, &r.State,
			&r.PathType, &r.TotalBytes, &r.TransferredBytes,
			&r.CreatedAt, &r.AcceptedAt, &r.EndedAt); err != nil {
			return nil, "", err
		}
		out = append(out, r)
	}
	if err := rows.Err(); err != nil {
		return nil, "", err
	}
	next := ""
	if len(out) > limit {
		out = out[:limit]
		last := out[len(out)-1]
		next = encodeCursor(last.CreatedAt, last.SessionID)
	}
	return out, next, nil
}

// encodeCursor 生成不透明游标：UTC 归一统一形态便于跨端排查；RFC3339Nano 保纳秒
// 精度，同刻多行的次序由第二段 session_id 复合区分（allowlist 同注）。
func encodeCursor(at time.Time, sessionID string) string {
	return at.UTC().Format(time.RFC3339Nano) + "," + sessionID
}

// decodeCursor 解析 `<created_at RFC3339Nano>,<session_id>`；缺逗号与坏时间戳统一
// errors.Is 到 ErrMalformedCursor（allowlist.decodeCursor 同型实现）。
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

// clampLimit limit 钳制单一出处：非正值取缺省 50，超 200 钳到 200（钳制不报错，
// allowlist 同口径）。
func clampLimit(limit int) int {
	if limit <= 0 {
		return 50
	}
	if limit > 200 {
		return 200
	}
	return limit
}
