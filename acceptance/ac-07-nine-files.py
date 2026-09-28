#!/usr/bin/env python
"""AC-07 投递 9 个文件（含 1 个 1 GB + 8 个小文件），UI 无卡顿，全部校验通过 — 验收探针（U-P-01 T1 实化，binding=T0 校准表 §9）。
source: SRS §8.3 条目 7（基础 12 条）；refs: FR-1。
阈值（逐字自 §8.3 正文，进代码常量）：9 文件 / 1 GB
绑定物（T0 实证+编排者裁定=降级语义）：recv 侧 8 场景全单文件、9 文件 interop 严格面不存在，
取最接近面 send scenario5_multi_file_window_independent_and_id_order（push_ack_loop.rs:646，
2 文件、窗口独立+id 序）；9 文件批量与 UI 无卡顿维度归人工档（摘要行注记）。"""
import sys

import _ac_common as C

SCENARIO5 = ["scenario5_multi_file_window_independent_and_id_order"]


def env_ok():
    """环境探测：引擎级面单机即可。"""
    return True, ""


def impl_ok():
    """实现探测：被测产品是否存在（C-2 编译级判定）。"""
    return C.product_impl_ok()


def probe():
    """探针 + 断言：多文件窗口独立场景真跑绿（降级语义）。阈值：9 文件 / 1 GB"""
    ok, why = C.cargo_test_ok(["test", "-p", "aerofold-send", "--test", "push_ack_loop"],
                              SCENARIO5[0], SCENARIO5)
    if not ok:
        print("FAIL: %s" % why)
        return 1
    print("PASS: engine-level 2-file scenario5 绿; 9-file+UI 无卡顿->人工档")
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
