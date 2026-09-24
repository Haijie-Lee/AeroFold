// Command stunprobe STUN 观测面验收仪器（U-M2-03 T5；plan §4-T5 ③）：向
// -host 的 -ports 各 UDP 口发 Binding 子集请求（事务 ID 每口独立随机），解
// XOR-MAPPED-ADDRESS 后每口输出一行 `<port> <ip>:<port>`（目标口 + 映射出口
// 地址）到 stdout。观测目的 = mapping 维：同一源对 3478/3479 两目标端口的
// NAT 出口映射是否一致（V4 三合格终态判读归 T6：相同注明 EIM/不同注明映射
// 依赖 NAT/超时降级注明 SG 未放行）。报错走 stderr 且退出非 0；单口失败不
// 阻其余口（与装配面 warn+跳过同口径），存在任一口失败则退出码 1。协议编
// 解码全量复用 stunobs（C.12 口径单一出处，本命令零协议常量）。
//
// U-M2-04 起 -scenario classify 切换 NAT 三维分类序列（RFC 5780-lite）：同
// socket 非连接面（ListenPacket+WriteTo/ReadFrom——连接式 Dial 的 OS 源过滤
// 会吞兄弟口回包）探测 mapping/filtering/allocation 三维，经判定矩阵输出恰
// 5 行 NAME=value（NAT_TYPE/MAPPING/FILTERING/ALLOCATION/DETAIL，顺序固定）；
// 已分类（含 unknown）exit 0，本机资源失败 exit 1，classify 且端口数≠2 exit 2。
//
// 用法：stunprobe -host <h> [-ports 3478,3479] [-timeout 3] [-scenario classify]
package main

import (
	"crypto/rand"
	"flag"
	"fmt"
	"io"
	"net"
	"os"
	"strconv"
	"strings"
	"time"

	"github.com/Haijie-Lee/AeroFold/server/internal/stunobs"
)

func main() {
	host := flag.String("host", "", "目标主机（IP 或域名，如 203.0.113.10）")
	portsFlag := flag.String("ports", "3478,3479", "逗号分隔目标 UDP 端口")
	timeout := flag.Int("timeout", 3, "每口往返超时（秒）")
	scenario := flag.String("scenario", "", "运行场景：空=逐口映射观测（默认）；classify=NAT 三维分类")
	flag.Parse()

	if *host == "" {
		fatal(2, "-host 必填")
	}
	ports := parsePorts(*portsFlag)

	if *scenario == scenarioClassify {
		// §3.3：classify 且端口数≠2 → exit 2（第 1 口=主口、第 2 口=备口）。
		// 缺省 -ports 即 3478,3479（litmus B8：不改写 flag 默认，零特殊分支）
		if len(ports) != 2 {
			fatal(2, "-scenario classify 要求恰 2 个目标端口（主口,备口），实际 %d 个: %q", len(ports), *portsFlag)
		}
		// -timeout 旗标只属默认模式；classify 读超时按 §3.4 常数钉死
		os.Exit(runClassify(*host, ports, probeReadTimeout, os.Stdout))
	}

	if len(ports) == 0 {
		fatal(2, "-ports 无有效条目: %q", *portsFlag)
	}

	exit := 0
	for _, p := range ports {
		ip, port, err := probePort(*host, p, time.Duration(*timeout)*time.Second)
		if err != nil {
			// 单口失败不阻其余口；stdout 零污染（判读脚本按行数计口）
			fmt.Fprintf(os.Stderr, "stunprobe: %s failed: %v\n", p, err)
			exit = 1
			continue
		}
		fmt.Printf("%s %s:%d\n", p, ip, port)
	}
	os.Exit(exit)
}

// probePort 单口探测入口：连目标口后走 probeConn。
func probePort(host string, port string, timeout time.Duration) (net.IP, int, error) {
	conn, err := net.Dial("udp", net.JoinHostPort(host, port))
	if err != nil {
		return nil, 0, err
	}
	defer func() { _ = conn.Close() }()
	return probeConn(conn, timeout)
}

