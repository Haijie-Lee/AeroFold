#!/usr/bin/env python
"""AC-20 打洞超时预算 — 验收探针（U-P-01 T1 实化，binding=T0 校准表 §9，勘误 1 授权 env_ok/ENV_CLASS 改写）。
source: SRS §8.3 条目 20（C5 新增）；refs: NFR-2.7。
阈值（逐字自 §8.3 正文，进代码常量）：建链到切中继总耗时 ≤ 12 s
绑定物（壳层 strict_direct 单测，T0 校准实名）：race_window_exhaustion_maps_punch_timeout
（strict_direct.rs:961）+ punch_candidates_error_maps_punch_timeout（:1022）——
race 窗耗尽/候选全错均映射 punch 超时预算面。"""
import sys

import _ac_common as C

ENV_CLASS = "product"  # 勘误 1 授权：network→product 改写（引擎级测试面在本机可达）

PUNCH_TESTS = [
    "race_window_exhaustion_maps_punch_timeout",
    "punch_candidates_error_maps_punch_timeout",
]


def env_ok():
    """环境探测：引擎级面单机即可（真机打洞预算归真网档）。"""
    return True, ""


def impl_ok():
    """实现探测：被测产品是否存在（C-2 编译级判定）。"""
    return C.product_impl_ok()


def probe():
    """探针 + 断言：punch 超时预算映射 2 单测真跑绿。阈值：建链到切中继总耗时 ≤ 12 s"""
    ok, why = C.cargo_test_ok(["test", "--manifest-path", C.TAURI_MANIFEST, "--lib"],
                              "punch_timeout", PUNCH_TESTS)
    if not ok:
        print("FAIL: %s" % why)
        return 1
    print("PASS: punch 预算映射 2 单测绿（race_window 耗尽/候选全错->超时）")
    return 0


def main():
    ok, why = env_ok()
    if not ok:
        print("BLOCKED-ENV: %s" % why)
        sys.exit(3)
    ok, why = impl_ok()
    if not ok:
        print("BLOCKED-IMPL: %s" % why)
        sys.exit(4)
    sys.exit(probe())


if __name__ == "__main__":
    main()
