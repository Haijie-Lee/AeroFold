// rate_hint 策略纯函数（U-M2-06 T3；plan 契约矩阵「rate_hint 策略」节逐字）。
// 单位 Mbps；0=无建议（客户端自决）；非绑定；与 /m2relay/pair hint_mbps 同域
// [1,1000]（C.12 四钉语义）。默认关（MaxMbps<=0）或 unlimited → 恒 0——与金样
// wire/vectors/session_offer.json 的 rate_hint:0 自洽（默认关面，T3 金样核验）。
package relayoffer

// hintMonthWindowS 月窗秒数=固定 30 天近似 2592000（矩阵钉死）：与账窗自然月
// （28-31 天）解耦——固定值对短月高估窗长→低估 Mbps→保守向（R1-B12 裁定）。
const hintMonthWindowS = 2592000

// hintMbpsCeiling clamp 绝对上界 1000（C.12 与 hint_mbps 同域）；下界 1 由
// 「够 1Mbps 才给值」分支隐式保证（derived>=1 且 MaxMbps>=1 时 min 恒 >=1），
// 显式下钳反而会把 0 强抬成 1（0=无建议语义优先，hint_test ④负向断言钉死）。
const hintMbpsCeiling = 1000

// HintConfig rate_hint 策略配置（矩阵逐字）：MaxMbps 唯一字段，装配点
// buildRelayOffer 由 env AEROFOLD_RELAY_HINT_MAX_MBPS 读取（默认 0=关→恒 0）。
type HintConfig struct {
	MaxMbps int
}

// RateHint 余量→建议带宽纯函数（矩阵签名逐字）：pairLeft=EvaluatePair 的双方
// min 余量（left 派生 Mbps 单调不减→与分侧派生取 min 等价，R1 合裁收口）。
//
// 策略表：MaxMbps<=0 或 unlimited → 0；否则派生 Mbps = pairLeft/2592000*8/1e6
// 整除下取整（够 1Mbps 才给值否则 0）→ min(派生, MaxMbps) → clamp 上界 1000。
func RateHint(pairLeft int64, unlimited bool, cfg HintConfig) int {
	if cfg.MaxMbps <= 0 || unlimited {
		return 0
	}
	// 先除后乘的字面次序兼防溢出：pairLeft*8 先乘对 MaxInt64 余量必溢出
	// int64；除法先行把中间值压回 ~2.9e13（unlimited 路径已在上方早退）
	derived := pairLeft / hintMonthWindowS * 8 / 1e6
	if derived <= 0 {
		return 0 // 不够 1Mbps 不给建议（0=无建议，非 clamp 下界强抬 1）
	}
	hint := int(derived) // 派生上界 ~2.9e7（MaxInt64/2592000*8/1e6），int 收窄安全
	if hint > cfg.MaxMbps {
		hint = cfg.MaxMbps
	}
	if hint > hintMbpsCeiling {
		hint = hintMbpsCeiling
	}
	return hint
}