// probeConn 在已连接 UDP socket 上发随机事务 ID 的 Binding → 有界超时收包 →
// 复用 ParseXORMappedAddress 解映射出口地址。（socket 参数化：测试注入自有
// conn 断言映射端口 = 本地端口。）
func probeConn(conn net.Conn, timeout time.Duration) (net.IP, int, error) {
	var txn [12]byte
	if _, err := rand.Read(txn[:]); err != nil {
		return nil, 0, fmt.Errorf("read entropy: %w", err)
	}
	if err := conn.SetDeadline(time.Now().Add(timeout)); err != nil {
		return nil, 0, err
	}
	if _, err := conn.Write(stunobs.BuildBindingRequest(txn)); err != nil {
		return nil, 0, err
	}
	buf := make([]byte, 1500) // 响应应答报头+单属性，MTU 内裕量
	n, err := conn.Read(buf)
	if err != nil {
		return nil, 0, err
	}
	ip, mapped, ok := stunobs.ParseXORMappedAddress(buf[:n], txn)
	if !ok {
		return nil, 0, fmt.Errorf("unrecognized response (%d bytes)", n)
	}
	return ip, mapped, nil
}

// parsePorts 逗号分隔端口表：空白裁剪、空项与非 1-65535 条目丢弃（装配面
// parseStunPorts 同口径的工具侧复刻——两 cmd 分属不同 main 包，不引共享件）。
func parsePorts(raw string) []string {
	var ports []string
	for _, part := range strings.Split(raw, ",") {
		part = strings.TrimSpace(part)
		if part == "" {
			continue
		}
		if n, err := strconv.Atoi(part); err != nil || n < 1 || n > 65535 {
			continue
		}
		ports = append(ports, part)
	}
	return ports
}

// fatal 统一报错出口：stderr + 指定退出码（1=运行失败，2=用法错误）。
func fatal(code int, format string, args ...any) {
	fmt.Fprintf(os.Stderr, "stunprobe: "+format+"\n", args...)
	os.Exit(code)
}

// —— classify 场景（U-M2-04 plan §3/§4-T4）——

// classify 三维枚举、filterSource 与 reason 闭集（§3.1/§3.3，plan 判定矩阵为
// 唯一权威）：这些是判定词汇非 STUN 报文常量，协议常量仍全量出自 stunobs
// （「探针禁二次声明协议常量」纪律不破）。
const (
	mappingStable        = "stable"
	mappingPortDependent = "port_dependent"
	mappingUnavailable   = "unavailable"

	filteringNonPortDependent = "non_port_dependent"
	filteringPortDependent    = "port_dependent"
	filteringUnavailable      = "unavailable"

	allocationParityPreserved = "parity_preserved"
	allocationRandom          = "random"
	allocationUnavailable     = "unavailable"

	// filterSource filtering 维判定来源（classifyVerdict 第 4 入参闭集）：
	// 仅 (stable,unavailable) 行消费它决定 reason（R2-1）。
	filterSourceAltOK             = "alt_ok"
	filterSourceTimeout           = "timeout"
	filterSourceServerUnsupported = "server_unsupported"
	filterSourceBothFailed        = "both_failed"

	natTypeNat2    = "nat2"
	natTypeNat3    = "nat3"
	natTypeNat4    = "nat4"
	natTypeUnknown = "unknown"

	reasonOK                   = "ok"
	reasonMappingUnavailable   = "mapping_unavailable"
	reasonFilteringUnavailable = "filtering_unavailable"
	reasonServerUnsupported    = "server_unsupported"
	reasonInvalidInput         = "invalid_input"

	scenarioClassify = "classify"
)

// classify 序列资源常数（§3.4）：总包数 ≤16/次分类，低于 AEROFOLD_STUN_RATE
// 10/s×burst 30 单 IP 桶容量——限流不触（R7）。-timeout 旗标只属默认模式；
// classifySequence 的 timeout 参数仅为测试注入短值留缝（生产恒 probeReadTimeout）。
const (
	mappingProbesPerPort = 5                      // 每口发数（双口合计 10）
	mappingMinPerPort    = 3                      // R1-F8 门槛：任一口有效样本<3 → unavailable
	mappingInterval      = 100 * time.Millisecond // 相邻发送间隔（§3.4 ≥100ms）
	allocMinSamples      = 5                      // allocation 有效样本<5 → unavailable
	filterAttempts       = 3                      // CHANGE-PORT 重试次数（每次等一个读超时）
	probeReadTimeout     = 1 * time.Second        // 单发读超时
)

