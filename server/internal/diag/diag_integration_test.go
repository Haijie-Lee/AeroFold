//go:build integration

// diag Service 集成测试（Task 1 补充，真库验证 Start/Submit/Snapshot SQL 与配额
// 时序——brief ④ 枚举之外的有效性加固：Submit 的 COALESCE 条件更新、NUMERIC
// ::text 读回、quotaExceeded 真值路径单测矩阵覆盖不到）。DATABASE_URL 未设时
// skip——CI integration job 真跑；判例同 session_integration_test。
package diag_test

import (
	"context"
	"crypto/rand"
	"crypto/sha256"
	"encoding/base64"
	"encoding/hex"
	"errors"
	"os"
	"testing"
	"time"

	"github.com/Haijie-Lee/AeroFold/server/internal/diag"
	"github.com/Haijie-Lee/AeroFold/server/internal/store"
)

// itNow 全部测试的注入时钟原点（started_at 落此值，24h 配额窗以它回看——零 sleep）。
var itNow = time.Date(2026, 9, 22, 12, 0, 0, 0, time.UTC)

// newDiag 组装真实 PG 依赖的 diag.Service（Migrate 幂等可重复执行）。
func newDiag(t *testing.T) (*diag.Service, *store.Pool) {
	t.Helper()
	dsn := os.Getenv("DATABASE_URL")
	if dsn == "" {
		t.Skip("DATABASE_URL not set")
	}
	pool, err := store.NewPool(context.Background(), dsn)
	if err != nil {
		t.Fatalf("NewPool: %v", err)
	}
	t.Cleanup(pool.Close)
	db, err := pool.SQLDB()
	if err != nil {
		t.Fatalf("SQLDB: %v", err)
	}
	defer func() { _ = db.Close() }()
	if err := store.Migrate(context.Background(), db); err != nil {
		t.Fatalf("Migrate: %v", err)
	}
	return diag.NewService(pool), pool
}

// itDevice 插入一台测试设备（session_integration_test itDevice 判例同构）。
func itDevice(t *testing.T, pool *store.Pool) string {
	t.Helper()
	ctx := context.Background()
	idRaw, keyRaw := make([]byte, 16), make([]byte, 32)
	if _, err := rand.Read(idRaw); err != nil {
		t.Fatalf("rand.Read: %v", err)
	}
	if _, err := rand.Read(keyRaw); err != nil {
		t.Fatalf("rand.Read: %v", err)
	}
	deviceID := "dev_" + base64.RawURLEncoding.EncodeToString(idRaw)
	fp := sha256.Sum256(keyRaw)
	if _, err := pool.Exec(ctx,
		`INSERT INTO devices (device_id, public_key, fingerprint, platform, name) VALUES ($1, $2, $3, 'test', 'diag-it')`,
		deviceID, keyRaw, hex.EncodeToString(fp[:])); err != nil {
		t.Fatalf("insert device: %v", err)
	}
	// 设备行清理注册（LIFO 晚执行）：link_checks.device_id/peer_device_id FK 指向
	// 本表，依赖行（itStart 后注册）先删，本清理才不撞 23503；删除失败经 t.Errorf
	// 上浮——静默丢错会留死数据且无人知晓
	t.Cleanup(func() {
		if _, err := pool.Exec(ctx, `DELETE FROM devices WHERE device_id = $1`, deviceID); err != nil {
			t.Errorf("cleanup device %s: %v", deviceID, err)
		}
	})
	return deviceID
}

// itStart 发起一单体检并返回 check_id（Seed 侧写，断言归各测试本体）。同事务外
// 的行副作用在此注册清理（后注册 → LIFO 先跑，先于 itDevice 的 devices 清理）。
func itStart(t *testing.T, svc *diag.Service, deviceID, peerID string) string {
	t.Helper()
	res, err := svc.Start(context.Background(), deviceID,
		diag.StartInput{Profile: "quick", PeerDeviceID: peerID}, itNow)
	if err != nil {
		t.Fatalf("Start: %v", err)
	}
	t.Cleanup(func() {
		if _, err := svc.DB.Exec(context.Background(), `DELETE FROM link_checks WHERE check_id = $1`, res.CheckID); err != nil {
			t.Errorf("cleanup link_checks %s: %v", res.CheckID, err)
		}
	})
	return res.CheckID
}

// i64 取址助手（probe_bytes 三态入参用）。
func i64(v int64) *int64 { return &v }

