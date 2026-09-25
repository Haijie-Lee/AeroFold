import Button from "../components/ui/Button";

/* 收件箱屏：hifi.html #sub-inbox 满配展示态 1:1 重建（纯静态；FR chips 为裁定排除项不渲染） */
export function InboxScreen() {
  return (
    <section>
      <div className="af-page-title">收件箱</div>
      <div className="af-page-desc">
        确认请求、进行中接收、待续收会话集中于此。保存目录默认 ~/Downloads/AeroFold。
      </div>

      <div style={{ display: "flex", gap: "28px", alignItems: "flex-start", flexWrap: "wrap" }}>
        <div className="af-dialog">
          <div className="af-dlg-h">收到文件投递请求</div>
          <div className="af-dlg-b">
            <dl className="af-kv" style={{ gridTemplateColumns: "100px 1fr" }}>
              <dt>来自</dt>
              <dd>
                <b>WIN-OFFICE-BJ</b> · Windows 10
              </dd>
              <dt>来源 IP</dt>
              <dd className="af-mono" style={{ fontSize: "var(--fs-13)" }}>
                219.143.xx.xx
              </dd>
              <dt>密钥类型</dt>
              <dd>临时密钥（AF7K-2M9Q）· 需确认</dd>
              <dt>文件清单</dt>
              <dd style={{ fontSize: "var(--fs-13)" }}>
                发布会成片_终版_v3.mov{" "}
                <span className="af-mono" style={{ color: "var(--color-text-secondary)" }}>
                  12.8 GB
                </span>
                <br />
                设计源文件合集_0921.zip{" "}
                <span className="af-mono" style={{ color: "var(--color-text-secondary)" }}>
                  4.21 GB
                </span>
                <br />
                供应商合同扫描件.pdf{" "}
                <span className="af-mono" style={{ color: "var(--color-text-secondary)" }}>
                  86 MB
                </span>
              </dd>
              <dt>合计</dt>
              <dd>
                <b>3 个文件 · 17.1 GB</b>
              </dd>
              <dt>保存到</dt>
              <dd>
                ~/Downloads/AeroFold{" "}
                <Button variant="ghost" size="sm" style={{ marginLeft: "6px" }}>
                  更改
                </Button>
              </dd>
            </dl>
          </div>
          <div className="af-dlg-f" style={{ justifyContent: "space-between" }}>
            <label
              style={{
                fontSize: "var(--fs-13)",
                color: "var(--color-text-primary)",
                display: "flex",
                gap: "8px",
                alignItems: "center",
              }}
            >
              <input type="checkbox" />
              记住此设备到白名单
            </label>
            <div style={{ display: "flex", gap: "12px" }}>
              <Button variant="default">拒绝（记录原因）</Button>
              <Button variant="primary">接受</Button>
            </div>
          </div>
        </div>

        <div style={{ flex: 1, minWidth: "320px" }}>
          <div className="af-card" style={{ marginBottom: "24px" }}>
            <div className="af-card-h">
              <span className="af-card-t">接收中 · 来自 WIN-OFFICE-BJ</span>
              <span className="af-badge af-badge-solid">
                <span className="af-sq"></span>P2P 直连 · 62.4 Mbps · 端到端加密
              </span>
              <div className="af-card-h-right">
                <Button size="sm">暂停</Button>
              </div>
            </div>
            <div className="af-card-b">
              <div
                style={{ display: "flex", alignItems: "center", gap: "18px", marginBottom: "14px" }}
              >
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
                      width: "210px",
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
              </div>
              <div className="af-annot">
                seek 写入 .part → BLAKE3 整文件校验 → 原子改名落盘；服务端不落盘。
              </div>
            </div>
          </div>

          <div className="af-card" style={{ margin: 0 }}>
            <div className="af-card-h">
              <span className="af-card-t">待续收会话</span>
            </div>
            <div className="af-card-b">
              <div className="af-statlist-row">
                <span style={{ display: "flex", flexDirection: "column" }}>
                  <b>备份镜像_0918.img · 来自 Lab-WS-01</b>
                  <span
                    className="af-mono"
                    style={{
                      fontSize: "var(--fs-11)",
                      color: "var(--color-text-secondary)",
                      marginTop: "4px",
                    }}
                  >
                    已收 63% · 等待对端上线，.part 与分片位图已保留
                  </span>
                </span>
                <Button size="sm" disabled>
                  等待对端
                </Button>
              </div>
              <div className="af-annot">
                接收端为断点续传的<b>权威方</b>：本地 .part 与位图不因重启 / 离线丢弃。
                完成后系统通知，可一键打开所在目录。
              </div>
            </div>
          </div>
        </div>
      </div>
    </section>
  );
}
