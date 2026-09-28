#!/usr/bin/env python
"""AC-36 降级不改变授权语义 — 验收探针（U-P-01 T1 实化，binding=T0 校准表 §9，勘误 1 授权 env_ok/ENV_CLASS 改写）。
source: SRS §8.3 条目 36（v0.5 新增）；refs: FR-10.8。
阈值（逐字自 §8.3 正文，进代码常量）：直连/中继下授权判定、弹窗、加密完全一致；中继抓包为密文
绑定物（壳层集成测试，T0 校准实名，勘误 15：实名带 strict_direct_loop_ 前缀）：
strict_direct_loop_punch_fpx_quic_run_send_full_ring（tests/strict_direct_loop.rs:268）——
FPX/QUIC 信道复用全环（mock REST 应答器+memory 对，不涉真网）。"""
import sys

import _ac_common as C

ENV_CLASS = "product"  # 勘误 1 授权：network→product 改写（回环测试面在本机可达）

LOOP_TEST = ["strict_direct_loop_punch_fpx_quic_run_send_full_ring"]


def env_ok():
    """环境探测：回环面单机即可（中继抓包密文维度归真网档）。"""
    return True, ""


def impl_ok():
    """实现探测：被测产品是否存在（C-2 编译级判定）。"""
    return C.product_impl_ok()


def probe():
    """探针 + 断言：FPX/QUIC 信道复用全环真跑绿。阈值：降级下授权语义完全一致"""
    ok, why = C.cargo_test_ok(
        ["test", "--manifest-path", C.TAURI_MANIFEST, "--test", "strict_direct_loop"],
        LOOP_TEST[0], LOOP_TEST)
    if not ok:
        print("FAIL: %s" % why)
        return 1
    print("PASS: FPX/QUIC 信道复用全环绿（strict_direct_loop；中继抓包档归真网）")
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
