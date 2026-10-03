#!/usr/bin/env python
"""AC-16 链路可见性 — 验收探针（U-P-01 T1 实化，binding=T0 校准表 §9，勘误 1 授权 env_ok/impl_ok 改造）。
source: SRS §8.3 条目 16（C5 新增）；refs: FR-8。
阈值（逐字自 §8.3 正文，进代码常量）：UI 链路类型/速率与抓包一致
绑定物：实现已就绪（PC-02 C1-C10，2026-10-04；TODO 行 29/30 已【2026-10-04 关闭】，
KI-020 产品缺口锚解除）；阈值=真实传输+抓包对比 → GUI 真人验收归用户窗口
（AC-15/AC-17 同族 blocked-env 判例）。impl_ok=静态在场检查；env_ok=物理验收面如实挡。
出处钉文本锚行首匹配、不钉行号——TODO 表行会漂移（2026-09-28 审查实证原 :28-29 已漂）。"""
import os
import sys

REPO = os.path.normpath(os.path.join(os.path.dirname(__file__), ".."))
ENV_NEED = "真实传输会话 + 抓包工具（UI 显示与抓包对比——真人窗口）"
IMPL_NEED = "链路体检面（FR-9.1-9.14 + Layer B 探针发起侧）"
ENV_CLASS = "product"  # 勘误 1 授权：network→product 改写（历史：使 BLOCKED-IMPL 可达）

# 实现在场锚（静态存在性——PC-02 交付面；缺任一=实现缺口回 BLOCKED-IMPL）
IMPL_ARTIFACTS = [
    "crates/aerofold-checkup/src/layer_b.rs",       # Layer B 探针发起侧
    "crates/aerofold-checkup/src/responder.rs",     # 统一应答器（回显+QUIC 同口）
    "client/src-tauri/src/checkup.rs",              # 壳命令面（三命令+进度+取消）
    "client/src/screens/CheckupScreen.tsx",         # 体检 UI（四区报告+进度）
]


def env_ok():
    """环境探测：阈值需真实传输+抓包对比（真人验收，用户窗口）——单机自动探针不可代。"""
    return False, "阈值需 " + ENV_NEED + "——待用户窗口物理验收"


def impl_ok():
    """实现探测：静态在场检查（PC-02 C1-C10 交付面；2026-10-04 起实现不再缺席）。"""
    missing = [a for a in IMPL_ARTIFACTS if not os.path.isfile(os.path.join(REPO, a))]
    if missing:
        return False, IMPL_NEED + " 缺失件：" + ", ".join(missing)
    return True, ""


def probe():
    """探针 + 断言：实现就绪后执行。阈值：UI 链路类型/速率与抓包一致（真人窗口面）。"""
    raise NotImplementedError("阈值需真实传输+抓包对比——本探针面不可自动达成（env_ok 已挡）")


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
