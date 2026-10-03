//! 取消令牌（tokio::sync::Notify 自封装）。选型依据：契约签名词面为
//! tokio_util::sync::CancellationToken，但仓内无 tokio_util（crates/、client/
//! 全文 grep 零命中，Cargo.lock 无该 crate）——按 brief 预案「不许新依赖」走
//! 自封装，保持 `run_checkup(opts, cancel: CancellationToken)` 契约签名逐字。
//! concern：与 tokio_util 官方令牌的 API 子集对齐（new/cancel/is_cancelled/
//! cancelled/Clone），C3/C4 若引入 tokio_util 可平替（report 已记）。
//!
//! 并发语义：cancel() 双播（notify_one 存票 + notify_waiters 广播）——存票保
//! 「先 cancel 后注册」立即返回；广播保并发多消费者（C4 双向 await）全醒；
//! cancelled() 先查位再注册，竞争窗由存票补。

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

/// 取消令牌：克隆共享状态，cancel() 幂等。
#[derive(Debug, Clone, Default)]
pub struct CancellationToken {
    inner: Arc<Inner>,
}

#[derive(Debug, Default)]
struct Inner {
    cancelled: AtomicBool,
    notify: tokio::sync::Notify,
}

impl CancellationToken {
    pub fn new() -> Self {
        Self::default()
    }

    /// 置取消位并唤醒全部等待者；幂等（重复 cancel 不再 notify——存票语义下
    /// 多余的 notify_one 会留下幽灵 permit 污染后续注册者）。双播：notify_one
    /// 存票保「注册晚于 cancel」不丢唤醒；notify_waiters 广播保并发多消费者
    /// （C4 双向 await cancelled()）全部醒来（审查 M-1）。
    pub fn cancel(&self) {
        if !self.inner.cancelled.swap(true, Ordering::SeqCst) {
            self.inner.notify.notify_one();
            self.inner.notify.notify_waiters();
        }
    }

    pub fn is_cancelled(&self) -> bool {
        self.inner.cancelled.load(Ordering::SeqCst)
    }

    /// 等待取消。先查位再注册等待者：cancel() 与注册竞争时，notify_one 的
    /// 存票语义保证 registered-after-cancel 的等待者立即醒来（不丢唤醒）。
    pub async fn cancelled(&self) {
        if self.is_cancelled() {
            return;
        }
        self.inner.notify.notified().await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 预先 cancel 后 cancelled() 立即返回——存票语义的注册后不丢唤醒锚。
    #[tokio::test]
    async fn cancelled_resolves_after_pre_cancel() {
        let token = CancellationToken::new();
        assert!(!token.is_cancelled());
        token.cancel();
        assert!(token.is_cancelled());
        // 注册晚于 cancel：notify_one 已存票，立即醒来（此断言若失效即死锁超时炸测）
        tokio::time::timeout(std::time::Duration::from_millis(100), token.cancelled())
            .await
            .expect("pre-cancelled token must resolve cancelled() immediately");
    }

    /// cancel 幂等 + 克隆共享取消位。
    #[tokio::test]
    async fn cancel_idempotent_and_shared_across_clone() {
        let token = CancellationToken::new();
        let clone = token.clone();
        token.cancel();
        token.cancel(); // 第二次不得 panic/副作用
        assert!(clone.is_cancelled());
        tokio::time::timeout(std::time::Duration::from_millis(100), clone.cancelled())
            .await
            .expect("clone must observe cancellation");
    }

    /// 未取消时 cancelled() 挂起（100ms 窗口内不得醒来）。
    #[tokio::test]
    async fn cancelled_pends_until_cancel() {
        let token = CancellationToken::new();
        let result =
            tokio::time::timeout(std::time::Duration::from_millis(100), token.cancelled()).await;
        assert!(
            result.is_err(),
            "uncancelled token must keep cancelled() pending"
        );
    }

    /// 并发多消费者全醒（审查 M-1 锚）：两个 cancelled() 同时挂起，cancel()
    /// 广播后双双在窗口内返回——C4 双向 await 的前置保证。
    #[tokio::test]
    async fn cancel_wakes_all_concurrent_waiters() {
        let token = CancellationToken::new();
        let (a, b) = (token.clone(), token.clone());
        let fa = tokio::spawn(async move {
            tokio::time::timeout(std::time::Duration::from_millis(500), a.cancelled())
                .await
                .is_ok()
        });
        let fb = tokio::spawn(async move {
            tokio::time::timeout(std::time::Duration::from_millis(500), b.cancelled())
                .await
                .is_ok()
        });
        tokio::time::sleep(std::time::Duration::from_millis(50)).await; // 先注册后取消
        token.cancel();
        assert!(fa.await.unwrap(), "waiter A must be woken by broadcast");
        assert!(fb.await.unwrap(), "waiter B must be woken by broadcast");
    }
}
