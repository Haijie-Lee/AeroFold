// Package presence 兑现 Redis presence 数据面（plan §7 逐字）：
// 键 af:presence:{device_id}、值 = 最近入站帧时刻（UTC RFC3339Nano）、
// TTL = PresenceTTL（每次 Connect/Touch 重设）；devices.last_seen_at 为 PG 侧留痕。
// 在线判定语义：EXISTS/GET 命中 → online；未命中回落 PG last_seen_at（可空）。
package presence

import (
	"context"
	"errors"
	"fmt"
	"time"

	"github.com/jackc/pgx/v5"

	"github.com/Haijie-Lee/AeroFold/server/internal/redisc"
	"github.com/Haijie-Lee/AeroFold/server/internal/store"
)

// 数值链唯一出处（plan §5 常量表；双向哨兵见 presence_test.go）：
// PresenceTTL = HeartbeatInterval × MissedHeartbeatWindows = 15 s × 3 = 45 s（C23）。
const (
	HeartbeatInterval      = 15 * time.Second
	MissedHeartbeatWindows = 3
	PresenceTTL            = HeartbeatInterval * MissedHeartbeatWindows
	// PresencePollInterval 客户端轮询间隔（附录 A :2434）；服务端不消费，登记防口径漂移。
	PresencePollInterval = 5 * time.Second
	PresenceKeyPrefix    = "af:presence:"
)

// Key presence 键名：PresenceKeyPrefix + device_id。
func Key(deviceID string) string { return PresenceKeyPrefix + deviceID }

// Service presence 服务：Redis TTL 键 + devices.last_seen_at。
type Service struct {
	Redis *redisc.Client
	DB    *store.Pool
}

// Connect 首帧鉴权成功落在线态：Redis SET(now, TTL=PresenceTTL) + devices.last_seen_at=now。
func (s *Service) Connect(ctx context.Context, deviceID string, now time.Time) error {
	if err := s.setKey(ctx, deviceID, now); err != nil {
		return err
	}
	if _, err := s.DB.Exec(ctx,
		`UPDATE devices SET last_seen_at = $1 WHERE device_id = $2`, now.UTC(), deviceID); err != nil {
		return fmt.Errorf("presence: update last_seen_at %s: %w", deviceID, err)
	}
	return nil
}

// Touch 心跳刷新：仅 Redis SET（心跳路径零 PG 写，plan §6 签名注释逐字）。
func (s *Service) Touch(ctx context.Context, deviceID string, now time.Time) error {
	return s.setKey(ctx, deviceID, now)
}

// Disconnect 离线清理：Redis DEL + devices.last_seen_at=lastSeen（判定时刻的最后入站）。
func (s *Service) Disconnect(ctx context.Context, deviceID string, lastSeen time.Time) error {
	if err := s.Redis.Del(ctx, Key(deviceID)); err != nil {
		return fmt.Errorf("presence: del %s: %w", deviceID, err)
	}
	if _, err := s.DB.Exec(ctx,
		`UPDATE devices SET last_seen_at = $1 WHERE device_id = $2`, lastSeen.UTC(), deviceID); err != nil {
		return fmt.Errorf("presence: update last_seen_at %s: %w", deviceID, err)
	}
	return nil
}

// Status 查询在线态：Redis GET 命中 → (true, 值)；未命中 → 查 devices.last_seen_at
// → (false, 可空)；device 不存在 → (false, nil, nil)（与 R-PAIR-STATUS-404 同口径：
// 不泄露存在性）。
func (s *Service) Status(ctx context.Context, deviceID string) (online bool, lastSeen *time.Time, err error) {
	val, ok, err := s.Redis.GetString(ctx, Key(deviceID))
	if err != nil {
		return false, nil, fmt.Errorf("presence: get %s: %w", deviceID, err)
	}
	if ok {
		ts, err := parseStored(val)
		if err != nil {
			return false, nil, err
		}
		return true, &ts, nil
	}
	var dbSeen *time.Time
	err = s.DB.QueryRow(ctx,
		`SELECT last_seen_at FROM devices WHERE device_id = $1`, deviceID).Scan(&dbSeen)
	if errors.Is(err, pgx.ErrNoRows) {
		return false, nil, nil
	}
	if err != nil {
		return false, nil, fmt.Errorf("presence: query device %s: %w", deviceID, err)
	}
	return false, dbSeen, nil
}

// setKey 写 TTL 键；值统一 UTC RFC3339Nano（plan §7 值格式逐字）。
func (s *Service) setKey(ctx context.Context, deviceID string, now time.Time) error {
	if err := s.Redis.SetString(ctx, Key(deviceID), now.UTC().Format(time.RFC3339Nano), PresenceTTL); err != nil {
		return fmt.Errorf("presence: set %s: %w", deviceID, err)
	}
	return nil
}

// parseStored 解析键值（容错 RFC3339 两种粒度——值恒为本包写入，解析失败即数据被外部改动）。
func parseStored(val string) (time.Time, error) {
	if ts, err := time.Parse(time.RFC3339Nano, val); err == nil {
		return ts.UTC(), nil
	}
	ts, err := time.Parse(time.RFC3339, val)
	if err != nil {
		return time.Time{}, fmt.Errorf("presence: stored value %q not RFC3339(Nano): %w", val, err)
	}
	return ts.UTC(), nil
}
