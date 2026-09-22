package keys

import (
	"testing"
	"time"
)

// TestVerifySemaphoreCapacity 白盒钉死容量（编排 R2）：占满 MaxConcurrentVerify 槽后不可再入。
// 占满/释放严格配平，防污染同包其他用例的信号量余额。
func TestVerifySemaphoreCapacity(t *testing.T) {
	for i := 0; i < MaxConcurrentVerify; i++ {
		verifySem <- struct{}{}
	}
	select {
	case verifySem <- struct{}{}:
		<-verifySem // 归还误入的槽位再报失败，保持信号量配平
		t.Fatalf("占满 %d 槽后仍可再入：信号量容量超过 MaxConcurrentVerify", MaxConcurrentVerify)
	default:
	}
	for i := 0; i < MaxConcurrentVerify; i++ {
		<-verifySem
	}
}

// TestDeriveGoesThroughSemaphore 钉死 derive 的信号量接线顺序（plan Review Focus 5）：
// 占满 4 槽 → derive 发出 "before" 后阻塞在 acquire → "after" 不可达；
// 释放一槽 → "after" 可达。全程 channel 同步，零 sleep。
func TestDeriveGoesThroughSemaphore(t *testing.T) {
	origHook := verifyHook
	t.Cleanup(func() { verifyHook = origHook })

	// 缓冲 2：hook 触发方（derive 所在 goroutine）不被测试的接收速率反压
	stages := make(chan string, 2)
	verifyHook = func(stage string) { stages <- stage }

	for i := 0; i < MaxConcurrentVerify; i++ {
		verifySem <- struct{}{}
	}
	// held 跟踪测试自身当前持有的槽位数：释放给 derive 的 1 槽由 derive 的 defer 归还
	//（<-done 保证归还先于本清理执行），故清理只归还未出手的槽——精确配平防死锁。
	held := MaxConcurrentVerify
	defer func() {
		for i := 0; i < held; i++ {
			<-verifySem
		}
	}()

	h := newTestHasher()
	done := make(chan struct{})
	go func() {
		defer close(done)
		_, _ = h.Hash(fixedVectorPlaintext)
	}()

	// 阻塞等 "before"（acquire 前探针必达，channel 接收即同步点——零 sleep）
	if stage := <-stages; stage != "before" {
		t.Fatalf("derive 首个 hook 阶段 = %q，期望 %q", stage, "before")
	}
	// 信号量已满：断言 "after"（acquire 后探针）不可达
	select {
	case stage := <-stages:
		t.Fatalf("占满 %d 槽后 derive 仍越过信号量：收到 hook 阶段 %q", MaxConcurrentVerify, stage)
	default:
	}
	// 释放一槽 → derive 应获得槽位并发出 "after"（有界等待仅为失败快速反馈，非同步手段）
	<-verifySem
	held--
	select {
	case stage := <-stages:
		if stage != "after" {
			t.Fatalf("derive 后续 hook 阶段 = %q，期望 %q", stage, "after")
		}
	case <-time.After(10 * time.Second):
		t.Fatal("释放一槽后 derive 未越过信号量（after 探针超时未达）")
	}
	// 待 Argon2 派生 goroutine 结束再走 t.Cleanup 恢复钩子，防 verifyHook 复原与读取并发
	<-done
}
