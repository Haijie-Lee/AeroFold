import StatusDot from "../components/ui/StatusDot";
import Button from "../components/ui/Button";

/* 传输屏：hifi.html #sub-transfer 满配展示态 1:1 重建（纯静态；FR chips 为裁定排除项不渲染） */
export function TransferScreen() {
  return (
    <section>
      <div className="af-page-title">传输</div>
      <div className="af-page-desc">
        链路类型、实测速率、是否占用服务端带宽必须如实标注，不得静默。
      </div>

      <div className="af-card">
        <div className="af-card-h">
          <span className="af-card-t">会话状态机（图例）</span>
          <span className="af-card-d">UI 以可读叙事呈现，而非状态码</span>
        </div>
        <div className="af-card-b">
          <div className="af-legendflow">
            <span className="af-statechip">pending 待确认</span>
            <span className="sep">→</span>
            <span className="af-statechip">accepted 已接受</span>
            <span className="sep">→</span>
            <span className="af-statechip">connecting 建链中</span>
            <span className="sep">→</span>
            <span className="af-statechip">relay_verifying 中继验收</span>
            <span className="sep">→</span>
            <span className="af-statechip">awaiting_consent 等待知情决策</span>
            <span className="sep">→</span>
            <span className="af-statechip af-statechip-hl">transferring 传输中</span>
            <span className="sep">→</span>
            <span className="af-statechip">verifying 校验</span>
            <span className="sep">→</span>
            <span className="af-statechip">completed 完成</span>
          </div>
          <div className="af-legendflow" style={{ marginTop: "10px" }}>
            侧支：<span className="af-statechip">paused 暂停</span>
            <span className="af-statechip">rejected 拒绝</span>
            <span className="af-statechip">failed 失败</span>
            <span className="af-statechip">abandoned 放弃</span>
          </div>
        </div>
      </div>

      <div className="af-card">
        <div className="af-card-h">
          <span className="af-card-t">发布会成片_终版_v3.mov 等 3 个文件</span>
          <span className="af-badge af-badge-solid">
            <span className="af-sq"></span>P2P 直连 · 62.4 Mbps · 不占用服务端带宽
          </span>
          <div className="af-card-h-right">
            <Button size="sm">暂停</Button>
            <Button variant="ghost" size="sm">
              取消
            </Button>
          </div>
        </div>
        <div className="af-card-b">
          <div style={{ display: "flex", alignItems: "center", gap: "18px", marginBottom: "14px" }}>
            <div className="af-bar">
              <i style={{ width: "47%" }}></i>
            </div>
            <span
              className="af-mono"
              style={{
                fontSize: "var(--fs-24)",
                fontWeight: 700,
                color: "var(--color-text-primary)",
              }}
            >
              47%
            </span>
          </div>
          <div
            style={{
              display: "flex",
              gap: "28px",
              fontFamily: "var(--font-mono)",
              fontSize: "var(--fs-12)",
              color: "var(--color-text-secondary)",
              flexWrap: "wrap",
            }}
          >
            <span>
              速率 <b style={{ color: "var(--color-text-primary)" }}>62.4 Mbps</b>
            </span>
            <span>
              剩余 <b style={{ color: "var(--color-text-primary)" }}>约 37 分钟</b>
            </span>
            <span>
              已传 <b style={{ color: "var(--color-text-primary)" }}>8.0 / 17.1 GB</b>
            </span>
            <span>路径：IPv4 UDP 打洞</span>
          </div>
          <div style={{ marginTop: "16px", display: "grid", gap: "10px" }}>
            <div
              style={{
                display: "flex",
                alignItems: "center",
                gap: "12px",
                fontSize: "var(--fs-13)",
                color: "var(--color-text-secondary)",
              }}
            >
              <span
                style={{
                  width: "230px",
                  overflow: "hidden",
                  textOverflow: "ellipsis",
                  whiteSpace: "nowrap",
                }}
              >
                发布会成片_终版_v3.mov
              </span>
              <div className="af-mini-bar" style={{ flex: 1 }}>
                <i style={{ width: "64%" }}></i>
              </div>
              <span
                className="af-mono"
                style={{ fontSize: "var(--fs-12)", color: "var(--color-text-primary)" }}
              >
                64%
              </span>
            </div>
            <div
              style={{
                display: "flex",
                alignItems: "center",
                gap: "12px",
                fontSize: "var(--fs-13)",
                color: "var(--color-text-secondary)",
              }}
            >
              <span
                style={{
                  width: "230px",
                  overflow: "hidden",
                  textOverflow: "ellipsis",
                  whiteSpace: "nowrap",
                }}
              >
                设计源文件合集_0921.zip
              </span>
              <div className="af-mini-bar" style={{ flex: 1 }}>
                <i style={{ width: "31%" }}></i>
              </div>
              <span
                className="af-mono"
                style={{ fontSize: "var(--fs-12)", color: "var(--color-text-primary)" }}
              >
                31%
              </span>
            </div>
            <div
              style={{
                display: "flex",
                alignItems: "center",
                gap: "12px",
                fontSize: "var(--fs-13)",
                color: "var(--color-text-secondary)",
              }}
            >
              <span style={{ width: "230px" }}>供应商合同扫描件.pdf</span>
              <div className="af-mini-bar" style={{ flex: 1 }}>
                <i style={{ width: "0" }}></i>
              </div>
              <span className="af-mono" style={{ fontSize: "var(--fs-12)" }}>
                排队中
              </span>
            </div>
          </div>
        </div>
      </div>

      <div className="af-card">
        <div className="af-card-h">
          <span className="af-card-t">素材归档_2026Q3.zip（9.8 GB）</span>
          <span className="af-badge">
            <span className="af-sq"></span>中继兜底 · 28.7 Mbps · 占用服务端带宽
          </span>
          <span className="af-tag">回切探测中</span>
          <div className="af-card-h-right">
            <Button size="sm">暂停</Button>
            <Button variant="ghost" size="sm">
              取消
            </Button>
          </div>
        </div>
        <div className="af-card-b">
          <div className="af-chain">
            <b>直连尝试失败</b>
            <span className="arrow">→</span>双方均为对称型 NAT<span className="arrow">→</span>
            <b>中继候选池短探（3 节点）</b>
            <span className="arrow">→</span>
            <b>实测 28.7 Mbps</b>（≥ 保底门槛 5 Mbps）
            <span className="arrow">→</span>预计 <b>约 47 分钟</b>
            <span className="arrow">→</span>将占用服务端带宽约 <b>19.6 GB</b>
          </div>
          <div className="af-annot">
            <b>回切闭环</b>：每 120 s 低占空比重探直连（≤ 2 s）；直连 ≥ 中继 1.2× 时无损切回。
            <b>降级不改变授权语义</b>：密钥 / 白名单 / 确认 / E2E 一致。
          </div>
        </div>
      </div>

      <div className="af-card">
        <div className="af-card-h">
          <span className="af-card-t">备份镜像_0918.img（64 GB）</span>
          <span className="af-badge">
            <StatusDot state="offline" />
            等待接收端上线 · 已传 63% 不丢失
          </span>
          <span className="af-tag">paused(peer_offline)</span>
          <div className="af-card-h-right">
            <Button size="sm" disabled>
              继续发送
            </Button>
            <Button variant="ghost" size="sm">
              取消
            </Button>
          </div>
        </div>
        <div
          className="af-card-b"
          style={{ fontSize: "var(--fs-13)", color: "var(--color-text-primary)" }}
        >
          对端重新上线后自动续传，或点击「继续发送」——复用同一会话与已确认位图，不重建会话。
        </div>
      </div>

      <div style={{ marginTop: "8px" }}>
        <div className="af-dialog">
          <div className="af-dlg-h">中继速率低于保底门槛</div>
          <div className="af-dlg-b">
            <dl className="af-kv" style={{ gridTemplateColumns: "120px 1fr" }}>
              <dt>实测速率</dt>
              <dd>
                <b
                  className="af-mono"
                  style={{ fontSize: "var(--fs-15)", color: "var(--color-state-danger)" }}
                >
                  3.2 Mbps
                </b>
                （低于门槛 5 Mbps，高于绝对下限 1 Mbps）
              </dd>
              <dt>预计耗时</dt>
              <dd>
                10 GB 约 <b>7.2 小时</b>
              </dd>
              <dt>服务端带宽</dt>
              <dd>
                将占用约 <b>20 GB（2×）</b>
              </dd>
              <dt>说明</dt>
              <dd style={{ fontSize: "var(--fs-13)" }}>
                已尝试 3 个中继节点均未达标，并已做 UDP 端口轮换重试直连。是否继续由你决定。
              </dd>
            </dl>
          </div>
          <div className="af-dlg-f">
            <Button variant="default">取消</Button>
            <Button variant="default">改用严格直连</Button>
            <Button variant="primary">仍要继续</Button>
          </div>
        </div>
      </div>
    </section>
  );
}