// classifyVerdict 三维→nat_type 判定矩阵纯函数（§3.1 逐字；§3.3 签名 4 入参）：
// 第 4 入参 filterSource 仅在 (stable,unavailable) 行被消费（决定 reason，
// R2-1），其余行不读——canonical 配对只是测试侧取值便利（litmus B5）。
// mapping/filtering/allocation 任一出闭集，或 (stable,unavailable) 行的
// filterSource 非 server_unsupported|both_failed（含语义错位的合法值 timeout）
// → unknown+invalid_input（R2-7：禁静默误标）。
func classifyVerdict(mapping, filtering, allocation, filterSource string) (natType string, reason string) {
	// 入参闭集校验：mapping/filtering 在矩阵分支天然拒收，allocation 不参与
	// 判定序——显式校验防脏值静默穿透到 nat4/nat2 等确定性结论
	switch {
	case mapping != mappingStable && mapping != mappingPortDependent && mapping != mappingUnavailable,
		filtering != filteringNonPortDependent && filtering != filteringPortDependent && filtering != filteringUnavailable,
		allocation != allocationParityPreserved && allocation != allocationRandom && allocation != allocationUnavailable:
		return natTypeUnknown, reasonInvalidInput
	}
	switch {
	case mapping == mappingPortDependent:
		// 端口依赖映射 → nat4：filtering/allocation 任何值不改变 nat_type（§3.1 行 1）
		return natTypeNat4, reasonOK
	case mapping == mappingStable && filtering == filteringNonPortDependent:
		// nat1|nat2 单 IP 不可分，保守取 nat2（§3.1 矩阵注）
		return natTypeNat2, reasonOK
	case mapping == mappingStable && filtering == filteringPortDependent:
		return natTypeNat3, reasonOK
	case mapping == mappingStable && filtering == filteringUnavailable:
		switch filterSource {
		case filterSourceServerUnsupported:
			return natTypeUnknown, reasonServerUnsupported
		case filterSourceBothFailed:
			return natTypeUnknown, reasonFilteringUnavailable
		default:
			return natTypeUnknown, reasonInvalidInput
		}
	case mapping == mappingUnavailable:
		return natTypeUnknown, reasonMappingUnavailable
	default:
		return natTypeUnknown, reasonInvalidInput
	}
}

// decideExit classify 场景退出码纯函数（§3.3 exit 语义；litmus B7/D5）：
// 端口数≠2 → 2（用法错）；解析/listen 失败或序列未完成 → 1（本机资源失败）；
// 已完成分类（含 unknown——对端不可达一律走矩阵，不进失败分支）→ 0。仅
// classify 场景经 runClassify 咨询；默认场景退出码由既有探测循环自管（零改动）。
func decideExit(scenario string, portsN int, listenErr error, verdictOK bool) int {
	if scenario != scenarioClassify || portsN != 2 {
		return 2
	}
	if listenErr != nil || !verdictOK {
		return 1
	}
	return 0
}

// classifyResult classify 序列产出（stdout 五行的数据源；parity_note/samples
// 由序列阶段样本拼装进 DETAIL，classifyVerdict 不感知——litmus D8）。
type classifyResult struct {
	mapping      string
	filtering    string
	allocation   string
	filterSource string
	even, odd    int // parity_note 计数；allocation=unavailable 时恒 0（B-R2-4）
	samples      int // mapping 双口合计有效样本数 ≤10
}

