#!/usr/bin/env python
"""AC-04 接收端离线门控 — 验收骨架（三态结构）。
source: SRS §8.3 条目 4（基础 12 条）；refs: FR-3。
阈值（口径自 §8.3 条目 4，进代码常量）：45 s 置灰 / 409 RECEIVER_OFFLINE。§8.3 条目 4 的端到端验收上限为 48 s（45 s 判定 + ≤3 s UI 呈现），本常量取判定窗 45 s"""
import sys

ENV_NEED = "单机"
IMPL_NEED = "AeroFold 产品（M1–M3 交付物）"
ENV_CLASS = "product"


def env_ok():
    """环境探测：外部网络/多机/运营商条件。"""
    if ENV_CLASS == "network":
        return False, ENV_NEED
    return True, ""


def impl_ok():
    """实现探测：被测产品是否存在。"""
    return False, IMPL_NEED + " 未构建"


def probe():
    """探针 + 断言：环境与实现就绪后执行。阈值：45 s 置灰 / 409 RECEIVER_OFFLINE"""
    raise NotImplementedError("pending product build")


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
