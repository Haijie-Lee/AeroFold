// reporter.go — SEC-05 SEC-S4 会话终局上报：hub OnSessionEnd 载荷经有界队列交给单
// 消费者 goroutine，POST srv /api/v1/internal/relay-usage（消费面=T2 已产端点）。
//
// G5 连带命脉：OnSessionEnd 是 hub 收尾链上的锁外回调——回调线程只做非阻塞 enqueue
// （select-default），全部网络 IO 在消费者单 goroutine；回调内做 HTTP 会把 hub 收尾
// 链拖进 5s 超时窗（收尾链被阻塞即全链自锁死，P0-2 同型）。
package main

import (
	"bytes"
	"encoding/json"
	"fmt"
	"io"
	"log/slog"
	"net/http"
	"sync"
	"time"

	"github.com/Haijie-Lee/AeroFold/server/internal/relay"
)

const (
	reportQueueCap    = 256                                 // 有界队列（plan 契约）：满=drop 不反压 hub 收尾链
	reportHTTPTimeout = 5 * time.Second                     // 单次 POST 超时
	reportRetryWait   = 2 * time.Second                     // 失败重试退避（恰一次）
	reportCloseWait   = reportHTTPTimeout + reportRetryWait // Close 排空上限 7s
)

// reportPayload 上报体（契约逐字节 `{"sid":"...","bytes_total":N}`——struct 字段序即
// marshal 序；map 形态会被 encoding/json 按键序重排，打破字节契约）。
type reportPayload struct {
	SID        string `json:"sid"`
	BytesTotal int64  `json:"bytes_total"`
}

type reporter struct {
	url   string
	token string
	queue chan relay.SessionEndStats
	stop  chan struct{} // Close 停信号（禁 close(queue)——收队后 Report 仍可能并发入队）
	done  chan struct{} // 消费者退出信号（Close 的等待面）
	// retryBackoff 重试退避：出厂 reportRetryWait。消费者只在 channel 接收之后读——
	// 测试于首次 Report 前注入短值，由 send→recv 建立先写后读序，无数据竞态
	retryBackoff time.Duration
	httpClient   *http.Client
	closeOnce    sync.Once
}

// newReporter 上报器装配：token 空=特性关（nil，newApp 据此跳过 OnSessionEnd 接线，
// 保住「空 token → hub 零回调」链路）；非 nil 起单消费者 goroutine。
func newReporter(url, token string) *reporter {
	if token == "" {
		return nil
	}
	r := &reporter{
		url:          url,
		token:        token,
		queue:        make(chan relay.SessionEndStats, reportQueueCap),
		stop:         make(chan struct{}),
		done:         make(chan struct{}),
		retryBackoff: reportRetryWait,
		httpClient:   &http.Client{Timeout: reportHTTPTimeout},
	}
	go r.consume()
	return r
}

// Report OnSessionEnd 回调出口：只入队（非阻塞），满=drop+warn。首行 nil 接收者自查——
// 彩排裁定：nil *reporter 方法值合法但须自查接收者。G3 脱敏：sid 一律 %.8s。
func (r *reporter) Report(st relay.SessionEndStats) {
	if r == nil {
		return
	}
	select {
	case r.queue <- st:
	default:
		slog.Warn(fmt.Sprintf("relay usage report dropped sid=%.8s", st.SID))
	}
}

func (r *reporter) consume() {
	defer close(r.done)
	for {
		select {
		case st := <-r.queue:
			r.deliver(st)
		case <-r.stop:
			// 排空残余后退出：7s 上限计时在 Close 侧，不在此重复计时
			for {
				select {
				case st := <-r.queue:
					r.deliver(st)
				default:
					return
				}
			}
		}
	}
}

// deliver 恰一次重试（非 2xx 或传输错误→退避后重发→再败 drop+warn）。
func (r *reporter) deliver(st relay.SessionEndStats) {
	body, err := json.Marshal(reportPayload{SID: st.SID, BytesTotal: st.HostIn + st.GuestIn})
	if err != nil {
		// 固定结构 marshal 不败；防御出口与投递失败同语义（drop+warn）
		slog.Warn(fmt.Sprintf("relay usage report dropped sid=%.8s", st.SID))
		return
	}
	for attempt := 0; attempt < 2; attempt++ {
		if attempt > 0 {
			time.Sleep(r.retryBackoff)
		}
		if r.post(body) {
			return
		}
	}
	slog.Warn(fmt.Sprintf("relay usage report dropped sid=%.8s", st.SID))
}

// post 单次 POST；每次尝试重建 request（body reader 消费后不可复用）。
func (r *reporter) post(body []byte) bool {
	req, err := http.NewRequest(http.MethodPost, r.url, bytes.NewReader(body))
	if err != nil {
		return false
	}
	req.Header.Set("Content-Type", "application/json")
	req.Header.Set("Authorization", "Bearer "+r.token)
	resp, err := r.httpClient.Do(req)
	if err != nil {
		return false
	}
	_, _ = io.Copy(io.Discard, resp.Body) // 排干响应体以复用连接
	_ = resp.Body.Close()
	return resp.StatusCode >= 200 && resp.StatusCode < 300
}

// Close 停机挂点（gracefulShutdown 尾部）：发停信号 → 等消费者排空在途 POST
// （上限 7s=5s HTTP 超时+2s 退避），超时放弃剩余队列退出。stop 通道形态下 Close
// 与在途 Report 并发安全（无 close(channel) panic 面）。
func (r *reporter) Close() {
	r.closeOnce.Do(func() {
		close(r.stop)
		select {
		case <-r.done:
		case <-time.After(reportCloseWait):
		}
	})
}
