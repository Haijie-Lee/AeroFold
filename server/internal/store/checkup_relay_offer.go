package store

// checkup_relay_offers 体检伪会话登记面（PC-02 C9B；0007 迁移）：mint 插行、
// internal relay-usage 解析链第二跳反查——本表存在性（TTL 内）是「伪会话」的
// 唯一判定素材（sid_map 第一跳命中后分流）。

import (
	"context"
	"time"
)

// InsertCheckupRelayOffer mint 时落登记行（与铸币同请求路径）。id 为 crypto/rand
// 新伪会话 id（32-hex），无确定性重放面——不加 ON CONFLICT（InsertSIDMap 的幂等
// 吸收是确定性派生所致，此处语义不存在）。
func (p *Pool) InsertCheckupRelayOffer(ctx context.Context, id, parentSessionID, requesterDeviceID string, expiresAt time.Time) error {
	_, err := p.Exec(ctx,
		`INSERT INTO checkup_relay_offers (id, parent_session_id, requester_device_id, expires_at) VALUES ($1, $2, $3, $4)`,
		id, parentSessionID, requesterDeviceID, expiresAt)
	return err
}

// LookupCheckupRelayOffer 伪会话登记反查：命中返回月账归属设备 id；查无（含
// expires_at 已过——TTL 过滤判活，device_auth_challenges 的 expires_at > now 判例
// 同款，无后台清扫）ErrNoRows 如实上抛，语义（原路径/404）归调用方分流。
func (p *Pool) LookupCheckupRelayOffer(ctx context.Context, id string, now time.Time) (requesterDeviceID string, err error) {
	err = p.QueryRow(ctx,
		`SELECT requester_device_id FROM checkup_relay_offers WHERE id = $1 AND expires_at > $2`,
		id, now).Scan(&requesterDeviceID)
	return requesterDeviceID, err
}
