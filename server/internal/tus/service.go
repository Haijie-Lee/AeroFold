// Package tus 实现 tus 1.0 降级信令接口的服务层（plan §6 tus 段 + §7 四时序，
// U-M1-05 Task 2）：Create 绑定 files.upload_id（复创语义 = 同 UPDATE 置
// transferred_bytes=0——Q13）、Patch 丢弃计数推进偏移（M1 零数据面——Q1）、
// Head 查偏移、Delete 解绑（file.state 不动、transferred_bytes 不清——Q13）。
// HTTP 面（头解析/信封/响应头）归 httpapi（Task 3）；本包五哨兵由其 errors.Is
// 映射——ErrNotFound → SESSION_NOT_FOUND/404、ErrConflict → SESSION_STATE_
// CONFLICT/409、ErrOffsetMismatch → UPLOAD_OFFSET_MISMATCH/409、ErrTooLarge →
// PAYLOAD_TOO_LARGE/413、ErrValidation → VALIDATION_FAILED/400（GC1 零新码）。
package tus

import (
	"context"
	"crypto/rand"
	"encoding/base64"
	"errors"
	"fmt"
	"io"
	"time"

	"github.com/jackc/pgx/v5"

	"github.com/Haijie-Lee/AeroFold/server/internal/files"
	"github.com/Haijie-Lee/AeroFold/server/internal/session"
	"github.com/Haijie-Lee/AeroFold/server/internal/store"
)

// 常量（plan §5 常量表 tus 段 = 数值唯一出处，其余一律引用常量名——R-CONTRACT-4）。
const (
	// IDPrefix 上传资源 id 前缀（R-ID-FORM 判例，files.NewID 同构）。
	IDPrefix = "upl_"
	// MaxPatchBytes 单次 PATCH body 上界 64 MiB（Q10 413 面禁滥用；单分片惯例 ≤64 MiB）。
	MaxPatchBytes = 64 * 1024 * 1024
	// TusVersion tus 1.0 官方版本号（Tus-Resumable 响应头载体，httpapi Task 3 消费；
	// 不实现扩展——无 Tus-Extension 头，Q1 M1 面）。
	TusVersion = "1.0.0"
)

// fileStateTransferring files.state 五值闭集（SRS §6.4，0003 CHECK 逐字）的推进态
// 字面值——files 包仅落地 StatePending 常量（其余推进态无写入方不落地），此处
// 不越权扩 files 包；与 files.StatePending 同供 fileStateGate 引用。
const fileStateTransferring = "transferring"

// 五哨兵：四个 plan §6 逐字 + ErrValidation 补位（§7 Create 时序含「file.SessionID
// == body.session_id，不一致 400」而 §6 哨兵清单只列 404/409 面——400 面无承载，
// 据行为契约 §7 增设，Task 3 映射 VALIDATION_FAILED；见 task-2-report 登记）。
var (
	ErrNotFound       = errors.New("tus: upload not found")
	ErrConflict       = errors.New("tus: upload state conflict")
	ErrOffsetMismatch = errors.New("tus: upload offset mismatch")
	ErrTooLarge       = errors.New("tus: payload too large")
	ErrValidation     = errors.New("tus: session_id does not match file")
)

// createGate Q10 状态门 Create 半边：session 仅 transferring（§9 矩阵列 1）。
func createGate(state string) bool { return state == session.StateTransferring }

// signalGate Q10 状态门 Patch/Head/Delete 共享半边：transferring|paused
// （§9 矩阵列 2-4；paused 会话的续传/查偏移/取消合法）。
func signalGate(state string) bool {
	return state == session.StateTransferring || state == session.StatePaused
}

// fileStateGate Create 的 file.state 门（§7）：∈ {pending, transferring}——
// verifying/completed/failed 禁复创，防终态文件计量被清零（plan §7 门注释逐字）。
func fileStateGate(state string) bool {
	return state == files.StatePending || state == fileStateTransferring
}

// translate files 包哨兵 → tus 哨兵（handler 只 errors.Is 本包哨兵——files 哨兵
// 不过包界，GC1 语义面归一；其余错误原样上抛属 500 面）。
func translate(err error) error {
	switch {
	case errors.Is(err, files.ErrNotFound):
		return ErrNotFound
	case errors.Is(err, files.ErrConflict):
		return ErrConflict
	default:
		return err
	}
}

// Service tus 降级信令服务（plan §6 逐字）：Files 注入——落库全程经 files 扩展
// 方法，不做跨包 SQL 复制；sessions 只读单查经 DB 直跑（不引 session.Service 依赖）。
type Service struct {
	DB    *store.Pool
	Files *files.Service
}

