package keys

// 全局作用域键解析（plan §6「internal/keys 的追加方法」段逐字 + R-PAIR-KEYSCOPE）：
// /pair、/pair/prepare 的键解析按 key prefix 全局扫描，不按请求体 device_id 作用域
//（发送端自报 device_id 仅审计留痕，不参与任何拒绝判定）。两方法均走既有
// Hasher.Verify（derive 唯一接线点），故自动受 Task 1 的 Argon2 并发信号量约束
//（Review Focus 5：/pair 消费路径在信号量落地之后）。
//
// 次序约束（resolve_global_test.go 以零值 Service 钉死）：Canonicalize 失败与
// canonical 短于 prefix 宽度都必须在任何 DB 访问之前拒绝——形态坏与查无同归
// ErrNotFound（不泄露失败原因差异，对齐既有 resolve 注释口径）。

import (
	"context"
	"time"
)

// FixedKeyPrefixChars = prefix 列宽度（canonical 前 4 字符，键解析索引列）。
// plan §5 常量表逐字：本常量为既有 prefixChars 的导出别名，单一出处不双写数值。
const FixedKeyPrefixChars = prefixChars

// Candidate 为 prefix 扫描命中行投影（plan §6 逐字三字段）；供 HTTP 层在 Argon2
// 校验之前取得 receiver 维限流主体（廉价 SQL，不跑 Argon2）。
type Candidate struct{ KeyID, DeviceID, Type string }

// PrefixCandidates 廉价前缀扫描：Canonicalize → prefix = canonical[:4] →
// SELECT key_id, device_id, type FROM receive_keys WHERE prefix=$1。Canonicalize
// 失败 → ErrNotFound（plan §6 注释逐字）。
func (s *Service) PrefixCandidates(ctx context.Context, plaintext string) ([]Candidate, error) {
	canonical, err := Canonicalize(plaintext)
	if err != nil || len(canonical) < FixedKeyPrefixChars {
		// 长度不足（任何密钥 ≥ 8 字符）不可能有同 prefix 行，且切片会越界
		return nil, ErrNotFound
	}
	rows, err := s.DB.Query(ctx,
		`SELECT key_id, device_id, type FROM receive_keys WHERE prefix = $1`,
		canonical[:FixedKeyPrefixChars])
	if err != nil {
		return nil, err
	}
	defer rows.Close()
	candidates := make([]Candidate, 0, 4) // 前缀碰撞量级个位数（plan 挂起⑮），小容量起步
	for rows.Next() {
		var c Candidate
		if err := rows.Scan(&c.KeyID, &c.DeviceID, &c.Type); err != nil {
			return nil, err
		}
		candidates = append(candidates, c)
	}
	if err := rows.Err(); err != nil {
		return nil, err
	}
	return candidates, nil
}

// ResolveByPlaintext 按 prefix 全局作用域逐候选 Hasher.Verify（信号量内）；命中
// 终态行返回对应 Err*（state/keyID/deviceID 仍填充，HTTP 层据 deviceID 记 receiver
// 维失败计数）；查无 → ErrNotFound（plan §6 注释逐字）。
func (s *Service) ResolveByPlaintext(ctx context.Context, plaintext string, now time.Time) (state, keyID, deviceID string, err error) {
	canonical, cerr := Canonicalize(plaintext)
	if cerr != nil || len(canonical) < FixedKeyPrefixChars {
		return "", "", "", ErrNotFound
	}
	rows, err := s.DB.Query(ctx,
		`SELECT `+verifyCols+` FROM receive_keys WHERE prefix = $1`,
		canonical[:FixedKeyPrefixChars])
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
		return state, r.ID, r.DeviceID, stateErr(state)
	}
	if err := rows.Err(); err != nil {
		return "", "", "", err
	}
	return "", "", "", ErrNotFound
}
