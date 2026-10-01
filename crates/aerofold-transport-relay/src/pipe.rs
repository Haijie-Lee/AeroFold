//! 进程内有界 SPSC 管道（poll 级）——`RelayConn`（AsyncRead/AsyncWrite 面）与内部任务组的桥。
//!
//! 不用 tokio mpsc 的原因：其 `Sender` 无公开 poll API，而 `poll_write` 必须在 poll 域完成
//! 入队 + waker 挂接（满时 Pending 且写侧 pop 后能唤醒我们）。自实现两个方向各 ~百行，
//! 换 poll 级语义 + 关闭传播（对端 drop → 本侧 recv 得 None / send 得 Closed，任务自然退出）。
//!
//! 并发模型：SPSC 单向；std Mutex 只护 VecDeque 与 waker 槽，临界区内无 await（A.2⑤
//! 「同侧单任务轮询」约束由此上游保证：每根管道恰一生产者一消费者）。

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll, Waker};

struct Inner<T> {
    q: VecDeque<T>,
    cap: usize,
    tx_open: bool,
    rx_open: bool,
    tx_waker: Option<Waker>, // 满时挂；rx pop 后唤醒
    rx_waker: Option<Waker>, // 空时挂；tx push 后唤醒
}

pub(crate) struct PipeTx<T> {
    shared: Arc<Mutex<Inner<T>>>,
}

pub(crate) struct PipeRx<T> {
    shared: Arc<Mutex<Inner<T>>>,
}

pub(crate) fn pipe<T>(cap: usize) -> (PipeTx<T>, PipeRx<T>) {
    let shared = Arc::new(Mutex::new(Inner {
        q: VecDeque::new(),
        cap,
        tx_open: true,
        rx_open: true,
        tx_waker: None,
        rx_waker: None,
    }));
    (
        PipeTx {
            shared: Arc::clone(&shared),
        },
        PipeRx { shared },
    )
}

/// [`PipeTx::poll_send`] 的结果。`Full`/`Closed` 归还 item（poll 域不丢数据、不重复分配）。
pub(crate) enum PollSend<T> {
    Accepted,
    Full(T),
    Closed(T),
}

impl<T> PipeTx<T> {
    pub(crate) fn poll_send(&self, item: T, cx: &mut Context<'_>) -> PollSend<T> {
        let mut g = self.shared.lock().unwrap();
        if !g.rx_open || !g.tx_open {
            // tx 侧显式关闭（shutdown 先关入队口触发 writer 排干）后入队 = Closed
            return PollSend::Closed(item);
        }
        if g.q.len() >= g.cap {
            // 满挂 tx_waker；poll_recv 取走即唤醒（可靠：rx 持锁 pop 时必看到本 waker）
            g.tx_waker = Some(cx.waker().clone());
            return PollSend::Full(item);
        }
        g.q.push_back(item);
        if let Some(w) = g.rx_waker.take() {
            w.wake();
        }
        PollSend::Accepted
    }

    /// 任务侧便利封装（reader/writer task 在 async 域使用）。
    pub(crate) async fn send(&self, item: T) -> Result<(), T> {
        let mut slot = Some(item);
        std::future::poll_fn(|cx| {
            let item = slot.take().expect("poll_fn polled after ready");
            match self.poll_send(item, cx) {
                PollSend::Accepted => Poll::Ready(Ok(())),
                PollSend::Full(it) => {
                    slot = Some(it);
                    Poll::Pending
                }
                PollSend::Closed(it) => Poll::Ready(Err(it)),
            }
        })
        .await
    }

    /// 关写侧入队口（shutdown 排干语义的触发器）：既有队列可继续 recv 排空，
    /// 排空后 recv()=None（EOF 语义）；此后 poll_send 一律 Closed。
    pub(crate) fn close(&self) {
        let mut g = self.shared.lock().unwrap();
        g.tx_open = false;
        if let Some(w) = g.rx_waker.take() {
            w.wake();
        }
    }
}

impl<T> Drop for PipeTx<T> {
    fn drop(&mut self) {
        self.close();
    }
}

impl<T> PipeRx<T> {
    /// None = tx 侧关闭且队列已空（EOF 语义）。
    pub(crate) fn poll_recv(&self, cx: &mut Context<'_>) -> Poll<Option<T>> {
        let mut g = self.shared.lock().unwrap();
        match g.q.pop_front() {
            Some(item) => {
                if let Some(w) = g.tx_waker.take() {
                    w.wake();
                }
                Poll::Ready(Some(item))
            }
            None => {
                if !g.tx_open {
                    return Poll::Ready(None);
                }
                g.rx_waker = Some(cx.waker().clone());
                Poll::Pending
            }
        }
    }

    pub(crate) async fn recv(&self) -> Option<T> {
        std::future::poll_fn(|cx| self.poll_recv(cx)).await
    }

    fn close(&self) {
        let mut g = self.shared.lock().unwrap();
        g.rx_open = false;
        if let Some(w) = g.tx_waker.take() {
            w.wake();
        }
    }
}

impl<T> Drop for PipeRx<T> {
    fn drop(&mut self) {
        self.close();
    }
}

impl<T> Clone for PipeTx<T> {
    fn clone(&self) -> Self {
        PipeTx {
            shared: Arc::clone(&self.shared),
        }
    }
}

#[cfg(test)]
impl<T> PipeRx<T> {
    // 测试专用：显式关 rx（正常路径 rx 由 Drop 关闭）
    pub(crate) fn close_for_test(&self) {
        self.close();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn send_recv_round_trip_and_close_propagation() {
        let (tx, rx) = pipe::<u32>(2);
        tx.send(1).await.unwrap();
        assert_eq!(rx.recv().await, Some(1));
        drop(tx);
        // tx 关闭 → recv 排空后 None（EOF 语义）
        assert_eq!(rx.recv().await, None);
    }

    #[tokio::test]
    async fn capacity_backpressure_and_closed_send() {
        let (tx, rx) = pipe::<u32>(1);
        tx.send(7).await.unwrap();
        // 满塞：poll_send 归还 item 且 rx 消费后可重试
        let item = std::future::poll_fn(|cx| match tx.poll_send(8, cx) {
            PollSend::Full(it) => Poll::Ready(it),
            _ => panic!("expected Full"),
        })
        .await;
        assert_eq!(item, 8);
        assert_eq!(rx.recv().await, Some(7));
        tx.send(8).await.unwrap();
        // rx 关闭 → send 得 Err
        rx.close_for_test();
        assert!(tx.send(9).await.is_err());
    }
}
