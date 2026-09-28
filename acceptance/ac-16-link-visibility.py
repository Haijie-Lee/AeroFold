#!/usr/bin/env python
"""AC-16 链路可见性 — 验收探针（U-P-01 T1 实化，binding=T0 校准表 §9，勘误 1 授权 env_ok/impl_ok 改造）。
source: SRS §8.3 条目 16（C5 新增）；refs: FR-8。
阈值（逐字自 §8.3 正文，进代码常量）：UI 链路类型/速率与抓包一致
绑定物（出处锚，无绑定测试面）：体检面未实现——Layer B 探针发起侧缺失（接收侧 probe_responder
已落，发起侧逐候选探测未实现，docs/TODO.md「Layer B 探针发起侧」行首锚）+ FR-9.1-9.14 体检面
全量挂起（同锚次行）。单行态=BLOCKED-IMPL 维持（出处=TODO 两行，2026-09-27）。
出处钉文本锚行首匹配、不钉行号——TODO 表行会漂移（2026-09-28 审查实证原 :28-29 已漂）。"""
import sys

ENV_NEED = "传输环境 + 抓包工具"
IMPL_NEED = "链路体检面（FR-9.1-9.14 + Layer B 探针发起侧）"
ENV_CLASS = "product"  # 勘误 1 授权：network→product 改写，使 BLOCKED-IMPL 可达（原 network 先挡 ENV）


def env_ok():
    """环境探测：体检面的可达性归实现档（出处见 impl_ok），环境本身单机可判。"""
    return True, ""


def impl_ok():
    """实现探测：体检面未实现，如实 BLOCKED-IMPL（出处锚 docs/TODO.md「Layer B 探针发起侧」行首）。"""
    # 摘要行 ≤100 字（run_all 取末行截 100）：省 "docs/" 前缀+IMPL_NEED 已含的 "Layer B"，
    # 换取完整文本锚不被截断（2026-09-28 审查 P3）
    return False, (IMPL_NEED + " 未实现（发起侧+FR-9.1-9.14 挂起，"
                   "锚 TODO.md「Layer B 探针发起侧」行首）")


def probe():
    """探针 + 断言：实现就绪后执行。阈值：UI 链路类型/速率与抓包一致"""
    raise NotImplementedError("体检面未实现（TODO.md「Layer B 探针发起侧」行首锚）")


def main():
    ok, why = env_ok()
    if not ok:
        print("BLOCKED-ENV: %s" % why)
        sys.exit(3)
    ok, why = impl_ok()
    if not ok:
        print("BLOCKED-IMPL: %s" % why)
        sys.exit(4)
    try:
        probe()
    except NotImplementedError as e:
        print("BLOCKED-IMPL: %s" % e)
        sys.exit(4)


if __name__ == "__main__":
    main()
