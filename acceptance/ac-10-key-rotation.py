#!/usr/bin/env python
"""AC-10 临时密钥轮换 — 验收探针（U-P-01 T1 实化，binding=T0 校准表 §9）。
source: SRS §8.3 条目 10（基础 12 条）；refs: FR-5。
阈值（逐字自 §8.3 正文，进代码常量）：宽限期 / 刷新即失效 / 会话不中断
绑定物（壳层 keyring 单测，T0 校准实名 15 个）：decide_paused_wins_over_rotation_window /
decide_no_key_rotates_with_grace / decide_renew_window_boundary_and_clamp_min /
decide_short_ttl_key_waits_half_ttl / decide_renew_window_is_min_of_ahead_and_half_ttl /
decide_wait_clamped_and_elapsed_deducted / decide_fixed_and_non_active_wait /
rotate_key_body_shapes_and_response_parse / create_key_bootstrap_body_and_parse /
create_key_ttl_clamped_to_server_range / fetch_current_filters_mixed_list /
fetch_current_empty_list_returns_none / pause_flag_and_plaintext_cache_round_trip /
ttl_remaining_parse_and_saturation / ttl_target_from_settings_minutes_scale。"""
import sys

import _ac_common as C

KEYRING_TESTS = [
    "decide_paused_wins_over_rotation_window",
    "decide_no_key_rotates_with_grace",
    "decide_renew_window_boundary_and_clamp_min",
    "decide_short_ttl_key_waits_half_ttl",
    "decide_renew_window_is_min_of_ahead_and_half_ttl",
    "decide_wait_clamped_and_elapsed_deducted",
    "decide_fixed_and_non_active_wait",
    "rotate_key_body_shapes_and_response_parse",
    "create_key_bootstrap_body_and_parse",
    "create_key_ttl_clamped_to_server_range",
    "fetch_current_filters_mixed_list",
    "fetch_current_empty_list_returns_none",
    "pause_flag_and_plaintext_cache_round_trip",
    "ttl_remaining_parse_and_saturation",
    "ttl_target_from_settings_minutes_scale",
]


def env_ok():
    """环境探测：单机即可。"""
    return True, ""


def impl_ok():
    """实现探测：被测产品是否存在（C-2 编译级判定）。"""
    return C.product_impl_ok()


def probe():
    """探针 + 断言：keyring 15 单测逐一真跑绿。阈值：宽限期 / 刷新即失效 / 会话不中断"""
    ok, why = C.cargo_test_ok(["test", "--manifest-path", C.TAURI_MANIFEST, "--lib"],
                              "keyring::", KEYRING_TESTS)
    if not ok:
        print("FAIL: %s" % why)
        return 1
    print("PASS: keyring 15 单测绿（decide 宽限/钳制 + rotate/bootstrap + ttl 解析）")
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
