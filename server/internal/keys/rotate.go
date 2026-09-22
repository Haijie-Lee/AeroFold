package keys

// Rotate/Revoke：旧行状态翻转与新行插入（或撤销标记）同事务（plan Task 5 步骤①）。

import (
	"context"
	"errors"
	"time"

	"github.com/jackc/pgx/v5"
)

// Rotate 轮换密钥：旧行 immediate=true → revoked_at=now，否则 grace_expires_at=now+120s；
// 同事务插入同 type 新行（rotated_from=旧 key_id）。旧钥不存在/不属于该设备 → ErrNotFound、
// 已 used/revoked/expired → 对应哨兵（HTTP 层统一映射 403 KEY_INVALID）。
// 返回新钥 plaintext（仅此一次）与新 key_id。
func (s *Service) Rotate(ctx context.Context, deviceID, keyID string, immediate bool, now time.Time, meta ActorMeta) (plaintext, newID string, err error) {
	tx, err := s.DB.Begin(ctx)
	if err != nil {
		return "", "", err
	}
	defer func() { _ = tx.Rollback(ctx) }()

	// 行锁：串行化同密钥的并发 rotate/consume，旧行状态翻转与新行插入原子成立
	var old Record
	var ttlSeconds int
	err = tx.QueryRow(ctx,
		`SELECT `+recCols+`, ttl_seconds FROM receive_keys
		   WHERE key_id = $1 AND device_id = $2 FOR UPDATE`, keyID, deviceID).
		Scan(&old.ID, &old.DeviceID, &old.Type, &old.Prefix, &old.ExpiresAt, &old.GraceExpiresAt,
			&old.UsedAt, &old.RevokedAt, &old.RotatedFrom, &old.CreatedAt, &ttlSeconds)
	if errors.Is(err, pgx.ErrNoRows) {
		// 不存在与不属于他人同归 ErrNotFound（端点表无 404 行，不泄露存在性）
		return "", "", ErrNotFound
	}
	if err != nil {
		return "", "", err
	}
	action := "rotate"
	if immediate {
		action = "rotate_immediate"
	}
	switch State(old, now) {
	case StateActive, StateGrace: // 仅这两态可轮换
	case StateUsed:
		return "", "", ErrUsed
	case StateRevoked:
		return "", "", ErrRevoked
	case StateExpired:
		return "", "", ErrExpired
	}

	if immediate {
		if _, err := tx.Exec(ctx, `UPDATE receive_keys SET revoked_at = $2 WHERE key_id = $1`, keyID, now); err != nil {
			return "", "", err
		}
	} else {
		// 宽限口径：旧明文在 now+GracePeriod 内仍可 VerifyPlaintext/Consume（State grace）
		if _, err := tx.Exec(ctx, `UPDATE receive_keys SET grace_expires_at = $2 WHERE key_id = $1`, keyID, now.Add(GracePeriod)); err != nil {
			return "", "", err
		}
	}

	// 新行同 type：fixed 恒 ttl=0 + NeverExpires；temp 延续旧行 ttl 口径
	newType := old.Type
	var newTTL int
	var expiresAt time.Time
	if newType == "fixed" {
		expiresAt = NeverExpires
	} else {
		newTTL = ttlSeconds
		expiresAt = now.Add(time.Duration(newTTL) * time.Second)
	}
	plaintext, err = randomCanonical(fixedOrTempChars(newType))
	if err != nil {
		return "", "", err
	}
	keyHash, err := s.Hasher.Hash(plaintext)
	if err != nil {
		return "", "", err
	}
	newID, err = newKeyID()
	if err != nil {
		return "", "", err
	}
	if _, err := tx.Exec(ctx,
		`INSERT INTO receive_keys (key_id, device_id, type, key_hash, prefix, ttl_seconds, created_at, expires_at, rotated_from)
		 VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)`,
		newID, deviceID, newType, keyHash, plaintext[:prefixChars], newTTL, now, expiresAt, keyID); err != nil {
		return "", "", err
	}
	// 审计主体挂被轮换的旧 key_id（URL 引用的对象），新钥经 detail 关联；F7 同事务。
	// result 记旧 key 的真实事后态而非硬编码 StateActive：immediate 已吊销、宽限仍在
	// grace（终审 C 项）；action 字面与 detail 参数不变
	result := StateGrace
	if immediate {
		result = StateRevoked
	}
	if err := s.logKeyEvent(tx, meta, deviceID, keyID, action, result,
		map[string]any{"prefix": plaintext[:prefixChars], "new_key_id": newID}); err != nil {
		return "", "", err
	}
	if err := tx.Commit(ctx); err != nil {
		return "", "", err
	}
	return plaintext, newID, nil
}

// Revoke 吊销密钥：revoked_at=now（终态，优先级最高）。不存在/非本设备 → ErrNotFound；
// 已 revoked 再撤销 → ErrRevoked（与 rotate 拒绝口径一致，HTTP 层映射 403 KEY_INVALID）。
// used/expired 行仍可吊销（收尾语义，不改写既有 used_at/expires_at）。
func (s *Service) Revoke(ctx context.Context, deviceID, keyID string, now time.Time, meta ActorMeta) error {
	tx, err := s.DB.Begin(ctx)
	if err != nil {
		return err
	}
	defer func() { _ = tx.Rollback(ctx) }()

	var old Record
	err = tx.QueryRow(ctx,
		`SELECT `+recCols+` FROM receive_keys WHERE key_id = $1 AND device_id = $2 FOR UPDATE`, keyID, deviceID).
		Scan(&old.ID, &old.DeviceID, &old.Type, &old.Prefix, &old.ExpiresAt, &old.GraceExpiresAt,
			&old.UsedAt, &old.RevokedAt, &old.RotatedFrom, &old.CreatedAt)
	if errors.Is(err, pgx.ErrNoRows) {
		return ErrNotFound
	}
	if err != nil {
		return err
	}
	if State(old, now) == StateRevoked {
		return ErrRevoked
	}
	if _, err := tx.Exec(ctx, `UPDATE receive_keys SET revoked_at = $2 WHERE key_id = $1`, keyID, now); err != nil {
		return err
	}
	if err := s.logKeyEvent(tx, meta, deviceID, keyID, "revoke", StateRevoked, map[string]any{"prefix": old.Prefix}); err != nil {
		return err
	}
	return tx.Commit(ctx)
}

// fixedOrTempChars 返回该 type 的密钥字符数（type 字面值受 DDL CHECK 约束，
// 非法值不可达——防御性兜底按 temp 处理并 panic 于测试可见）。
func fixedOrTempChars(typ string) int {
	if typ == "fixed" {
		return FixedKeyChars
	}
	return TempKeyChars
}
