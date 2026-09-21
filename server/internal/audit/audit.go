// Package audit 提供密钥操作审计日志写入（key_audit_log 表，Task 1 DDL）。
//
// 唯一入口 KeyEvent 由调用方传入业务写所在的事务（F7：审计与写路径同事务，
// 业务回滚则审计一并回滚，杜绝「有操作无账」或「无操作有账」）。
package audit

import (
	"context"

	"github.com/jackc/pgx/v5"

	"github.com/Haijie-Lee/AeroFold/server/internal/store"
)

// Logger 密钥审计写入器（plan「内部包签名」逐字）。KeyEvent 的连接由 tx 形参携带，
// DB 字段为装配形态的单一出处（main.go 注入 pool），并留作后续无事务场景扩展位。
type Logger struct{ DB *store.Pool }

// KeyEvent 向 key_audit_log 写一行；detail 编码为 JSONB（nil → NULL）。
// C3 零存储：detail 与各字段落库前不得含密钥明文，仅允许 prefix 等非敏感字段。
func (l *Logger) KeyEvent(tx pgx.Tx, actorDeviceID, keyID, action, result, ip, ua, requestID string, detail map[string]any) error {
	// plan 签名无 ctx 形参（逐字绑定）：审计行与调用方业务写同一事务、同生共死，
	// 请求级取消经事务回滚传播即可，此处以 Background 承接 tx.Exec 形参位
	_, err := tx.Exec(context.Background(),
		`INSERT INTO key_audit_log (actor_device_id, key_id, action, result, ip, ua, request_id, detail)
		 VALUES ($1, $2, $3, $4, $5, $6, $7, $8)`,
		actorDeviceID, keyID, action, result, ip, ua, requestID, detail)
	return err
}
