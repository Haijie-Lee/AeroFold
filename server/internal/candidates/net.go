package candidates

import "net/netip"

// 幽灵地址过滤（Q6 单一规则，AC-26 服务端侧）。纯函数表驱动：违规条目逐条
// 剔除计 ghost、不拒整批（Trickle 语义），slog.Warn 与 CountGhostFiltered 归
// handler（§7 时序 1——本函数无 IO 无日志，保证可表驱动测试）。前置=批已过
// shape 校验（Q10：IP 必可解析、type ∈ 四值闭集），解析失败分支仅防御性兜底。

// 过滤规则前缀常量（plan §5：GUA 2000::/3、Teredo 2001::/32、6to4 2002::/16；
// IPv4 侧私网/公网判定用 netip.Addr 内建方法，无需自列 RFC1918 三段）。
var (
	guaPrefix       = netip.MustParsePrefix("2000::/3")
	teredoPrefix    = netip.MustParsePrefix("2001::/32")
	sixToFourPrefix = netip.MustParsePrefix("2002::/16")
)

// Filter 按地址族二分过滤一批候选，返回保留列表（按上报序）与剔除条数：
//   - IPv6（含 IPv4-mapped 的 Is4In6——不算合法 IPv4 候选）：一律要求属 GUA
//     2000::/3，再显式剔 Teredo 2001::/32 与 6to4 2002::/16。ULA fc00::/7、
//     fe80::/10、::1、ff00::/8、::ffff:0:0/96 的首 3 位均不在 001，由前缀包含
//     判定数学隐含排除，无需逐一枚举。ISATAP 豁免：GUA 前缀 + 0000:5efe 接口
//     标识的地址在此通过（服务端不滤，连通性归客户端 FR-8.13 探测职责——Q6
//     豁免登记）。
//   - IPv4：lan 允许 RFC1918 私网 + 公网；ipv4_srflx/relay 须公网（非私网/
//     环回/组播/链路本地）；type=ipv6 却携 IPv4 字面值等族不匹配 → 剔除。
func Filter(batch []Candidate) (kept []Candidate, ghost int) {
	kept = make([]Candidate, 0, len(batch))
	for _, c := range batch {
		// shape 校验已保证可解析（Q10）；此错误分支仅兜底契约破坏，按违规剔除
		// 不 panic 不报错
		addr, err := netip.ParseAddr(c.IP)
		if err != nil {
			ghost++
			continue
		}
		if addr.Is6() { // Is4In6（::ffff:a.b.c.d）亦走 IPv6 判定：Is4() 为 false
			if !guaPrefix.Contains(addr) ||
				teredoPrefix.Contains(addr) ||
				sixToFourPrefix.Contains(addr) {
				ghost++
				continue
			}
			kept = append(kept, c) // ISATAP 风格 GUA 经此处保留（豁免见上）
			continue
		}
		switch c.Type {
		case TypeLAN:
			// lan：RFC1918 私网或公网单播均允许——环回/组播/链路本地/未指定
			// 两者皆非，IsGlobalUnicast 已将其排除
			if addr.IsPrivate() || addr.IsGlobalUnicast() {
				kept = append(kept, c)
			} else {
				ghost++
			}
		case TypeSrflx, TypeRelay:
			// srflx/relay：反射/中继地址须公网可达——私网（NAT 内网视角无意义）
			// 与环回/组播一并剔除
			if addr.IsGlobalUnicast() && !addr.IsPrivate() {
				kept = append(kept, c)
			} else {
				ghost++
			}
		default:
			// 族与 type 不匹配（如 type=ipv6 携 IPv4 字面值）→ 违规剔除
			ghost++
		}
	}
	return kept, ghost
}
