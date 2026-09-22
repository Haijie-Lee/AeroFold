// Package allowlist 发送方白名单（plan「内部包签名」allowlist 段逐字）：
// List/Add/Remove 面向 HTTP 端点，Allows 是 U-M1-03 门控判定的消费面
// （本单元只交付方法，不接 /pair 拒绝路径——挂起⑤）。
package allowlist

// 游标损坏是客户端可控输入，必须可被 HTTP 层 errors.Is 映射 VALIDATION_FAILED/400
// 而非 500；哨兵在本包内同型实现（keys 有同名哨兵，但勿 import keys——避免包耦合）。
import (
	"context"
	"errors"
	"fmt"
	"strconv"
	"strings"
	"time"

	"github.com/Haijie-Lee/AeroFold/server/internal/store"
)

// ErrMalformedCursor 游标缺逗号或时间戳非法时统一返回（errors.Is 可判）。
var ErrMalformedCursor = errors.New("allowlist: malformed cursor")

// Entry 为白名单行投影（plan 逐字 + A7 增量）；created_at 出口由 HTTP 层做 UTC 归一。
// LastDeliveredAt 为挂起⑧兑现（plan Task 6 步骤④/A7：该发送端→本设备最近一次建会话
// 时刻；无会话 → nil → JSON null）——U-M1-02 既有字段零删改，唯一获准的形状扩展
// （R-CONTRACT-9）。
type Entry struct {
	SenderDeviceID  string
	Fingerprint     string
	CreatedAt       time.Time
	LastDeliveredAt *time.Time
}

// Service 白名单服务（plan 逐字）。
type Service struct{ DB *store.Pool }

// List 按 keyset 游标返回本设备的白名单（新→旧），cursor 形态
// `<created_at RFC3339Nano>,<sender_device_id>`（与 keys.List 同口径）；
// limit 钳制（缺省 50、上限 200）经 clampLimit 单一出处，超出钳制不报错。
// A7（挂起⑧兑现）：各条目附 last_delivered_at = 该发送端→本设备最近一次建会话的
// created_at（相关子查询聚合——LEFT JOIN+GROUP BY 的等价形，保住既有 keyset 分页
// 的 WHERE/ORDER/LIMIT 形态不被 GROUP BY 打散；无会话 → NULL → JSON null）。
func (s *Service) List(ctx context.Context, ownerDeviceID, cursor string, limit int) ([]Entry, string, error) {
	limit = clampLimit(limit)
	query := `SELECT al.sender_device_id, al.fingerprint, al.created_at,
	                 (SELECT max(s.created_at) FROM sessions s
	                   WHERE s.receiver_device_id = al.owner_device_id
	                     AND s.sender_device_id = al.sender_device_id) AS last_delivered_at
	            FROM sender_allowlist al
	           WHERE al.owner_device_id = $1`
	args := []any{ownerDeviceID}
	if cursor != "" {
		at, id, err := decodeCursor(cursor)
		if err != nil {
			return nil, "", err
		}
		query += ` AND (created_at, sender_device_id) < ($2, $3)`
		args = append(args, at, id)
	}
	// 多取一行探测「还有下一页」，避免额外 count 查询（keys.List 同法）；
	// LIMIT 必须走 $n 占位符——字面量会让 pgx 参数数校验报错且分页语义脱钩
	query += ` ORDER BY created_at DESC, sender_device_id DESC LIMIT $` + strconv.Itoa(len(args)+1)
	args = append(args, limit+1)

	rows, err := s.DB.Query(ctx, query, args...)
	if err != nil {
		return nil, "", err
	}
	defer rows.Close()
	entries := make([]Entry, 0, limit+1)
	for rows.Next() {
		var e Entry
		if err := rows.Scan(&e.SenderDeviceID, &e.Fingerprint, &e.CreatedAt, &e.LastDeliveredAt); err != nil {
			return nil, "", err
		}
		entries = append(entries, e)
	}
	if err := rows.Err(); err != nil {
		return nil, "", err
	}
	next := ""
	if len(entries) > limit {
		entries = entries[:limit]
		last := entries[len(entries)-1]
		// 游标为不透明串、解析保绝对时刻；UTC 归一统一形态便于跨端排查（keys 同注）
		next = last.CreatedAt.UTC().Format(time.RFC3339Nano) + "," + last.SenderDeviceID
	}
	return entries, next, nil
}

// Add 登记发送方指纹。重复登记同 (owner, sender) 不报错而是刷新指纹：
// 契约 POST 只有 201/400 两态（无 409 行），重复添加走 500 属伪内部错误。
func (s *Service) Add(ctx context.Context, ownerDeviceID, senderDeviceID, fingerprint string) error {
	_, err := s.DB.Exec(ctx,
		`INSERT INTO sender_allowlist (owner_device_id, sender_device_id, fingerprint)
		 VALUES ($1, $2, $3)
		 ON CONFLICT (owner_device_id, sender_device_id) DO UPDATE SET fingerprint = EXCLUDED.fingerprint`,
		ownerDeviceID, senderDeviceID, fingerprint)
	return err
}

// Remove 移除白名单项。删除幂等：端点表 DELETE 行无 404 码，0 行影响同样成功，
// 由 HTTP 层恒回 200 {}。
func (s *Service) Remove(ctx context.Context, ownerDeviceID, senderDeviceID string) error {
	_, err := s.DB.Exec(ctx,
		`DELETE FROM sender_allowlist WHERE owner_device_id = $1 AND sender_device_id = $2`,
		ownerDeviceID, senderDeviceID)
	return err
}

// Allows 判定指纹是否在本设备白名单内（U-M1-03 门控消费面，按指纹而非 device_id——
// 同一发送设备换公钥即失配）。
func (s *Service) Allows(ctx context.Context, ownerDeviceID, senderFingerprint string) (bool, error) {
	var allowed bool
	err := s.DB.QueryRow(ctx,
		`SELECT EXISTS(SELECT 1 FROM sender_allowlist WHERE owner_device_id = $1 AND fingerprint = $2)`,
		ownerDeviceID, senderFingerprint).Scan(&allowed)
	return allowed, err
}

// clampLimit limit 钳制单一出处：非正值取缺省 50，超 200 钳到 200（钳制不报错）。
func clampLimit(limit int) int {
	if limit <= 0 {
		return 50
	}
	if limit > 200 {
		return 200
	}
	return limit
}

// decodeCursor 解析 `<created_at RFC3339Nano>,<sender_device_id>`；缺逗号与坏
// 时间戳统一 errors.Is 到 ErrMalformedCursor（与 keys.decodeCursor 同型实现）。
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
