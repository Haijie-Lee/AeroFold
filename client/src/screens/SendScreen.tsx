import StatusDot from "../components/ui/StatusDot";
import Button from "../components/ui/Button";

/* 发送屏：hifi.html #sub-send 满配展示态 1:1 重建（纯静态，无逻辑；FR 标注 chips 不进产品） */
export function SendScreen() {
  return (
    <section>
      <div className="af-page-title">发送文件</div>
      <div className="af-page-desc">拖入文件 → 输入接收端密钥 → 对端在线才能发送。单次最多 9 个文件。</div>

      <div style={{ display: "grid", gridTemplateColumns: "1fr 340px", gap: "24px" }}>
        <div>
          <div className="af-card">
            <div className="af-card-h">
              <span className="af-card-t">文件清单</span>
              <span className="af-tag">3 / 9 个</span>
              <div className="af-card-h-right">
                <Button variant="ghost" size="sm">全部清空</Button>
              </div>
            </div>
            <div className="af-card-b">
              <div className="af-dropzone">
                <div className="af-dz-icon"></div>
                <div className="af-dropzone-big">将文件拖拽到此处，或点击选择</div>
                <div className="af-dropzone-small">支持多选 · 单次最多 9 个文件 · 单文件最大 100 GB</div>
              </div>
              <table className="af-tbl" style={{ marginTop: "18px" }}>
                <thead>
                  <tr>
                    <th style={{ width: "36px" }}></th>
                    <th>文件名</th>
                    <th>大小</th>
                    <th>类型</th>
                    <th style={{ width: "40px" }}></th>
                  </tr>
                </thead>
                <tbody>
                  <tr>
                    <td><div className="af-hatch" style={{ width: "20px", height: "24px", borderRadius: "2px" }}></div></td>
                    <td><b>发布会成片_终版_v3.mov</b></td>
                    <td className="af-num">12.8 GB</td>
                    <td><span className="af-tag">视频</span></td>
                    <td><Button variant="ghost" size="sm">×</Button></td>
                  </tr>
                  <tr>
                    <td><div className="af-hatch" style={{ width: "20px", height: "24px", borderRadius: "2px" }}></div></td>
                    <td><b>设计源文件合集_0921.zip</b></td>
                    <td className="af-num">4.21 GB</td>
                    <td><span className="af-tag">压缩包</span></td>
                    <td><Button variant="ghost" size="sm">×</Button></td>
                  </tr>
                  <tr>
                    <td><div className="af-hatch" style={{ width: "20px", height: "24px", borderRadius: "2px" }}></div></td>
                    <td><b>供应商合同扫描件.pdf</b></td>
                    <td className="af-num">86 MB</td>
                    <td><span className="af-tag">文档</span></td>
                    <td><Button variant="ghost" size="sm">×</Button></td>
                  </tr>
                </tbody>
              </table>
              <div style={{ display: "flex", justifyContent: "space-between", marginTop: "14px", fontSize: "var(--fs-13)", color: "var(--color-text-secondary)" }}>
                <span>共 <b style={{ color: "var(--color-text-primary)" }}>3 个文件 · 17.1 GB</b></span>
                <span>重名策略：自动重命名</span>
              </div>
            </div>
          </div>

          <div className="af-card">
            <div className="af-card-h">
              <span className="af-card-t">目标接收端</span>
              <span className="af-card-d">密钥校验通过后展示对端信息与在线状态</span>
            </div>
            <div className="af-card-b">
              <div style={{ display: "flex", gap: "10px", marginBottom: "18px" }}>
                <input
                  className="af-input"
                  style={{ flex: 1 }}
                  placeholder="粘贴密钥 / 分享链接 aerofold://pair?c=…"
                  readOnly
                />
                <Button variant="default">粘贴</Button>
              </div>
              <div style={{ border: "1px solid var(--color-border)", borderRadius: "4px", padding: "16px 20px", display: "flex", alignItems: "center", gap: "16px", background: "var(--color-bg-surface)" }}>
                <div className="af-hatch" style={{ width: "38px", height: "38px", borderRadius: "50%" }}></div>
                <div style={{ flex: 1 }}>
                  <div style={{ color: "var(--color-text-primary)", fontWeight: 700 }}>
                    MacBook-Pro-M4 <span className="af-tag">macOS</span> <span className="af-tag">临时密钥 · 需确认</span>
                  </div>
                  <div className="af-mono" style={{ fontSize: "var(--fs-12)", color: "var(--color-text-secondary)", marginTop: "4px" }}>
                    上次在线：刚刚 · 设备指纹 B1:77:0D:44:…
                  </div>
                </div>
                <span className="af-badge af-badge-solid">
                  <StatusDot state="online" />
                  在线
                </span>
              </div>
              <div style={{ border: "1px dashed var(--color-text-secondary)", borderRadius: "4px", padding: "14px 20px", marginTop: "14px" }}>
                <div style={{ fontSize: "var(--fs-12)", fontWeight: 700, color: "var(--color-text-secondary)", marginBottom: "10px" }}>
                  备选状态 · 接收端离线时
                </div>
                <div style={{ display: "flex", alignItems: "center", gap: "16px", flexWrap: "wrap" }}>
                  <span className="af-badge" id="send-offline-reason">
                    <StatusDot state="offline" />
                    离线（上次在线 2 小时前）
                  </span>
                  <label style={{ fontSize: "var(--fs-13)", color: "var(--color-text-primary)", display: "flex", gap: "8px", alignItems: "center" }}>
                    <span style={{ width: "14px", height: "14px", border: "1.5px solid var(--color-text-secondary)", borderRadius: "3px", display: "inline-block" }}></span>
                    上线后自动提醒我
                  </label>
                </div>
              </div>
            </div>
          </div>

          <div style={{ display: "flex", gap: "14px", alignItems: "center", flexWrap: "wrap" }}>
            <Button variant="default">网络体检</Button>
            <Button variant="primary">发送（17.1 GB → MacBook-Pro-M4）</Button>
            <span style={{ fontSize: "var(--fs-12)", color: "var(--color-text-secondary)" }}>
              点击时服务端二次校验在线状态，防竞态
            </span>
          </div>
          <div style={{ display: "flex", gap: "14px", alignItems: "center", marginTop: "12px" }}>
            <Button variant="default" disabled>网络体检</Button>
            <span style={{ fontSize: "var(--fs-12)", color: "var(--color-text-secondary)" }}>
              对端离线时按钮置灰，不产生误导性结果
            </span>
          </div>
        </div>

        <aside>
          <div className="af-card">
            <div className="af-card-h">
              <span className="af-card-t">发送前置检查</span>
            </div>
            <div className="af-card-b">
              <div className="af-statlist-row">
                <span>密钥校验</span>
                <b className="inline-flex items-center gap-2"><StatusDot state="online" />通过</b>
              </div>
              <div className="af-statlist-row">
                <span>接收端在线</span>
                <b className="inline-flex items-center gap-2"><StatusDot state="online" />在线</b>
              </div>
              <div className="af-statlist-row">
                <span>链路体检</span>
                <b className="inline-flex items-center gap-2"><StatusDot state="pending" />未体检（可选）</b>
              </div>
              <div className="af-annot">未体检时发送后自动探测路径（约 3 s）；30 分钟内的体检结果直接作为选路先验。</div>
            </div>
          </div>
          <div className="af-card">
            <div className="af-card-h">
              <span className="af-card-t">断点续传提示</span>
            </div>
            <div className="af-card-b" style={{ fontSize: "var(--fs-13)", color: "var(--color-text-primary)" }}>
              对端掉线时会话自动转为<b>等待上线</b>，进度不丢失；重新上线后自动续传或手动继续。
            </div>
          </div>
        </aside>
      </div>
    </section>
  );
}