// runClassify classify 场景主流程：DNS 解析前置（失败=本机资源失败，§3.3）→
// 非连接 socket（net.ListenPacket——连接式 Dial 的 OS 源过滤会吞兄弟口回包，
// R1-F1/B2，classify 面禁 probePort 的 Dial 形态）→ 三维序列 → 矩阵判定 →
// stdout 恰 5 行（诊断走 stderr）→ 已分类（含 unknown）一律 exit 0。
func runClassify(host string, ports []string, timeout time.Duration, out io.Writer) int {
	// ip4 强制族：classify 判定口径冻结 IPv4（单公网 IP 硬约束 + XOR-MAPPED
	// family=0x01 子集），IPv6-only 目标本就该失败而非静默降级
	ip, err := net.ResolveIPAddr("ip4", host)
	if err != nil {
		fmt.Fprintf(os.Stderr, "stunprobe: 解析 %s 失败: %v\n", host, err)
		return decideExit(scenarioClassify, len(ports), err, false)
	}
	conn, err := net.ListenPacket("udp", "")
	if err != nil {
		fmt.Fprintf(os.Stderr, "stunprobe: 本机 listen 失败: %v\n", err)
		return decideExit(scenarioClassify, len(ports), err, false)
	}
	defer func() { _ = conn.Close() }()
	// parsePorts 已校验 1-65535：Atoi 不可能失败，错误值可弃
	pPort, _ := strconv.Atoi(ports[0])
	aPort, _ := strconv.Atoi(ports[1])
	res := classifySequence(conn,
		&net.UDPAddr{IP: ip.IP, Port: pPort}, // 第 1 口=主口
		&net.UDPAddr{IP: ip.IP, Port: aPort}, // 第 2 口=备口
		timeout)
	natType, reason := classifyVerdict(res.mapping, res.filtering, res.allocation, res.filterSource)
	_, _ = fmt.Fprint(out, renderClassify(natType, res, reason))
	return decideExit(scenarioClassify, len(ports), nil, true)
}

// classifySequence RFC 5780-lite 三维探测序列（§3.1 判定方法 + §3.4 资源常数）：
// conn 必须是非连接 socket（runClassify 侧钉死）；timeout 为单发读超时。
func classifySequence(conn net.PacketConn, primary, alt *net.UDPAddr, timeout time.Duration) classifyResult {
	var res classifyResult
	// mapping 维：同 socket 双口各 5 发普通 Binding（相邻发送间隔 ≥100ms），
	// 样本 = XOR-MAPPED-ADDRESS 端口；allocation 维复用同批 10 样本
	portsA := probeMappedPorts(conn, primary, timeout)
	portsB := probeMappedPorts(conn, alt, timeout)
	all := append(append([]int(nil), portsA...), portsB...)
	res.samples = len(all)
	switch {
	case len(portsA) < mappingMinPerPort || len(portsB) < mappingMinPerPort:
		// 判定序①（R2-2）：门槛短路（R1-F8：防丢包整批静默误标）
		res.mapping = mappingUnavailable
	case !uniformPorts(all):
		// 判定序②：任一样本端口差异（同地址不同端口下映射变化 ⟹ ADPM 族）
		res.mapping = mappingPortDependent
	default:
		// 判定序③：全部相等 → 非端口依赖映射（EIM|ADM 合并口径）
		res.mapping = mappingStable
	}
	if len(all) < allocMinSamples {
		res.allocation = allocationUnavailable
	} else {
		for _, p := range all {
			if p%2 == 0 {
				res.even++
			} else {
				res.odd++
			}
		}
		if res.even == 0 || res.odd == 0 {
			res.allocation = allocationParityPreserved
		} else {
			res.allocation = allocationRandom
		}
	}
	// filtering 维（同 socket CHANGE-PORT；parity_note 在 unavailable 时由
	// even/odd 未赋值保持 0——B-R2-4）
	res.filtering, res.filterSource = probeFiltering(conn, primary, alt, timeout)
	return res
}

// probeMappedPorts 对单目标口连发 mappingProbesPerPort 次普通 Binding，回采
// 有效样本的映射端口（相邻发送间隔 ≥mappingInterval；发送失败/超时/不可解包
// 不记样本）。
func probeMappedPorts(conn net.PacketConn, target *net.UDPAddr, timeout time.Duration) []int {
	var ports []int
	for i := 0; i < mappingProbesPerPort; i++ {
		if port, _, ok := bindingRound(conn, target, stunobs.BuildBindingRequest, timeout); ok {
			ports = append(ports, port)
		}
		if i < mappingProbesPerPort-1 {
			time.Sleep(mappingInterval)
		}
	}
	return ports
}

