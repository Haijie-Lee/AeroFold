import Button from "../components/ui/Button";
import { useState } from "react";

/* 传输历史屏：hifi.html 发送端 #sub-history 满配展示态 1:1 重建（纯静态；FR chips 为裁定排除项不渲染） */

const SESSIONS = [
  {
    name: "发布会成片_终版_v3.mov 等 3 个",
    sub: "s-8f31… · 固定密钥",
    peer: "MacBook-Pro-M4",
    state: "transferring",
    stateHl: true,
    path: "直连",
    speed: "62.4 Mbps",
    progress: "47% · 17.1 GB",
    time: "今天 14:02",
    actions: ["暂停", "详情"],
  },
  {
    name: "素材归档_2026Q3.zip",
    sub: "s-77a2… · 临时密钥",
    peer: "Mac-mini-Lab",
    state: "paused",
    path: "中继·华东",
    speed: "28.7 Mbps",
    progress: "63% · 9.8 GB",
    time: "今天 12:40",
    actions: ["等待对端", "详情"],
    disabledFirst: true,
  },
  {
    name: "季度报表包_0920.7z",
    sub: "s-4c8a… · 临时密钥",
    peer: "WIN-ARCHIVE-SZ",
    state: "failed",
    path: "—",
    speed: "—",
    progress: "12% · 2.1 GB",
    time: "昨天 18:22",
    actions: ["重发", "归因"],
  },
  {
    name: "备份镜像_0918.img",
    sub: "s-5c9e… · 固定密钥",
    peer: "MacBook-Pro-M4",
    state: "abandoned",
    path: "—",
    speed: "—",
    progress: "63% · 64 GB",
    time: "09-18",
    actions: ["已放弃", "详情"],
    disabledFirst: true,
  },
  {
    name: "设计稿终版_0917.fig",
    sub: "s-2d4b… · 临时密钥",
    peer: "Lab-WS-01",
    state: "completed",
    path: "直连",
    speed: "88.1 Mbps",
    progress: "100% · 1.4 GB",
    time: "09-17",
    actions: ["详情"],
  },
];

export function SenderHistoryScreen() {
  const [selected, setSelected] = useState<number | null>(0);
  return (
    <section>
      <div className="af-page-title">传输历史</div>
      <div className="af-page-desc">
        本机发起过的全部投递会话，支持按时间 / 对端 / 状态过滤。重发与续传复用同一会话与已确认位图。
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
        <span className="af-tag">对端：全部</span>
        <span className="af-tag">状态：全部</span>
        <span
          style={{
            fontSize: "var(--fs-12)",
            color: "var(--color-text-secondary)",
            marginLeft: "auto",
          }}
        >
          共 23 个会话 · 选中 {selected !== null ? 1 : 0} 个
        </span>
      </div>

      <div className="af-card">
        <div className="af-card-b" style={{ padding: "0 20px 10px" }}>
          <div className="af-tbl-wrap">
            <table className="af-tbl">
              <thead>
                <tr>
                  <th>会话 / 文件</th>
                  <th>对端（接收端）</th>
                  <th>状态</th>
                  <th>路径</th>
                  <th>速率</th>
                  <th>进度 / 总量</th>
                  <th>时间</th>
                  <th style={{ width: "170px" }}>操作</th>
                </tr>
              </thead>
              <tbody>
                {SESSIONS.map((s, i) => (
                  <tr
                    key={s.sub}
                    style={selected === i ? { background: "var(--color-bg-muted)" } : undefined}
                    onClick={() => setSelected(i)}
                  >
                    <td>
                      <b>{s.name}</b>
                      <div
                        className="af-mono"
                        style={{
                          fontSize: "var(--fs-11)",
                          color: "var(--color-text-secondary)",
                          marginTop: "3px",
                        }}
                      >
                        {s.sub}
                      </div>
                    </td>
                    <td>{s.peer}</td>
                    <td>
                      <span className={`af-statechip ${s.stateHl ? "af-statechip-hl" : ""}`}>
                        {s.state}
                      </span>
                    </td>
                    <td>{s.path}</td>
                    <td className="af-num">{s.speed}</td>
                    <td className="af-num">{s.progress}</td>
                    <td className="af-num">{s.time}</td>
                    <td>
                      {s.actions[0] && (
                        <Button
                          size="sm"
                          variant={s.actions.length > 1 ? "default" : "ghost"}
                          disabled={s.disabledFirst}
                          onClick={(e) => e.stopPropagation()}
                        >
                          {s.actions[0]}
                        </Button>
                      )}
                      {s.actions[1] && (
                        <Button size="sm" variant="ghost" onClick={(e) => e.stopPropagation()}>
                          {s.actions[1]}
                        </Button>
                      )}
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
          <div className="af-annot">
            <b>失败归因示例</b>（s-4c8a）：直连失败（双方对称型 NAT）→ 中继 3 节点实测 0.8～1.4 Mbps
            &lt; 绝对下限 → 判不可用。重发前建议先「链路体检」。
          </div>
        </div>
      </div>

      <div className="af-card">
        <div className="af-card-h">
          <span className="af-card-t">会话详情 · s-8f31…</span>
          <span className="af-tag">选中时展开</span>
          <div className="af-card-h-right">
            <Button variant="ghost" size="sm">
              复制报告
            </Button>
          </div>
        </div>
        <div className="af-card-b">
          <div className="af-g2">
            <dl className="af-kv" style={{ gridTemplateColumns: "130px 1fr" }}>
              <dt>分片回执</dt>
              <dd className="af-mono" style={{ fontSize: "var(--fs-13)" }}>
                1,036 / 2,208 · 写穿透语义
              </dd>
              <dt>镜像缓存</dt>
              <dd className="af-mono" style={{ fontSize: "var(--fs-13)" }}>
                8.0 GB · 会话结束后自动清理
              </dd>
              <dt>建链耗时</dt>
              <dd className="af-mono" style={{ fontSize: "var(--fs-13)" }}>
                2.4 s（P95 &lt; 10 s）
              </dd>
              <dt>路径切换</dt>
              <dd className="af-mono" style={{ fontSize: "var(--fs-13)" }}>
                0 次
              </dd>
            </dl>
            <dl className="af-kv" style={{ gridTemplateColumns: "130px 1fr" }}>
              <dt>校验</dt>
              <dd className="af-mono" style={{ fontSize: "var(--fs-13)" }}>
                BLAKE3 + CRC32C
              </dd>
              <dt>重试次数</dt>
              <dd className="af-mono" style={{ fontSize: "var(--fs-13)" }}>
                2 次（指数退避）
              </dd>
              <dt>保活</dt>
              <dd className="af-mono" style={{ fontSize: "var(--fs-13)" }}>
                15 s 探测 / 30 s 判死
              </dd>
              <dt>事件流</dt>
              <dd style={{ fontSize: "var(--fs-13)" }}>
                14:02 发起 → 密钥校验通过 → 14:03 对端确认 → 直连建立（62.4 Mbps）→ 传输中…
              </dd>
            </dl>
          </div>
        </div>
      </div>
    </section>
  );
}
