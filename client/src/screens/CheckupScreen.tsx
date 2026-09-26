import StatusDot from "../components/ui/StatusDot";

/* 链路体检屏：hifi.html #sub-checkup 满配展示态 1:1 重建（纯静态；FR chips 为裁定排除项不渲染） */
export function CheckupScreen() {
  return (
    <section>
      <div className="af-page-title">链路体检</div>
      <div className="af-page-desc">
        传输之前，一个按钮回答四个问题：这条链路通不通、能跑多快、卡在哪一环、大概要多久。
      </div>

      <div className="af-card">
        <div className="af-card-h">
          <span className="af-card-t">体检档位与流量成本</span>
          <div className="af-card-h-right">
            <span className="af-badge af-badge-solid">快速档（默认）</span>
            <span className="af-badge">深度档 · 双向 30 s</span>
          </div>
        </div>
        <div
          className="af-card-b"
          style={{
            display: "flex",
            gap: "28px",
            flexWrap: "wrap",
            fontFamily: "var(--font-mono)",
            fontSize: "var(--fs-12)",
            color: "var(--color-text-secondary)",
            lineHeight: 2,
          }}
        >
          <span>快速档：Layer A+B + 单向 10 s 轻量探针；待传 ≤ 50 MB 默认快速档</span>
          <span>深度档：+ 双向 30 s 全速探针（跨越运营商 30 s 压速窗口）</span>
          <span>
            预计消耗 <b style={{ color: "var(--color-text-primary)" }}>↑ 380 MB / ↓ 42 MB</b>
            （中继探针 12 MB 单列计量）
          </span>
        </div>
      </div>

      <div className="af-steps">
        <div className="af-step af-step-done">
          <div className="sn">LAYER A · 0.8 s</div>
          <div className="st">本机网络画像</div>
          <div className="sd">无需对端 · 零流量</div>
        </div>
        <div className="af-step af-step-done">
          <div className="sn">LAYER B · 6.2 s</div>
          <div className="st">候选路径连通性</div>
          <div className="sd">小包探测 &lt; 1 MB</div>
        </div>
        <div className="af-step af-step-cur">
          <div className="sn">LAYER C · 30 s</div>
          <div className="st">双向带宽实测</div>
          <div className="sd">分桶采样 + 中继对照</div>
        </div>
      </div>

      <div className="af-g13">
        <div>
          <div className="af-card">
            <div className="af-card-h">
              <span className="af-card-t">体检报告 · 可用路径表</span>
              <span className="af-card-d">逐条实测裁决，不以「有地址」当作「可用」</span>
            </div>
            <div className="af-card-b" style={{ padding: "0 20px 10px" }}>
              <div className="af-tbl-wrap">
                <table className="af-tbl">
                  <thead>
                    <tr>
                      <th>路径</th>
                      <th>可达</th>
                      <th>RTT</th>
                      <th>实测吞吐</th>
                      <th>经服务端</th>
                      <th>结论</th>
                    </tr>
                  </thead>
                  <tbody>
                    <tr>
                      <td>局域网直连</td>
                      <td>
                        <span className="inline-flex items-center gap-2">
                          <StatusDot state="offline" />
                          不可达
                        </span>
                      </td>
                      <td>—</td>
                      <td>—</td>
                      <td>否</td>
                      <td style={{ fontFamily: "var(--font-mono)", fontSize: "var(--fs-12)" }}>
                        不在同一网段
                      </td>
                    </tr>
                    <tr style={{ background: "var(--color-bg-muted)" }}>
                      <td>
                        <b>IPv4 UDP 打洞</b> <span className="af-tag">推荐</span>
                      </td>
                      <td>
                        <span className="inline-flex items-center gap-2">
                          <StatusDot state="online" />可
                        </span>
                      </td>
                      <td className="af-num">38 ms</td>
                      <td className="af-num">
                        <b>62.4 Mbps</b>
                      </td>
                      <td>
                        <b>否</b>
                      </td>
                      <td>
                        <b>推荐路径</b>
                      </td>
                    </tr>
                    <tr>
                      <td>IPv6 直连（机会性）</td>
                      <td>
                        <span className="inline-flex items-center gap-2">
                          <StatusDot state="offline" />
                          不可达
                        </span>
                      </td>
                      <td>—</td>
                      <td>—</td>
                      <td>否</td>
                      <td style={{ fontFamily: "var(--font-mono)", fontSize: "var(--fs-12)" }}>
                        入站被光猫防火墙拦截，静默跳过
                      </td>
                    </tr>
                    <tr>
                      <td>中继 · 华东节点</td>
                      <td>
                        <span className="inline-flex items-center gap-2">
                          <StatusDot state="online" />可
                        </span>
                      </td>
                      <td className="af-num">65 ms</td>
                      <td className="af-num">28.7 Mbps</td>
                      <td>是</td>
                      <td style={{ fontFamily: "var(--font-mono)", fontSize: "var(--fs-12)" }}>
                        对照基线 / 兜底
                      </td>
                    </tr>
                  </tbody>
                </table>
              </div>
            </div>
          </div>

          <div className="af-card">
            <div className="af-card-h">
              <span className="af-card-t">吞吐衰减曲线（IPv4 打洞路径）</span>
              <span className="af-card-d">分桶 0–5 / 5–15 / 15–30 s</span>
            </div>
            <div className="af-card-b">
              <svg
                width="100%"
                height="170"
                viewBox="0 0 640 170"
                role="img"
                aria-label="吞吐衰减柱状图：0-5秒58.2Mbps，5-15秒41.0Mbps，15-30秒29.3Mbps，均高于5Mbps保底线"
              >
                <line
                  x1="44"
                  y1="10"
                  x2="44"
                  y2="130"
                  style={{ stroke: "var(--color-text-secondary)" }}
                />
                <line
                  x1="44"
                  y1="130"
                  x2="620"
                  y2="130"
                  style={{ stroke: "var(--color-text-secondary)" }}
                />
                <text
                  x="10"
                  y="18"
                  fontSize="10"
                  style={{ fill: "var(--color-text-secondary)" }}
                  fontFamily="monospace"
                >
                  60M
                </text>
                <text
                  x="24"
                  y="123"
                  fontSize="10"
                  style={{ fill: "var(--color-text-secondary)" }}
                  fontFamily="monospace"
                >
                  0
                </text>
                <rect
                  x="80"
                  y="5"
                  width="110"
                  height="125"
                  style={{ fill: "none", stroke: "var(--color-action-primary-hover)" }}
                  strokeWidth="1.5"
                />
                <rect
                  x="86"
                  y="11"
                  width="98"
                  height="113"
                  style={{ fill: "var(--color-action-primary)" }}
                />
                <rect
                  x="250"
                  y="41"
                  width="110"
                  height="83"
                  style={{ fill: "none", stroke: "var(--color-action-primary-hover)" }}
                  strokeWidth="1.5"
                />
                <rect
                  x="256"
                  y="47"
                  width="98"
                  height="71"
                  style={{ fill: "var(--color-action-primary)" }}
                />
                <rect
                  x="420"
                  y="65"
                  width="110"
                  height="59"
                  style={{ fill: "none", stroke: "var(--color-action-primary-hover)" }}
                  strokeWidth="1.5"
                />
                <rect
                  x="426"
                  y="71"
                  width="98"
                  height="47"
                  style={{ fill: "var(--color-action-primary)" }}
                />
                <text
                  x="135"
                  y="100"
                  fontSize="14"
                  style={{ fill: "var(--color-text-inverse)" }}
                  textAnchor="middle"
                  fontFamily="monospace"
                  fontWeight="bold"
                >
                  58.2
                </text>
                <text
                  x="305"
                  y="100"
                  fontSize="14"
                  style={{ fill: "var(--color-text-inverse)" }}
                  textAnchor="middle"
                  fontFamily="monospace"
                  fontWeight="bold"
                >
                  41.0
                </text>
                <text
                  x="475"
                  y="100"
                  fontSize="14"
                  style={{ fill: "var(--color-text-inverse)" }}
                  textAnchor="middle"
                  fontFamily="monospace"
                  fontWeight="bold"
                >
                  29.3
                </text>
                <text
                  x="135"
                  y="146"
                  fontSize="10"
                  style={{ fill: "var(--color-text-secondary)" }}
                  textAnchor="middle"
                  fontFamily="monospace"
                >
                  0–5 s
                </text>
                <text
                  x="305"
                  y="146"
                  fontSize="10"
                  style={{ fill: "var(--color-text-secondary)" }}
                  textAnchor="middle"
                  fontFamily="monospace"
                >
                  5–15 s
                </text>
                <text
                  x="475"
                  y="146"
                  fontSize="10"
                  style={{ fill: "var(--color-text-secondary)" }}
                  textAnchor="middle"
                  fontFamily="monospace"
                >
                  15–30 s
                </text>
                <line
                  x1="44"
                  y1="119"
                  x2="620"
                  y2="119"
                  style={{ stroke: "var(--color-state-danger)" }}
                  strokeDasharray="6 5"
                />
                <text
                  x="616"
                  y="112"
                  fontSize="9"
                  style={{ fill: "var(--color-state-danger)" }}
                  textAnchor="end"
                  fontFamily="monospace"
                >
                  保底速率 5 Mbps
                </text>
              </svg>
              <div className="af-annot">
                深度档 30 s 下限用于跨越运营商「30 秒压速窗口」；短探针会得到乐观假象。
                <b>如实呈现，不美化</b>。
              </div>
            </div>
          </div>
        </div>

        <aside>
          <div className="af-card" style={{ margin: 0 }}>
            <div className="af-card-h">
              <span className="af-card-t">四项结论</span>
            </div>
            <div className="af-card-b">
              <div className="af-statlist-row">
                <span>① 链路通不通</span>
                <b>通（IPv4 打洞）</b>
              </div>
              <div className="af-statlist-row">
                <span>② 能跑多快</span>
                <b className="af-mono">62.4 Mbps</b>
              </div>
              <div className="af-statlist-row">
                <span>③ 卡在哪一环</span>
                <b>发送端上行受限</b>
              </div>
              <div className="af-statlist-row">
                <span>④ 大概要多久</span>
                <b>17.1 GB ≈ 37 分钟</b>
              </div>
              <div className="af-annot">
                <b>瓶颈归属</b>：当前受发送端上行带宽限制（家宽上行典型 20–50 Mbps）。
              </div>
            </div>
          </div>
          <div className="af-card">
            <div className="af-card-h">
              <span className="af-card-t">本机画像摘要</span>
            </div>
            <div className="af-card-b">
              <dl className="af-kv" style={{ gridTemplateColumns: "96px 1fr" }}>
                <dt>NAT 类型</dt>
                <dd className="af-mono" style={{ fontSize: "var(--fs-13)" }}>
                  端口受限锥形（NAT3）
                </dd>
                <dt>多层 NAT</dt>
                <dd className="af-mono" style={{ fontSize: "var(--fs-13)" }}>
                  是 · 光猫 NAT3 + 路由器 NAT1
                </dd>
                <dt>UDP 出站</dt>
                <dd className="af-mono" style={{ fontSize: "var(--fs-13)" }}>
                  正常
                </dd>
                <dt>IPv6 入站</dt>
                <dd className="af-mono" style={{ fontSize: "var(--fs-13)" }}>
                  不可达（机会性跳过）
                </dd>
              </dl>
            </div>
          </div>
          <div className="af-card">
            <div className="af-card-h">
              <span className="af-card-t">诚实声明</span>
            </div>
            <div
              className="af-card-b"
              style={{
                fontSize: "var(--fs-12)",
                color: "var(--color-text-secondary)",
                lineHeight: 1.9,
              }}
            >
              体检是<b style={{ color: "var(--color-text-primary)" }}>先验而非保证</b>；缓存 30
              分钟（网络切换 / IP 变更 / 唤醒后失效）。传输中每 5 s 持续测速，低于预测 60%
              自动重择优。
            </div>
          </div>
        </aside>
      </div>
    </section>
  );
}