// NewService 装配入口（main.go Task 3 消费；plan §6 逐字——装配序在 files 之后）。
func NewService(db *store.Pool, filesSvc *files.Service) *Service {
	return &Service{DB: db, Files: filesSvc}
}

// NewID 生成 upl_ + 22 字符 base64url 随机 id（16B 经 RawURLEncoding 恰 22 字符
// 无填充；crypto/rand 失败直接报错不降级——files.NewID 同构，plan §6 简写
// 「NewID() string」的 err 返回值据此补齐）。
func NewID() (string, error) {
	raw := make([]byte, 16)
	if _, err := rand.Read(raw); err != nil {
		return "", fmt.Errorf("tus: read random: %w", err)
	}
	return IDPrefix + base64.RawURLEncoding.EncodeToString(raw), nil
}

// sessionState 只读单查 sessions.state（plan §9：session.Service.Get 的只读
// SELECT 形态去当事方谓词——当事方已由 files JOIN 校验，重复谓词属双维护）。
// 行消失（FK 级联竞态）→ ErrNotFound。
func (s *Service) sessionState(ctx context.Context, sessionID string) (string, error) {
	var state string
	if err := s.DB.QueryRow(ctx, `SELECT state FROM sessions WHERE session_id = $1`, sessionID).
		Scan(&state); err != nil {
		if errors.Is(err, pgx.ErrNoRows) {
			return "", fmt.Errorf("%w: session %s gone", ErrNotFound, sessionID)
		}
		return "", err
	}
	return state, nil
}

// Create 绑定上传资源（§7 Create 时序逐字）：ByIDForParty（404 面）→ sender 专属
// 比对（receiver → 404 不泄露存在性）→ SessionID 一致（400）→ uploadLength==Size
// （409）→ session 门 transferring（409）→ file.state 门 ∈{pending, transferring}
// （409——多文件会话中已终态的文件禁复创）→ 已绑定 409 → NewID → SetUploadIDAndReset
// （upload_id 回填 + transferred_bytes=0 同 UPDATE——Q13 复创语义；并发双 Create
// 守卫 0 行 → 409）。now 形参按 plan §6 签名逐字保留——files 表无时间列，无落点。
func (s *Service) Create(ctx context.Context, deviceID, sessionID, fileID string, uploadLength int64, now time.Time) (string, error) {
	_ = now // 见函数注释：SRS files schema 无时间列，形参为 plan §6 签名逐字保留
	file, err := s.Files.ByIDForParty(ctx, fileID, deviceID)
	if err != nil {
		return "", translate(err)
	}
	if file.SenderDeviceID != deviceID {
		return "", fmt.Errorf("%w: device %s is not the sender of file %s", ErrNotFound, deviceID, fileID)
	}
	if file.SessionID != sessionID {
		return "", fmt.Errorf("%w: file %s belongs to session %s, not %s", ErrValidation, fileID, file.SessionID, sessionID)
	}
	if uploadLength != file.Size {
		return "", fmt.Errorf("%w: upload length %d != file size %d", ErrConflict, uploadLength, file.Size)
	}
	state, err := s.sessionState(ctx, file.SessionID)
	if err != nil {
		return "", err
	}
	if !createGate(state) {
		return "", fmt.Errorf("%w: session state %q does not accept upload creation", ErrConflict, state)
	}
	if !fileStateGate(file.State) {
		return "", fmt.Errorf("%w: file state %q does not accept upload creation", ErrConflict, file.State)
	}
	if file.UploadID != nil {
		return "", fmt.Errorf("%w: file %s already has upload %s", ErrConflict, fileID, *file.UploadID)
	}
	id, err := NewID()
	if err != nil {
		return "", err
	}
	if err := s.Files.SetUploadIDAndReset(ctx, fileID, id); err != nil {
		return "", translate(err)
	}
	return id, nil
}

// readPatchBody 丢弃计数 PATCH body（M1 零数据面——Q1：服务端不落字节流只记账）。
// LimitReader 上界 MaxPatchBytes+1 多读 1 字节探测超界：恰 64 MiB 合法、+1 拒
// （R3 两格；ErrTooLarge → 413）。io.Copy 到 io.Discard——Service 层不触
// http.ResponseWriter，w 由 handler 持有（plan §7 Patch 注释逐字）。
func readPatchBody(body io.Reader) (int64, error) {
	n, err := io.Copy(io.Discard, io.LimitReader(body, MaxPatchBytes+1))
	if err != nil {
		return n, err
	}
	if n > MaxPatchBytes {
		return n, fmt.Errorf("%w: patch body %d exceeds %d bytes", ErrTooLarge, n, int64(MaxPatchBytes))
	}
	return n, nil
}