// TestDiagStartSubmitSnapshot 全链路：发起 → 部分上报（仅 mbps+计量，空字段不更新）
// → 快照派生 completed；已 completed 再上报 → ErrConflict；无关设备/不存在 → ErrNotFound。
func TestDiagStartSubmitSnapshot(t *testing.T) {
	svc, pool := newDiag(t)
	ctx := context.Background()
	deviceID, peerID := itDevice(t, pool), itDevice(t, pool)

	res, err := svc.Start(ctx, deviceID, diag.StartInput{Profile: "quick", PeerDeviceID: peerID}, itNow)
	if err != nil {
		t.Fatalf("Start: %v", err)
	}
	// 直调 svc.Start（非 itStart——本测试需断言 EstBytes/EstSeconds/NeedConfirm），
	// 行清理同链注册：LIFO 先于 itDevice 的 devices 清理，23503 不可达；失败上浮
	t.Cleanup(func() {
		if _, err := svc.DB.Exec(ctx, `DELETE FROM link_checks WHERE check_id = $1`, res.CheckID); err != nil {
			t.Errorf("cleanup link_checks %s: %v", res.CheckID, err)
		}
	})
	if len(res.CheckID) != 36 {
		t.Fatalf("CheckID len = %d, want 36（UUIDv4 带连字符）", len(res.CheckID))
	}
	if res.EstBytes != 30_000_000 || res.EstSeconds != 10 || res.NeedConfirm {
		t.Errorf("Start quick = (%d, %d, %v), want (30000000, 10, false)", res.EstBytes, res.EstSeconds, res.NeedConfirm)
	}

	// 部分上报：mbps + up 计量 + 结论 bottleneck；其余字段 nil/空串不得抹写既有值
	err = svc.Submit(ctx, deviceID, diag.SubmitInput{
		CheckID:      res.CheckID,
		UplinkMbps:   strPtrOf("3.5"),
		ProbeBytesUp: i64(100),
		Bottleneck:   "uplink",
	}, itNow)
	if err != nil {
		t.Fatalf("Submit: %v", err)
	}

	sn, err := svc.Snapshot(ctx, res.CheckID, deviceID)
	if err != nil {
		t.Fatalf("Snapshot: %v", err)
	}
	if sn.Status != "completed" {
		t.Errorf("Status = %q, want completed（四字段任一非空）", sn.Status)
	}
	// "3.5" → NUMERIC(8,2) → ::text "3.50"（十进制串读回，§6 Snapshot 口径）
	if sn.UplinkMbps == nil || *sn.UplinkMbps != "3.50" {
		t.Errorf("UplinkMbps = %v, want \"3.50\"", sn.UplinkMbps)
	}
	if sn.DownlinkMbps != nil || sn.RecommendedPath != nil {
		t.Errorf("DownlinkMbps/RecommendedPath = %v/%v, want nil/nil（未上报列保持 NULL）", sn.DownlinkMbps, sn.RecommendedPath)
	}
	if sn.Bottleneck == nil || *sn.Bottleneck != "uplink" {
		t.Errorf("Bottleneck = %v, want \"uplink\"", sn.Bottleneck)
	}
	if sn.EstSeconds != 10 {
		t.Errorf("EstSeconds = %d, want 10（派生值 quick）", sn.EstSeconds)
	}
	if sn.ProbeBytesUp == nil || *sn.ProbeBytesUp != 100 || *sn.ProbeBytesDown != 0 || *sn.ProbeBytesViaRelay != 0 {
		t.Errorf("probe bytes = %v/%v/%v, want 100/0/0（未携带列不被清零）",
			sn.ProbeBytesUp, sn.ProbeBytesDown, sn.ProbeBytesViaRelay)
	}

	// 已 completed 再上报 → ErrConflict（谓词复检，409 面）
	err = svc.Submit(ctx, deviceID, diag.SubmitInput{CheckID: res.CheckID, Bottleneck: "disk"}, itNow)
	if !errors.Is(err, diag.ErrConflict) {
		t.Errorf("second Submit err = %v, want ErrConflict", err)
	}

	// 无关设备查/报同归 ErrNotFound（404 面，不泄露存在性）
	if _, err := svc.Snapshot(ctx, res.CheckID, peerID); !errors.Is(err, diag.ErrNotFound) {
		t.Errorf("Snapshot by non-owner err = %v, want ErrNotFound", err)
	}
	err = svc.Submit(ctx, peerID, diag.SubmitInput{CheckID: res.CheckID, Bottleneck: "disk"}, itNow)
	if !errors.Is(err, diag.ErrNotFound) {
		t.Errorf("Submit by non-owner err = %v, want ErrNotFound", err)
	}
}