// probeFiltering filtering 维（§3.1 判定方法逐字）：同 socket 向主口发
// CHANGE-PORT（至多 filterAttempts 次、每次等一个读超时）——响应源端口==备口
// → non_port_dependent（alt_ok）；==主口 → 服务器不支持 discovery
// （server_unsupported → unavailable）；3 次全未获判据后向主口现发 1 次普通
// Binding 判可达（R2-9）：可达 → port_dependent（timeout），不可达 →
// unavailable（both_failed）。
func probeFiltering(conn net.PacketConn, primary, alt *net.UDPAddr, timeout time.Duration) (filtering, source string) {
	for attempt := 0; attempt < filterAttempts; attempt++ {
		_, src, ok := bindingRound(conn, primary, stunobs.BuildChangePortRequest, timeout)
		if !ok {
			continue // 读超时（或发送失败）：重试
		}
		switch src {
		case alt.Port:
			return filteringNonPortDependent, filterSourceAltOK
		case primary.Port:
			// 同口回落 = 服务器无 discovery 分流（ServeAlt fallback 闸的探针侧判读）
			return filteringUnavailable, filterSourceServerUnsupported
		default:
			// 未知源端口：本事务判据不可用，消耗下一次尝试
		}
	}
	_, _, reachable := bindingRound(conn, primary, stunobs.BuildBindingRequest, timeout)
	if reachable {
		return filteringPortDependent, filterSourceTimeout
	}
	return filteringUnavailable, filterSourceBothFailed
}

// bindingRound 一轮「构造请求→WriteTo→有界读至事务匹配的成功响应」：返回
// （映射端口，响应源端口，ok）。非本事务的包（上一序列遗留迟到包/杂散包）
// 忽略续读至 deadline；读超时/发送失败 = false（UDP 无连接，写无监听口首写可
// "成功"，以读超时判失败——既有 probePort 同口径）。
func bindingRound(conn net.PacketConn, target *net.UDPAddr, build func([12]byte) []byte, timeout time.Duration) (int, int, bool) {
	var txn [12]byte
	if _, err := rand.Read(txn[:]); err != nil {
		return 0, 0, false
	}
	if _, err := conn.WriteTo(build(txn), target); err != nil {
		return 0, 0, false
	}
	deadline := time.Now().Add(timeout)
	buf := make([]byte, 1500) // 响应=报头+单属性，MTU 内裕量（probeConn 同值）
	for {
		_ = conn.SetReadDeadline(deadline)
		n, from, err := conn.ReadFrom(buf)
		if err != nil {
			return 0, 0, false
		}
		_, port, ok := stunobs.ParseXORMappedAddress(buf[:n], txn) // (ip, port, ok)——取映射端口
		if !ok {
			continue
		}
		src := 0
		if ua, isUDP := from.(*net.UDPAddr); isUDP {
			src = ua.Port
		}
		return port, src, true
	}
}

// uniformPorts 全部样本端口相等（mapping=stable 判据；调用方已保证非空，
// 空表防御性返回 true——不可达分支）。
func uniformPorts(ports []int) bool {
	for _, p := range ports {
		if p != ports[0] {
			return false
		}
	}
	return true
}

// renderClassify stdout 恰 5 行 NAME=value（§3.3 顺序固定；DETAIL=§3.2 六键
// 模板，reason 键含内；trailing \n 供逐行判读）。
func renderClassify(natType string, r classifyResult, reason string) string {
	return fmt.Sprintf("NAT_TYPE=%s\n"+
		"MAPPING=%s\n"+
		"FILTERING=%s\n"+
		"ALLOCATION=%s\n"+
		"DETAIL=mapping=%s;filtering=%s;allocation=%s;parity_note=%d偶%d奇;samples=%d;reason=%s\n",
		natType, r.mapping, r.filtering, r.allocation,
		r.mapping, r.filtering, r.allocation, r.even, r.odd, r.samples, reason)
}
