/* 链路体检屏（UR-03 T6 规划中占位）：诊断链路（契约 §3.9 /diag/*）服务端已备、
   客户端未接入——假体检报告/假 NAT 画像已清场，占位明标规划中。 */
export function CheckupScreen() {
  return (
    <section>
      <div className="af-page-title">链路体检</div>
      <div className="af-page-desc">
        发起传输前的三层递进探测：本机网络画像 / 候选路径连通性 / 双向带宽实测（FR-9）。
      </div>
      <div className="af-card">
        <div
          className="af-card-b"
          style={{
            padding: "var(--space-32) var(--space-20)",
            textAlign: "center",
            color: "var(--color-text-secondary)",
          }}
        >
          该能力开发中——当前版本未接入诊断链路。发送前可参考「发送」页对端在线状态；传输中的实际速率以会话卡实时显示为准。
        </div>
      </div>
    </section>
  );
}
