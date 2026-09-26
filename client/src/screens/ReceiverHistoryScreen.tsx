import StatusDot from "../components/ui/StatusDot";
import Button from "../components/ui/Button";

/* 接收历史屏：hifi.html 接收端 #sub-history 满配展示态 1:1 重建（纯静态；FR chips 为裁定排除项不渲染） */
export function ReceiverHistoryScreen() {
  return (
    <section>
      <div className="af-page-title">接收历史</div>
      <div className="af-page-desc">
        本机接收过的全部会话与文件，支持查看详情、失败重试与 .part 残留清理。
      </div>

      <div
        className="af-card"
        style={{
          display: "flex",
          gap: "12px",
          alignItems: "center",
          padding: "14px 20px",
          flexWrap: "wrap",
          marginBottom: "20px",
        }}
      >
        <span className="af-tag">时间：近 7 天</span>
        <span className="af-tag">来源：全部</span>
        <span className="af-tag">状态：全部</span>
        <span
          style={{
            fontSize: "var(--fs-12)",
            color: "var(--color-text-secondary)",
            marginLeft: "auto",
          }}
        >
          共 31 个文件 · .part 残留 2 个
        </span>
      </div>

      <div className="af-card">
        <div className="af-card-h">
          <span className="af-card-t">已接收文件</span>
          <span className="af-card-d">校验通过并原子改名落盘后的最终文件</span>
          <div className="af-card-h-right">
            <Button size="sm">批量导出清单</Button>
          </div>
        </div>
        <div className="af-card-b" style={{ padding: "0 20px 10px" }}>
          <div className="af-tbl-wrap">
            <table className="af-tbl">
              <thead>
                <tr>
                  <th>文件名</th>
                  <th>来源（发送端）</th>
                  <th>状态</th>
                  <th>大小</th>
                  <th>校验</th>
                  <th>接收时间</th>
                  <th>位置</th>
                  <th style={{ width: "180px" }}>操作</th>
                </tr>
              </thead>
              <tbody>
                <tr>
                  <td>
                    <b>季度汇报素材包_v2.zip</b>
                  </td>
                  <td>WIN-OFFICE-BJ</td>
                  <td>
                    <span className="af-statechip">completed</span>
                  </td>
                  <td className="af-num">3.2 GB</td>
                  <td>
                    <span className="inline-flex items-center gap-2">
                      <StatusDot state="online" />
                      BLAKE3 通过
                    </span>
                  </td>
                  <td className="af-num">今天 13:55</td>
                  <td className="af-mono" style={{ fontSize: "var(--fs-11)" }}>
                    ~/Downloads/AeroFold/
                  </td>
                  <td>
                    <Button size="sm">打开目录</Button>{" "}
                    <Button variant="ghost" size="sm">
                      详情
                    </Button>
                  </td>
                </tr>
                <tr>
                  <td>
                    <b>供应商合同扫描件.pdf</b>
                  </td>
                  <td>WIN-OFFICE-BJ</td>
                  <td>
                    <span className="af-statechip">completed</span>
                  </td>
                  <td className="af-num">86 MB</td>
                  <td>
                    <span className="inline-flex items-center gap-2">
                      <StatusDot state="online" />
                      BLAKE3 通过
                    </span>
                  </td>
                  <td className="af-num">今天 11:02</td>
                  <td className="af-mono" style={{ fontSize: "var(--fs-11)" }}>
                    ~/Downloads/AeroFold/
                  </td>
                  <td>
                    <Button size="sm">打开目录</Button>{" "}
                    <Button variant="ghost" size="sm">
                      详情
                    </Button>
                  </td>
                </tr>
                <tr>
                  <td>
                    <b>实验室数据集_0919.tar</b>
                  </td>
                  <td>Lab-WS-01</td>
                  <td>
                    <span className="af-statechip">failed</span>
                  </td>
                  <td className="af-num">18.4 GB</td>
                  <td>
                    <span className="inline-flex items-center gap-2">
                      <StatusDot state="offline" />
                      校验失败 · 分片已自动重传 1 次
                    </span>
                  </td>
                  <td className="af-num">09-19</td>
                  <td className="af-mono" style={{ fontSize: "var(--fs-11)" }}>
                    ~/Downloads/AeroFold/
                  </td>
                  <td>
                    <Button size="sm">等待对端重发</Button>{" "}
                    <Button variant="ghost" size="sm">
                      归因
                    </Button>
                  </td>
                </tr>
              </tbody>
            </table>
          </div>
          <div className="af-annot">
            <b>失败语义</b>：.part 与位图保留，对端重发时从缺失分片续传，不从头开始。
            校验失败分片自动重传，整文件校验通过率目标 100%。
          </div>
        </div>
      </div>

      <div className="af-card">
        <div className="af-card-h">
          <span className="af-card-t">.part 残留与待续收会话</span>
          <div className="af-card-h-right">
            <Button size="sm">全部保留</Button>
            <Button size="sm">清理已过期</Button>
          </div>
        </div>
        <div className="af-card-b" style={{ padding: "0 20px 10px" }}>
          <div className="af-tbl-wrap">
            <table className="af-tbl">
              <thead>
                <tr>
                  <th>会话 / 文件</th>
                  <th>来源</th>
                  <th>已收进度</th>
                  <th>残留占用</th>
                  <th>保留期</th>
                  <th style={{ width: "160px" }}>操作</th>
                </tr>
              </thead>
              <tbody>
                <tr>
                  <td>
                    <b>备份镜像_0918.img</b>
                    <div
                      className="af-mono"
                      style={{
                        fontSize: "var(--fs-11)",
                        color: "var(--color-text-secondary)",
                        marginTop: "3px",
                      }}
                    >
                      s-5c9e… · paused(peer_offline)
                    </div>
                  </td>
                  <td>Lab-WS-01</td>
                  <td>
                    <div style={{ display: "flex", alignItems: "center", gap: "10px" }}>
                      <div className="af-mini-bar" style={{ width: "110px" }}>
                        <i style={{ width: "63%" }}></i>
                      </div>
                      <span className="af-num">63%</span>
                    </div>
                  </td>
                  <td className="af-num">40.3 GB</td>
                  <td className="af-num">剩余 4 天</td>
                  <td>
                    <Button size="sm">保留</Button>{" "}
                    <Button variant="ghost" size="sm">
                      立即清理
                    </Button>
                  </td>
                </tr>
                <tr>
                  <td>
                    <b>季度报表包_0920.7z</b>
                    <div
                      className="af-mono"
                      style={{
                        fontSize: "var(--fs-11)",
                        color: "var(--color-text-secondary)",
                        marginTop: "3px",
                      }}
                    >
                      s-4c8a… · failed
                    </div>
                  </td>
                  <td>WIN-ARCHIVE-SZ</td>
                  <td>
                    <div style={{ display: "flex", alignItems: "center", gap: "10px" }}>
                      <div className="af-mini-bar" style={{ width: "110px" }}>
                        <i style={{ width: "12%" }}></i>
                      </div>
                      <span className="af-num">12%</span>
                    </div>
                  </td>
                  <td className="af-num">268 MB</td>
                  <td className="af-num">剩余 6 天</td>
                  <td>
                    <Button size="sm">保留</Button>{" "}
                    <Button variant="ghost" size="sm">
                      立即清理
                    </Button>
                  </td>
                </tr>
              </tbody>
            </table>
          </div>
          <div className="af-annot">
            <b>残留规则</b>：.part 与位图在重启 / 长离线期间<b>必须保留</b>；超保留期（默认 7
            天）才可清理并标记 abandoned。清理前展示可释放空间并二次确认——清理后永久不可续传。
          </div>
        </div>
      </div>
    </section>
  );
}
