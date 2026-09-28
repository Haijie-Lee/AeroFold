#!/usr/bin/env python
"""AC-09 临时密钥 — 验收探针（U-P-01 T1 实化，binding=T0 校准表 §9）。
source: SRS §8.3 条目 9（基础 12 条）；refs: FR-5。
阈值（逐字自 §8.3 正文，进代码常量）：用后立即失效
绑定物（T0 校准实名，server 侧 9 个 go integration + client 侧 4 个 keyring 单测）：
TestKeysCreateFixedShape / TestKeysCreateTempTTLValidation / TestKeysListRuleH /
TestKeysRotateGraceAndImmediate / TestKeysSixthFixedConflict / TestKeysDeleteRevokeLifecycle /
TestKeysUnauthenticated / TestKeysListBadCursor400 / TestKeysAuditRowCountsOverWire
（keys_integration_test.go）；client：fetch_current_filters_mixed_list /
rotate_key_body_shapes_and_response_parse / create_key_bootstrap_body_and_parse /
create_key_ttl_clamped_to_server_range。
单行态：server 侧随 AC-08 同法（SKIP→BLOCKED-ENV，判绿=--- PASS 行数>0）；
client 单测绿入摘要行。"""
import sys

import _ac_common as C

GO_TESTS = [
    "TestKeysCreateFixedShape",
    "TestKeysCreateTempTTLValidation",
    "TestKeysListRuleH",
    "TestKeysRotateGraceAndImmediate",
    "TestKeysSixthFixedConflict",
    "TestKeysDeleteRevokeLifecycle",
    "TestKeysUnauthenticated",
    "TestKeysListBadCursor400",
    "TestKeysAuditRowCountsOverWire",
]
RUN_FILTER = "^(%s)$" % "|".join(GO_TESTS)
CLIENT_TESTS = [
    "fetch_current_filters_mixed_list",
    "rotate_key_body_shapes_and_response_parse",
    "create_key_bootstrap_body_and_parse",
    "create_key_ttl_clamped_to_server_range",
]


def env_ok():
    """环境探测：单机即可；PG 缺失由探针按 SKIP 形态如实判 ENV（见 probe）。"""
    return True, ""


def impl_ok():
    """实现探测：被测产品是否存在（C-2 编译级判定）。"""
    return C.product_impl_ok()


def probe():
    """探针 + 断言：client keyring 单测先绿（红=如实 FAIL），再真跑 keys integration。阈值：用后立即失效"""
    ok, why = C.cargo_test_ok(["test", "--manifest-path", C.TAURI_MANIFEST, "--lib"],
                              "keyring::", CLIENT_TESTS)
    if not ok:
        print("FAIL: client keyring %s" % why)
        return 1
    state, why = C.go_integration(RUN_FILTER, ["./internal/httpapi/"], GO_TESTS)
    if state == "FAIL":
        print("FAIL: %s" % why)
        return 1
    if state == "ENV":
        # client 4 绿作 engine-level 注记；完整测试名列表见本文件 GO_TESTS
        print("BLOCKED-ENV: %s; client keyring 4 单测绿" % why)
        return 3
    print("PASS: keys integration %s; client keyring 4 单测绿" % why)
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
