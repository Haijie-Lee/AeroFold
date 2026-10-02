package store

// SEC-S5：sid=HMAC 派生不可逆，srv 侧唯一 sid→session 解析面。

import "context"

// InsertSIDMap 落一行 sid→session 映射（SEC-05 Task 3 契约逐字）：同 sid 重放
// ON CONFLICT DO NOTHING 幂等吸收（hub 每会话重挂/重发不翻新）；Exec 即返。
func (p *Pool) InsertSIDMap(ctx context.Context, sid, sessionID string) error {
	_, err := p.Exec(ctx,
		`INSERT INTO relay_sid_map (sid, session_id) VALUES ($1, $2) ON CONFLICT (sid) DO NOTHING`,
		sid, sessionID)
	return err
}

// LookupSIDMap 反查 sid 所属会话（T4 内部取数消费）：查无 ErrNoRows 如实上抛，
// 语义（404/拒绝）归调用方定夺，本层不吞不映射。
func (p *Pool) LookupSIDMap(ctx context.Context, sid string) (string, error) {
	var sessionID string
	err := p.QueryRow(ctx,
		`SELECT session_id FROM relay_sid_map WHERE sid = $1`, sid).Scan(&sessionID)
	return sessionID, err
}
