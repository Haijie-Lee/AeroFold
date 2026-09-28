#!/usr/bin/env python
"""AC-01 两端分别位于不同运营商网络（如电信 ↔ 移动），可完成端到端投递 — 验收探针（U-P-01 T1 实化，binding=T0 校准表 §9）。
source: SRS §8.3 条目 1（基础 12 条）；refs: FR-1。
阈值（逐字自 §8.3 正文，进代码常量）：无阈值
绑定物（资产在位 + USAGE 静态面）：docs/runbooks/e2e-three-network-matrix.md 在位；
client/src-tauri/examples/e2e.rs 在位；`cargo run --example e2e`（无参）出 USAGE 四子命令
loop/selfloop/sender/receiver（dispatch e2e.rs:1499-1504）+exit 2。
单行态=BLOCKED-ENV 维持：真网维度被 KI-018b 入口防护拦截（锚 docs/known-issues.md:28），
资产检查先行入 env_ok（plan 勘误 1 授权）；真网档执行法→runbooks/e2e-three-network-matrix.md。"""
import os
import sys

import _ac_common as C

USAGE_SUBCOMMANDS = ["loop", "selfloop", "sender", "receiver"]


def env_ok():
    """环境探测：先核真网档资产在位（勘误 1 授权的资产先行检查），再如实判网络不可达。"""
    runbook = os.path.join(C.REPO, "docs", "runbooks", "e2e-three-network-matrix.md")
    e2e_rs = os.path.join(C.REPO, "client", "src-tauri", "examples", "e2e.rs")
    missing = [p for p in (runbook, e2e_rs) if not os.path.isfile(p)]
    if missing:
        return False, "双端异运营商真实网络；且真网档资产缺失: %s" % ",".join(
            os.path.basename(m) for m in missing)
    return False, ("双端异运营商真实网络（KI-018b 入口防护拦截，锚 docs/known-issues.md:28；"
                   "runbook+examples/e2e.rs 资产已核在位）")


def impl_ok():
    """实现探测：被测产品是否存在（C-2 编译级判定）。"""
    return C.product_impl_ok()


def probe():
    """探针 + 断言：e2e 资产可执行面——无参调用出 USAGE 且 exit 2。阈值：无阈值"""
    r = C.cargo(["run", "--example", "e2e"], manifest_path=C.TAURI_MANIFEST)
    if r.returncode != 2:
        print("FAIL: 无参 e2e 期望 USAGE 形态 exit=2，实得 %d" % r.returncode)
        return 1
    absent = [s for s in USAGE_SUBCOMMANDS if s not in r.stdout]
    if absent:
        print("FAIL: USAGE 缺子命令: %s" % ",".join(absent))
        return 1
    print("PASS: USAGE 四子命令在位（真网执行档见 runbooks/e2e-three-network-matrix.md）")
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
