#!/usr/bin/env python
"""AC-04 接收端离线门控 — 验收探针（U-P-01 T1 实化，binding=T0 校准表 §9）。
source: SRS §8.3 条目 4（基础 12 条）；refs: FR-3。
阈值（口径自 §8.3 条目 4，进代码常量）：45 s 置灰 / 409 RECEIVER_OFFLINE。§8.3 条目 4 的端到端验收上限为 48 s（45 s 判定 + ≤3 s UI 呈现），本常量取判定窗 45 s
绑定物（壳层 presence 单测，T0 校准实名 5 个）：reconnect_emits_offline_online（presence.rs:453）、
challenge_401_emits_offline_and_errors（:491）、auth_frame_flat_three_keys_verifiable、
heartbeat_interval_bounded、ws_url_derivation。"""
import sys

import _ac_common as C

PRESENCE_TESTS = [
    "reconnect_emits_offline_online",
    "challenge_401_emits_offline_and_errors",
    "auth_frame_flat_three_keys_verifiable",
    "heartbeat_interval_bounded",
    "ws_url_derivation",
]


def env_ok():
    """环境探测：单机即可。"""
    return True, ""


def impl_ok():
    """实现探测：被测产品是否存在（C-2 编译级判定）。"""
    return C.product_impl_ok()


def probe():
    """探针 + 断言：presence 离线门控 5 单测真跑绿。阈值：45 s 置灰 / 409 RECEIVER_OFFLINE"""
    ok, why = C.cargo_test_ok(["test", "--manifest-path", C.TAURI_MANIFEST, "--lib"],
                              "presence::", PRESENCE_TESTS)
    if not ok:
        print("FAIL: %s" % why)
        return 1
    print("PASS: presence 离线门控 5 单测绿（reconnect/challenge_401/auth_frame/heartbeat/ws_url）")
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
