// Package files 实现 files 表的元数据持久化（plan §6 internal/files 段 + Task 1 ②）：
// /pair 建会话后同请求内批量落行（Q8：不可逆副作用排在推送之前），POST
// /sessions/{id}/files 端点补登元数据。ID 形态 = file_ + 22 字符 base64url
// （R-ID-FORM 判例，与 sess_/dev_/key_ 同构；R-M3：NewID 归本包）。
package files

import (
	"context"
	"crypto/rand"
	"encoding/base64"
	"fmt"
	"time"

	"github.com/Haijie-Lee/AeroFold/server/internal/store"
)

// IDPrefix 文件 id 前缀（R-M3；plan §5 常量表唯一出处 = internal/files.NewID）。
const IDPrefix = "file_"

// StatePending 文件行初态（SRS §6.4 files.state 注释五值闭集之一；本单元只写
// 初态——transferring/verifying/completed/failed 由后续单元的消费方推进）。
const StatePending = "pending"

// InputFile 单条文件元数据输入（plan §6 逐字；R-M2：形状与 Service 分离）。
// json 标签 = 请求体键名逐字（pair.go pairFile 与 POST files 请求体共用该形状）。
type InputFile struct {
	RelPath string `json:"rel_path"`
	Size    int64  `json:"size"`
	Hash    string `json:"hash"`
}

// Service files 元数据服务（对齐 session.Service 模式：只持 DB，SQL 直跑 store.Pool）。
type Service struct{ DB *store.Pool }

// NewID 生成 file_ + 22 字符 base64url 随机 id（16B 经 RawURLEncoding 恰 22 字符
// 无填充；crypto/rand 失败直接报错不降级——session/state.go NewID 同法，plan §6
// 简写「NewID() string」的 err 返回值据此补齐）。
func NewID() (string, error) {
	raw := make([]byte, 16)
	if _, err := rand.Read(raw); err != nil {
		return "", fmt.Errorf("files: read random: %w", err)
	}
	return IDPrefix + base64.RawURLEncoding.EncodeToString(raw), nil
}

// CreateForSession 为会话批量落 files 行（Q8：/pair 建会话后同请求内调用）。
// 单事务批量 INSERT 全成全败（半批属脏态）；hash_algo/transferred_bytes 依赖列
// 默认值（'blake3'/0，0003 迁移）、mime 恒不写（请求体无该字段 → NULL）；hash
// 空串归 NULL（列可空，「请求未携带」与「空哈希」同语义）。now 形参按 plan §6
// 签名逐字保留——SRS files 表无时间列（schema 逐字），当前无落点，供后续单元
// 扩列时零签名变更。
func (s *Service) CreateForSession(ctx context.Context, sessionID string, in []InputFile, now time.Time) error {
	_ = now // 见函数注释：SRS files schema 无时间列，形参为 plan §6 签名逐字保留
	tx, err := s.DB.Begin(ctx)
	if err != nil {
		return err
	}
	defer func() { _ = tx.Rollback(ctx) }()
	for _, f := range in {
		id, err := NewID()
		if err != nil {
			return err
		}
		var hash any
		if f.Hash != "" {
			hash = f.Hash
		}
		if _, err := tx.Exec(ctx,
			`INSERT INTO files (file_id, session_id, rel_path, size, hash, state)
			 VALUES ($1, $2, $3, $4, $5, $6)`,
			id, sessionID, f.RelPath, f.Size, hash, StatePending); err != nil {
			return err
		}
	}
	return tx.Commit(ctx)
}

// UpsertMetadata 供 POST /sessions/{id}/files 端点补登元数据（plan §7 时序 4）：
// plain INSERT——无 ON CONFLICT，重复 rel_path 允许（REVISION v1.3 A7 语义登记；
// 函数名沿 plan 字面，语义以本注释与 A7 为准）。批量同事务全成全败，与
// CreateForSession 同口径；hash 归一与默认列依赖亦同。
func (s *Service) UpsertMetadata(ctx context.Context, sessionID string, in []InputFile) error {
	tx, err := s.DB.Begin(ctx)
	if err != nil {
		return err
	}
	defer func() { _ = tx.Rollback(ctx) }()
	for _, f := range in {
		id, err := NewID()
		if err != nil {
			return err
		}
		var hash any
		if f.Hash != "" {
			hash = f.Hash
		}
		if _, err := tx.Exec(ctx,
			`INSERT INTO files (file_id, session_id, rel_path, size, hash, state)
			 VALUES ($1, $2, $3, $4, $5, $6)`,
			id, sessionID, f.RelPath, f.Size, hash, StatePending); err != nil {
			return err
		}
	}
	return tx.Commit(ctx)
}
