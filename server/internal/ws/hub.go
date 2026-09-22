package ws

// Hub 进程内连接注册表与 presence 订阅表（R-SIGNAL-BUS：单实例逐连接写；
// 跨实例通道为挂起⑨，触发器 = 水平扩展落地）。
//
// 注册表：map[deviceID]map[*Outbound]struct{}（同设备多连接可注册，M1 语义按 1:1 消费）；
// 订阅表：map[target]map[watcher]struct{}（watcher 订阅 target 的 presence 变化，
// 订阅建立点 = /pair/prepare 与 /pair（Task 5）；订阅随 watcher 连接全部关闭而清除）。

import (
	"sync"
	"time"
)

// EventDevicePresence 出站事件名（SRS §6.6 逐字，R-CONTRACT-2）；
// 其余 6 个出站事件常量随其生产方（/pair 组、会话端点）在 Task 5/6 落位。
const EventDevicePresence = "device.presence"

// presencePayload device.presence 载荷键名（SRS :2111 逐字）。
type presencePayload struct {
	DeviceID   string    `json:"device_id"`
	Online     bool      `json:"online"`
	LastSeenAt time.Time `json:"last_seen_at"`
}

type Hub struct {
	mu    sync.RWMutex
	conns map[string]map[*Outbound]struct{}
	subs  map[string]map[string]struct{}
}

func NewHub() *Hub {
	return &Hub{
		conns: make(map[string]map[*Outbound]struct{}),
		subs:  make(map[string]map[string]struct{}),
	}
}

func (h *Hub) Add(deviceID string, o *Outbound) {
	h.mu.Lock()
	defer h.mu.Unlock()
	if h.conns[deviceID] == nil {
		h.conns[deviceID] = make(map[*Outbound]struct{})
	}
	h.conns[deviceID][o] = struct{}{}
}

// Remove 摘除一条出站；当它是该设备最后一条连接时，同步清理该设备作为 watcher
// 的全部订阅（防泄漏）。多连接同设备时保留订阅——设备仍有连接在，语义上仍在线，
// 不因单条连接关闭而丢订阅（判定的设备粒度由 presence/离线清理路径承担）。
func (h *Hub) Remove(deviceID string, o *Outbound) {
	h.mu.Lock()
	defer h.mu.Unlock()
	set, ok := h.conns[deviceID]
	if !ok {
		return
	}
	delete(set, o)
	if len(set) > 0 {
		return
	}
	delete(h.conns, deviceID)
	for target, watchers := range h.subs {
		delete(watchers, deviceID)
		if len(watchers) == 0 {
			delete(h.subs, target)
		}
	}
}

// Send 向本机该设备的全部连接投递事件，返回成功投递的连接数（0 条时调用方记 warn，
// 风险登记「单实例假设」行）；连接快照在锁外逐条写，避免慢连接阻塞注册表。
func (h *Hub) Send(deviceID, eventType string, payload any) int {
	delivered := 0
	for _, o := range h.outbounds(deviceID) {
		if err := o.Send(eventType, payload); err == nil {
			delivered++
		}
	}
	return delivered
}

// Subscribe watcher 订阅 target 的 presence 变化（幂等）。
func (h *Hub) Subscribe(watcher, target string) {
	h.mu.Lock()
	defer h.mu.Unlock()
	if h.subs[target] == nil {
		h.subs[target] = make(map[string]struct{})
	}
	h.subs[target][watcher] = struct{}{}
}

// NotifyPresence 向订阅了 target 的全部 watcher 推 device.presence 信封，
// 返回成功投递的连接数。lastSeen 经 .UTC() 出口（UTC 纪律）。
func (h *Hub) NotifyPresence(target string, online bool, lastSeen time.Time) int {
	h.mu.RLock()
	watchers := make([]string, 0, len(h.subs[target]))
	for w := range h.subs[target] {
		watchers = append(watchers, w)
	}
	h.mu.RUnlock()
	delivered := 0
	for _, w := range watchers {
		delivered += h.Send(w, EventDevicePresence, presencePayload{
			DeviceID:   target,
			Online:     online,
			LastSeenAt: lastSeen.UTC(),
		})
	}
	return delivered
}

func (h *Hub) Online(deviceID string) bool {
	h.mu.RLock()
	defer h.mu.RUnlock()
	return len(h.conns[deviceID]) > 0
}

// Stats 返回（连接总数, watcher-target 订阅对总数）；测试与日志用。
func (h *Hub) Stats() (conns, subs int) {
	h.mu.RLock()
	defer h.mu.RUnlock()
	for _, set := range h.conns {
		conns += len(set)
	}
	for _, watchers := range h.subs {
		subs += len(watchers)
	}
	return conns, subs
}

// outbounds 返回设备全部出站的快照（调用方在锁外使用）。
func (h *Hub) outbounds(deviceID string) []*Outbound {
	h.mu.RLock()
	defer h.mu.RUnlock()
	set := h.conns[deviceID]
	out := make([]*Outbound, 0, len(set))
	for o := range set {
		out = append(out, o)
	}
	return out
}