// TestDiagSubmitQuota 配额三段：累计恰至限额边界不拒（严格大于）→ 再报 1 字节拒
// 且不落表（ErrQuotaExceeded，行保持 in_progress、计量不被部分写入）。
func TestDiagSubmitQuota(t *testing.T) {
	svc, pool := newDiag(t)
	ctx := context.Background()
	deviceID, peerID := itDevice(t, pool), itDevice(t, pool)

	// 第一单：via_relay=7 落表（仅计量不写结论列 → 仍 in_progress，合法部分上报）
	checkA := itStart(t, svc, deviceID, peerID)
	if err := svc.Submit(ctx, deviceID, diag.SubmitInput{CheckID: checkA, ProbeBytesViaRelay: i64(7)}, itNow); err != nil {
		t.Fatalf("Submit A: %v", err)
	}

	// 第二单：incoming = quota-7 → sum 恰等于限额，边界不拒（谓词严格大于）
	checkB := itStart(t, svc, deviceID, peerID)
	err := svc.Submit(ctx, deviceID, diag.SubmitInput{
		CheckID: checkB, ProbeBytesViaRelay: i64(diag.RelayQuotaBytes - 7)}, itNow)
	if err != nil {
		t.Fatalf("Submit B（恰边界）: %v", err)
	}

	// 第三单：再报 1 字节 → quota+1 > quota → 拒且不落表
	checkC := itStart(t, svc, deviceID, peerID)
	err = svc.Submit(ctx, deviceID, diag.SubmitInput{CheckID: checkC, ProbeBytesViaRelay: i64(1)}, itNow)
	if !errors.Is(err, diag.ErrQuotaExceeded) {
		t.Fatalf("Submit C err = %v, want ErrQuotaExceeded", err)
	}
	sn, err := svc.Snapshot(ctx, checkC, deviceID)
	if err != nil {
		t.Fatalf("Snapshot C: %v", err)
	}
	if sn.Status != "in_progress" || *sn.ProbeBytesViaRelay != 0 {
		t.Errorf("C after reject = (%q, via_relay %d), want (in_progress, 0——429 不落表)", sn.Status, *sn.ProbeBytesViaRelay)
	}

	// 独立设备不受他人配额牵连（窗口按 device_id 圈定）
	checkD := itStart(t, svc, peerID, deviceID)
	err = svc.Submit(ctx, peerID, diag.SubmitInput{CheckID: checkD, ProbeBytesViaRelay: i64(1)}, itNow)
	if err != nil {
		t.Errorf("Submit D（他人设备）err = %v, want nil（配额按设备隔离）", err)
	}
}

// TestDiagNATTypeProjection nat_type 读投影两向（U-M2-04 T5）：Submit 带
// NATType=nat2 → Snapshot 读出 nat2；不带（仅计量字段的合法部分上报）→ 列保持
// NULL 读 nil——COALESCE 不更新既有 NULL 的读面锚。
func TestDiagNATTypeProjection(t *testing.T) {
	svc, pool := newDiag(t)
	ctx := context.Background()
	deviceID, peerID := itDevice(t, pool), itDevice(t, pool)

	// 带 NATType：nat_type 非结论列不参与 completed 谓词，单字段上报合法
	withNAT := itStart(t, svc, deviceID, peerID)
	if err := svc.Submit(ctx, deviceID, diag.SubmitInput{CheckID: withNAT, NATType: "nat2"}, itNow); err != nil {
		t.Fatalf("Submit(nat2): %v", err)
	}
	sn, err := svc.Snapshot(ctx, withNAT, deviceID)
	if err != nil {
		t.Fatalf("Snapshot(nat2): %v", err)
	}
	if sn.NATType == nil || *sn.NATType != "nat2" {
		t.Errorf("NATType = %v, want \"nat2\"", sn.NATType)
	}

	// 不带 NATType：快照读 nil
	noNAT := itStart(t, svc, deviceID, peerID)
	if err := svc.Submit(ctx, deviceID, diag.SubmitInput{CheckID: noNAT, ProbeBytesUp: i64(1)}, itNow); err != nil {
		t.Fatalf("Submit(no nat): %v", err)
	}
	sn, err = svc.Snapshot(ctx, noNAT, deviceID)
	if err != nil {
		t.Fatalf("Snapshot(nil): %v", err)
	}
	if sn.NATType != nil {
		t.Errorf("NATType = %v, want nil（未上报列保持 NULL）", sn.NATType)
	}
}

// strPtrOf 取址助手（与 diag 包内测试助手同名异包，各自独立）。
func strPtrOf(s string) *string { return &s }