// Patch 推进偏移（§7 Patch 时序逐字）：ByUploadID（404 面）→ sender 专属比对
// （receiver → 404）→ 状态门 transferring|paused（409）→ 偏移对账（reqOffset !=
// 当前偏移 → ErrOffsetMismatch/409 UPLOAD_OFFSET_MISMATCH）→ 丢弃计数 → 单次
// 64 MiB 上界（413）→ 累计上界 old+n > Size（413——Upload-Length 已锁 size，超传
// 即脏计量）→ AdvanceOffset（迟到 PATCH 撞已 DELETE 的 upload → 0 行 → 409）。
// 返回推进后的新偏移。
func (s *Service) Patch(ctx context.Context, deviceID, uploadID string, reqOffset int64, body io.Reader, now time.Time) (int64, error) {
	_ = now // 同 Create：files 表无时间列，形参为 plan §6 签名逐字保留
	file, err := s.Files.ByUploadID(ctx, uploadID)
	if err != nil {
		return 0, translate(err)
	}
	if file.SenderDeviceID != deviceID {
		return 0, fmt.Errorf("%w: device %s is not the sender of upload %s", ErrNotFound, deviceID, uploadID)
	}
	state, err := s.sessionState(ctx, file.SessionID)
	if err != nil {
		return 0, err
	}
	if !signalGate(state) {
		return 0, fmt.Errorf("%w: session state %q does not accept patch", ErrConflict, state)
	}
	if reqOffset != file.TransferredBytes {
		return 0, fmt.Errorf("%w: request offset %d != current offset %d", ErrOffsetMismatch, reqOffset, file.TransferredBytes)
	}
	n, err := readPatchBody(body)
	if err != nil {
		return 0, err
	}
	if file.TransferredBytes+n > file.Size {
		return 0, fmt.Errorf("%w: %d+%d exceeds upload length %d", ErrTooLarge, file.TransferredBytes, n, file.Size)
	}
	newOffset := file.TransferredBytes + n
	if err := s.Files.AdvanceOffset(ctx, file.FileID, newOffset); err != nil {
		return 0, translate(err)
	}
	return newOffset, nil
}

// isParty 当事方复核（Head/Delete 共享）：deviceID ∈ {sender, receiver}——双当事方
// 端点（§4.1）；无关三方 → 404 不泄露存在性。
func isParty(file files.FileRow, deviceID string) bool {
	return deviceID == file.SenderDeviceID || deviceID == file.ReceiverDeviceID
}

// Head 查偏移（§7 Head 时序逐字）：ByUploadID → 当事方复核（404 面）→ 状态门
// transferring|paused（409，Q10）→ 返回 (当前偏移, Upload-Length=files.size)。
// 响应头（Upload-Offset-Authority: receiver-reported 等）归 httpapi Task 3。
func (s *Service) Head(ctx context.Context, deviceID, uploadID string) (int64, int64, error) {
	file, err := s.Files.ByUploadID(ctx, uploadID)
	if err != nil {
		return 0, 0, translate(err)
	}
	if !isParty(file, deviceID) {
		return 0, 0, fmt.Errorf("%w: device %s is not a party of upload %s", ErrNotFound, deviceID, uploadID)
	}
	state, err := s.sessionState(ctx, file.SessionID)
	if err != nil {
		return 0, 0, err
	}
	if !signalGate(state) {
		return 0, 0, fmt.Errorf("%w: session state %q does not accept head", ErrConflict, state)
	}
	return file.TransferredBytes, file.Size, nil
}

// Delete 取消上传（§7 Delete 时序逐字）：门面与 Head 全同 → SetUploadID(nil)
// 清绑（Q13：file.state 不动、transferred_bytes 不清——Create 复创时才重置）。
func (s *Service) Delete(ctx context.Context, deviceID, uploadID string, now time.Time) error {
	_ = now // 同 Create：files 表无时间列，形参为 plan §6 签名逐字保留
	file, err := s.Files.ByUploadID(ctx, uploadID)
	if err != nil {
		return translate(err)
	}
	if !isParty(file, deviceID) {
		return fmt.Errorf("%w: device %s is not a party of upload %s", ErrNotFound, deviceID, uploadID)
	}
	state, err := s.sessionState(ctx, file.SessionID)
	if err != nil {
		return err
	}
	if !signalGate(state) {
		return fmt.Errorf("%w: session state %q does not accept delete", ErrConflict, state)
	}
	return s.Files.SetUploadID(ctx, file.FileID, nil)
}
