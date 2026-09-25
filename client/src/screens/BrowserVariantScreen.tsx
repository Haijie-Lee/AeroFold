import Button from "../components/ui/Button";

/* 浏览器收件变体屏：hifi.html #sub-browser 满配展示态 1:1 重建（纯静态；FR chips 为裁定排除项不渲染） */
export function BrowserVariantScreen() {
  return (
    <section>
      <div className="af-page-title">浏览器收件变体</div>
      <div className="af-page-desc">
        同一套接收端 Web UI
        在「未装客户端」时的降级形态：临时密钥配对链接直接在浏览器打开，免安装接收。
      </div>

      <div className="af-brow">
        <div className="af-brow-top">
          <i></i>
          <i></i>
          <i></i>
          <div className="af-brow-url">https://send.aerofold.example.cn/r/AF7K-2M9Q</div>
        </div>
        <div style={{ padding: "28px 32px 36px" }}>
          <div className="af-alert af-alert-warn">
            <div className="af-alert-t">浏览器模式限制</div>
            <div className="af-alert-b">
              浏览器无法参与 P2P 直连（无原生 UDP / 打洞能力），本次传输<b>必然经服务端中继</b>
              、占用服务端带宽。安装桌面客户端可获得直连速度与断点续传。
            </div>
          </div>

          <div className="af-card">
            <div className="af-card-h">
              <span className="af-card-t">确认接收</span>
              <span className="af-card-d">临时密钥已通过链接带参填入</span>
            </div>
            <div className="af-card-b">
              <dl className="af-kv" style={{ gridTemplateColumns: "110px 1fr" }}>
                <dt>来自</dt>
                <dd>
                  <b>WIN-OFFICE-BJ</b> · Windows 10 · IP 219.143.xx.xx
                </dd>
                <dt>文件</dt>
                <dd>
                  供应商合同扫描件.pdf 等 <b>2 个文件 · 1.2 GB</b>
                </dd>
                <dt>保存方式</dt>
                <dd style={{ fontSize: "var(--fs-13)" }}>
                  浏览器将以<b>分段下载</b>方式落盘；&gt; 2 GB 文件建议安装客户端，避免内存限制
                </dd>
              </dl>
              <div style={{ display: "flex", gap: "12px", marginTop: "18px" }}>
                <Button variant="default">拒绝</Button>
                <Button variant="primary">接受并开始接收</Button>
              </div>
            </div>
          </div>

          <div className="af-card">
            <div className="af-card-h">
              <span className="af-card-t">接收中</span>
              <span className="af-badge">
                <span className="af-sq"></span>HTTP 中继 · 21.5 Mbps · 占用服务端带宽
              </span>
              <div className="af-card-h-right">
                <Button size="sm">取消</Button>
              </div>
            </div>
            <div className="af-card-b">
              <div
                style={{ display: "flex", alignItems: "center", gap: "18px", marginBottom: "14px" }}
              >
                <div className="af-bar">
                  <i style={{ width: "58%" }}></i>
                </div>
                <span
                  className="af-mono"
                  style={{
                    fontSize: "var(--fs-24)",
                    fontWeight: 700,
                    color: "var(--color-text-primary)",
                  }}
                >
                  58%
                </span>
              </div>
              <div style={{ display: "grid", gap: "10px" }}>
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
                      width: "210px",
                      overflow: "hidden",
                      textOverflow: "ellipsis",
                      whiteSpace: "nowrap",
                    }}
                  >
                    供应商合同扫描件.pdf
                  </span>
                  <div className="af-mini-bar" style={{ flex: 1 }}>
                    <i style={{ width: "100%" }}></i>
                  </div>
                  <span
                    className="af-mono"
                    style={{ fontSize: "var(--fs-12)", color: "var(--color-text-primary)" }}
                  >
                    完成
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
                      width: "210px",
                      overflow: "hidden",
                      textOverflow: "ellipsis",
                      whiteSpace: "nowrap",
                    }}
                  >
                    报价单_2026Q3.xlsx
                  </span>
                  <div className="af-mini-bar" style={{ flex: 1 }}>
                    <i style={{ width: "16%" }}></i>
                  </div>
                  <span
                    className="af-mono"
                    style={{ fontSize: "var(--fs-12)", color: "var(--color-text-primary)" }}
                  >
                    16%
                  </span>
                </div>
              </div>
              <div className="af-annot" style={{ marginTop: "14px" }}>
                <b>与桌面端的差异</b>：标签页关闭即中断，且<b>不支持断点续传</b>
                （续传元数据存于桌面客户端本地 SQLite）。兼容性提示按浏览器差异化展示。
              </div>
            </div>
          </div>
        </div>
      </div>
    </section>
  );
}
