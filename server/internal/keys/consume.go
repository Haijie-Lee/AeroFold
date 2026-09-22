package keys

// VerifyPlaintext/Consume：派生态校验与条件 UPDATE 原子消耗（plan Task 5 步骤①、F3）。

import (
	"context"
	"errors"
	"time"
)

// VerifyPlaintext 定态不落笔：state 恒返回派生态；state∈{active,grace} → err=nil
// （可消费），used/revoked/expired → 对应哨兵（errors.Is 可判）。只读不写审计（裁定：
// 审计仅记 create/rotate/revoke/consume——verify 无副作用无审计主体变更）。
func (s *Service) VerifyPlaintext(ctx context.Context, deviceID, plaintext string, now time.Time) (state string, keyID string, err error) {
	state, keyID, _, err = s.resolve(ctx, s.DB, deviceID, plaintext, now)
	return state, keyID, err
}

// Consume 单次消耗：定态可消费 → 条件 UPDATE 原子烧毁（F3：并发双花恰一成功），
// 与审计同事务（F7）；0 行命中（双花败者或定态后状态翻转）→ 事务内重定态返回对应
// Err*。成败皆记审计（裁定：action="consume"，result=派生态）；plaintext 查无候选行
// 时无 key_id 可挂审计，只读拒绝。
func (s *Service) Consume(ctx context.Context, deviceID, plaintext string, now time.Time, meta ActorMeta) (state, keyID string, err error) {
	// 定态先于事务：Argon2id 逐候选 Verify 较重（64 MiB×t=3），不进事务持锁窗口
	state, keyID, prefix, err := s.resolve(ctx, s.DB, deviceID, plaintext, now)
	if errors.Is(err, ErrNotFound) {
		return state, keyID, err
	}
	tx, txErr := s.DB.Begin(ctx)
	if txErr != nil {
		return state, keyID, txErr
	}
	defer func() { _ = tx.Rollback(ctx) }()

	if err == nil {
		// 谓词即 plan「<state 可消费>」的 SQL 化，按 R-STATE-GRACE 与派生态严格对齐：
		// used/revoked 空判 + 未过期（expires_at >= now）+ 宽限未滑出——裁定所列
		// NOT (grace_expires_at IS NOT NULL AND grace_expires_at < $2) 的 De Morgan
		// 等价形，堵「定态判 grace 后 SQL 侧仍放行」与「过期行借宽限放行」两个窗口
		tag, uErr := tx.Exec(ctx,
			`UPDATE receive_keys SET used_at = $2
			   WHERE key_id = $1 AND used_at IS NULL AND revoked_at IS NULL
			     AND (grace_expires_at IS NULL OR grace_expires_at >= $2)
			     AND expires_at >= $2`,
			keyID, now)
		if uErr != nil {
			return state, keyID, uErr
		}
		if tag.RowsAffected() == 0 {
			// 并发双花败者：UPDATE 返回 0 行前已等胜者提交（read committed），事务内
			// 重定态必见新版本，映射对应 Err*；同 now 同行结果确定，不可能回到可消费
			state, keyID, prefix, err = s.resolve(ctx, tx, deviceID, plaintext, now)
			if err == nil {
				// 不可达防御：0 行命中而定态仍可消费意味着谓词与派生口径漂移，绝不谎报成功
				err = errors.New("keys: consume update matched no rows while state consumable")
			}
		}
	}
	// 成败皆审计（裁定）；终态拒绝路径无伴随业务写，审计随本事务独立提交。
	// 但 resolve 的基础设施错误（pgx 断连等）既非 nil 又非终态哨兵，无 state/keyID
	// 可挂——此时在审计前直接返回，避免落 key_id=''/state='' 的空审计行（终审 D 项）；
	// 双花败者经事务内重定态返回 ErrUsed 等哨兵，不受此守卫影响，照常记审计
	if err != nil && !errors.Is(err, ErrUsed) && !errors.Is(err, ErrRevoked) && !errors.Is(err, ErrExpired) {
		return state, keyID, err
	}
	if aErr := s.logKeyEvent(tx, meta, deviceID, keyID, "consume", state, map[string]any{"prefix": prefix}); aErr != nil {
		return state, keyID, aErr
	}
	if cErr := tx.Commit(ctx); cErr != nil {
		return state, keyID, cErr
	}
	return state, keyID, err
}
