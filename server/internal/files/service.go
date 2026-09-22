// Package files 实现 files 表的元数据持久化（plan §6 internal/files 段 + Task 1 ②）：
// /pair 建会话后同请求内批量落行（Q8：不可逆副作用排在推送之前），POST
// /sessions/{id}/files 端点补登元数据。ID 形态 = file_ + 22 字符 base64url
// （R-ID-FORM 判例，与 sess_/dev_/key_ 同构；R-M3：NewID 归本包）。
package files

import (
	"context"
	"crypto/rand"
	"encoding/base64"
	"errors"
	"fmt"
	"time"

	"github.com/jackc/pgx/v5"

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

// 两哨兵（U-M1-05 Task 2 tus 扩展；session/diag 包哨兵同构）：ErrNotFound →
// 404 面（ByIDForParty 查无或非当事方、ByUploadID 无主——不泄露存在性）；
// ErrConflict → 条件 UPDATE 0 行受影响面（SetUploadIDAndReset 并发双 Create、
// AdvanceOffset 迟到 PATCH）。HTTP 映射由 tus.Service 归一为其哨兵后转
// httpapi（Task 3），本包哨兵不外泄过包界。
var (
	ErrNotFound = errors.New("files: file not found")
	ErrConflict = errors.New("files: upload binding conflict")
)

// FileRow tus 降级信令面的文件行投影（plan §6 files 段逐字）：四 id 列经 JOIN
// sessions 取得——Sender/ReceiverDeviceID 供 sender 专属校验（Create/Patch）与
// 当事方复核（Head/Delete），SessionID 供 tus 复核请求体 session_id 一致性。
// UploadID 可空指针直承列（NULL = 未绑定，Create 幂等 409 门与 Delete 清绑判据）。
type FileRow struct {
	FileID, SessionID, SenderDeviceID, ReceiverDeviceID string
	Size                                                int64
	State                                               string
	UploadID                                            *string
	TransferredBytes                                    int64
}

// fileCols 为 FileRow 读投影（f=files / s=sessions 别名；列序与 scanFileRow 一致）。
const fileCols = `f.file_id, f.session_id, s.sender_device_id, s.receiver_device_id, f.size, f.state, f.upload_id, f.transferred_bytes`

// scanFileRow 从单行扫描投影（session.scanRecord 判例同构：pgx.Row 与 pgx.Rows
// 同构 Scan 面）。
func scanFileRow(row interface{ Scan(...any) error }) (FileRow, error) {
	var r FileRow
	if err := row.Scan(&r.FileID, &r.SessionID, &r.SenderDeviceID, &r.ReceiverDeviceID,
		&r.Size, &r.State, &r.UploadID, &r.TransferredBytes); err != nil {
		return FileRow{}, err
	}
	return r, nil
}

// ByIDForParty 返回 deviceID 为当事方（sender 或 receiver）可见的文件行；非当事方
// 与查无同归 ErrNotFound（session.Get 判例：不泄露存在性——receiver/无关三方在
// tus.Create 的 404 面由此列统一）。
func (s *Service) ByIDForParty(ctx context.Context, fileID, deviceID string) (FileRow, error) {
	row, err := scanFileRow(s.DB.QueryRow(ctx,
		`SELECT `+fileCols+` FROM files f JOIN sessions s ON s.session_id = f.session_id
		  WHERE f.file_id = $1 AND $2 IN (s.sender_device_id, s.receiver_device_id)`,
		fileID, deviceID))
	if errors.Is(err, pgx.ErrNoRows) {
		return FileRow{}, ErrNotFound
	}
	if err != nil {
		return FileRow{}, err
	}
	return row, nil
}

// ByUploadID 按 tus 上传资源 id 点查文件行（PATCH/HEAD/DELETE 的 404 面；idx_
// files_upload_id 索引承高频点查——0004 迁移更正⑤）。无主 upload → ErrNotFound。
func (s *Service) ByUploadID(ctx context.Context, uploadID string) (FileRow, error) {
	row, err := scanFileRow(s.DB.QueryRow(ctx,
		`SELECT `+fileCols+` FROM files f JOIN sessions s ON s.session_id = f.session_id
		  WHERE f.upload_id = $1`, uploadID))
	if errors.Is(err, pgx.ErrNoRows) {
		return FileRow{}, ErrNotFound
	}
	if err != nil {
		return FileRow{}, err
	}
	return row, nil
}

// SetUploadID 置/清上传绑定（Delete 的解绑落点；NULL = 清绑——Q13：file.state
// 不动、transferred_bytes 不清，复创时由 SetUploadIDAndReset 重置）。无条件 UPDATE：
// 404 面已由调用方先行校验，行消失属 FK 级联竞态，静默成功无害（解绑幂等）。
func (s *Service) SetUploadID(ctx context.Context, fileID string, uploadID *string) error {
	_, err := s.DB.Exec(ctx, `UPDATE files SET upload_id = $2 WHERE file_id = $1`, fileID, uploadID)
	return err
}

// SetUploadIDAndReset Create 专用：upload_id=$2 + transferred_bytes=0 同 UPDATE
// （Q13 复创语义——201 Upload-Offset: 0 与库内一致）。WHERE upload_id IS NULL 守卫
// 并发双 Create（R8 缓解落点：竞态败者 0 行受影响 → ErrConflict，不覆盖胜者 id）。
func (s *Service) SetUploadIDAndReset(ctx context.Context, fileID, uploadID string) error {
	tag, err := s.DB.Exec(ctx,
		`UPDATE files SET upload_id = $2, transferred_bytes = 0
		  WHERE file_id = $1 AND upload_id IS NULL`, fileID, uploadID)
	if err != nil {
		return err
	}
	if tag.RowsAffected() == 0 {
		return fmt.Errorf("%w: file %s already bound to another upload", ErrConflict, fileID)
	}
	return nil
}

// AdvanceOffset 推进已绑定文件的偏移（Patch 落点）：transferred_bytes=$2 +
// state 'pending'→'transferring' 同条件 UPDATE（Q13 触发点——首片推进时文件行
// 随迁，两态均属 SRS files.state 五值闭集、CHECK 兜底；已 transferring 行幂等
// 保持）。WHERE upload_id IS NOT NULL：upload 已 DELETE 的迟到 PATCH 静默失效
// （0 行 → ErrConflict，脏计量不落库——R8 条件 UPDATE 同族）。
func (s *Service) AdvanceOffset(ctx context.Context, fileID string, newOffset int64) error {
	tag, err := s.DB.Exec(ctx,
		`UPDATE files SET transferred_bytes = $2,
		        state = CASE WHEN state = 'pending' THEN 'transferring' ELSE state END
		  WHERE file_id = $1 AND upload_id IS NOT NULL`, fileID, newOffset)
	if err != nil {
		return err
	}
	if tag.RowsAffected() == 0 {
		return fmt.Errorf("%w: file %s has no bound upload", ErrConflict, fileID)
	}
	return nil
}
