import { useState } from "react";
import StatusDot from "../components/ui/StatusDot";
import Button from "../components/ui/Button";

/* 设置·接收端屏：hifi.html 接收端 #sub-settings 满配展示态 1:1 重建（纯静态；FR chips 为裁定排除项不渲染）
   开关为纯组件态演示交互（D-24 裁定）：Enter/Space 可翻转，关联静态文案联动挂起 M3+。 */
export function ReceiverSettingsScreen() {
  /* 开关布尔态=纯组件态演示交互（D-24 裁定 A）；初值对齐原硬编码类名，初渲染字节级不变 */
  const [switches, setSwitches] = useState({
    autoRefresh: true, // 临时密钥自动刷新
    autoResume: true, // 对端上线后自动续传
    freeConfirm: true, // 固定密钥免确认
    sysNotify: true, // 接收完成系统通知
    silentPrecheck: true, // 后台静默预检
  });
  // Enter/Space 翻转由各 span 内联 onKeyDown 调用；Space preventDefault 防页面滚动（D-24 细则①）
  const toggleSwitch = (key: keyof typeof switches) =>
    setSwitches((s) => ({ ...s, [key]: !s[key] }));

  return (
    <section>
      <div className="af-page-title">设置 · 接收端</div>
      <div className="af-page-desc">
        接收文件存放路径、密钥参数与接收行为。存放路径同时就是传输缓存位置——只设一处。
      </div>

      <div className="af-card">
        <div className="af-card-h">
          <span className="af-card-t">接收文件存放路径</span>
          <span className="af-tag">同时为传输缓存位置 · 只需一个路径</span>
          <div className="af-card-h-right">
            <Button size="sm">恢复默认</Button>
          </div>
        </div>
        <div className="af-card-b">
          <div
            style={{
              display: "flex",
              gap: "10px",
              alignItems: "center",
              marginBottom: "18px",
              flexWrap: "wrap",
            }}
          >
            <input
              className="af-input"
              style={{ flex: "1", minWidth: "280px", fontSize: "var(--fs-12)" }}
              value="/Users/leo/Downloads/AeroFold"
              readOnly
            />
            <Button variant="default" size="sm">
              浏览…
            </Button>
          </div>
          <dl className="af-kv" style={{ gridTemplateColumns: "170px 1fr" }}>
            <dt>传输缓存（.part）</dt>
            <dd style={{ fontSize: "var(--fs-13)" }}>
              与最终文件<b>同目录</b>：接收中写 .part，校验后<b>原子改名</b>为最终文件
            </dd>
            <dt>位图 / 元数据</dt>
            <dd style={{ fontSize: "var(--fs-13)" }}>存于本地 SQLite，与路径无关，不受变更影响</dd>
            <dt>磁盘余量</dt>
            <dd className="af-mono" style={{ fontSize: "var(--fs-13)" }}>
              186 GB 可用
            </dd>
            <dt>空间预检</dt>
            <dd style={{ fontSize: "var(--fs-13)" }}>
              确认接收前校验剩余空间 ≥ 待收总量；不足则拒绝并提示更换路径
            </dd>
          </dl>
          <div className="af-annot" style={{ marginTop: "14px" }}>
            <b>修改路径的影响</b>：新会话用新路径；进行中会话继续写原路径；已有 .part
            与待续收会话保留在原路径；残留保留期默认 7 天。
          </div>
        </div>
      </div>

      <div className="af-g2" style={{ marginTop: "24px" }}>
        <div className="af-card" style={{ marginBottom: 0 }}>
          <div className="af-card-h">
            <span className="af-card-t">临时密钥参数</span>
          </div>
          <div className="af-card-b">
            <dl className="af-kv" style={{ gridTemplateColumns: "170px 1fr" }}>
              <dt>TTL</dt>
              <dd className="af-mono" style={{ fontSize: "var(--fs-13)" }}>
                600 s（可调 60–3600 s）
              </dd>
              <dt>自动刷新</dt>
              <dd>
                <span
                  className={switches.autoRefresh ? "af-switch af-switch-on" : "af-switch"}
                  style={{ marginRight: "10px" }}
                  role="switch"
                  aria-checked={switches.autoRefresh ? "true" : "false"}
                  tabIndex={0}
                  onKeyDown={(e) => {
                    if (e.key === "Enter" || e.key === " ") {
                      e.preventDefault();
                      toggleSwitch("autoRefresh");
                    }
                  }}
                >
                  <i></i>
                </span>
                开启 · 剩余 ≤ 120 s 自动轮换
              </dd>
              <dt>轮换提前量</dt>
              <dd className="af-mono" style={{ fontSize: "var(--fs-13)" }}>
                120 s
              </dd>
              <dt>旧密钥宽限期</dt>
              <dd className="af-mono" style={{ fontSize: "var(--fs-13)" }}>
                120 s（手动刷新时为 0）
              </dd>
              <dt>确认超时</dt>
              <dd className="af-mono" style={{ fontSize: "var(--fs-13)" }}>
                120 s（超时转「稍后处理」）
              </dd>
            </dl>
          </div>
        </div>

        <div className="af-card" style={{ marginBottom: 0 }}>
          <div className="af-card-h">
            <span className="af-card-t">接收行为</span>
          </div>
          <div className="af-card-b" style={{ padding: "0 20px 10px" }}>
            <div className="af-tbl-wrap">
              <table className="af-tbl">
                <thead>
                  <tr>
                    <th>选项</th>
                    <th>当前值</th>
                    <th style={{ width: "64px" }}>开关</th>
                  </tr>
                </thead>
                <tbody>
                  <tr>
                    <td>对端上线后自动续传</td>
                    <td className="af-num">自动（可改手动确认）</td>
                    <td>
                      <span
                        className={switches.autoResume ? "af-switch af-switch-on" : "af-switch"}
                        role="switch"
                        aria-checked={switches.autoResume ? "true" : "false"}
                        tabIndex={0}
                        onKeyDown={(e) => {
                          if (e.key === "Enter" || e.key === " ") {
                            e.preventDefault();
                            toggleSwitch("autoResume");
                          }
                        }}
                      >
                        <i></i>
                      </span>
                    </td>
                  </tr>
                  <tr>
                    <td>固定密钥免确认</td>
                    <td style={{ fontSize: "var(--fs-13)" }}>须叠加白名单（强制项，不可关闭）</td>
                    <td>
                      <span
                        className={switches.freeConfirm ? "af-switch af-switch-on" : "af-switch"}
                        role="switch"
                        aria-checked={switches.freeConfirm ? "true" : "false"}
                        tabIndex={0}
                        onKeyDown={(e) => {
                          if (e.key === "Enter" || e.key === " ") {
                            e.preventDefault();
                            toggleSwitch("freeConfirm");
                          }
                        }}
                      >
                        <i></i>
                      </span>
                    </td>
                  </tr>
                  <tr>
                    <td>接收完成系统通知</td>
                    <td style={{ fontSize: "var(--fs-13)" }}>含「打开所在目录」动作</td>
                    <td>
                      <span
                        className={switches.sysNotify ? "af-switch af-switch-on" : "af-switch"}
                        role="switch"
                        aria-checked={switches.sysNotify ? "true" : "false"}
                        tabIndex={0}
                        onKeyDown={(e) => {
                          if (e.key === "Enter" || e.key === " ") {
                            e.preventDefault();
                            toggleSwitch("sysNotify");
                          }
                        }}
                      >
                        <i></i>
                      </span>
                    </td>
                  </tr>
                  <tr>
                    <td>后台静默预检</td>
                    <td style={{ fontSize: "var(--fs-13)" }}>仅 Layer A+B，不产生大流量</td>
                    <td>
                      <span
                        className={switches.silentPrecheck ? "af-switch af-switch-on" : "af-switch"}
                        role="switch"
                        aria-checked={switches.silentPrecheck ? "true" : "false"}
                        tabIndex={0}
                        onKeyDown={(e) => {
                          if (e.key === "Enter" || e.key === " ") {
                            e.preventDefault();
                            toggleSwitch("silentPrecheck");
                          }
                        }}
                      >
                        <i></i>
                      </span>
                    </td>
                  </tr>
                </tbody>
              </table>
            </div>
          </div>
        </div>
      </div>

      <div className="af-card" style={{ marginTop: "24px" }}>
        <div className="af-card-h">
          <span className="af-card-t">服务器连接</span>
        </div>
        <div className="af-card-b">
          <dl className="af-kv" style={{ gridTemplateColumns: "170px 1fr" }}>
            <dt>服务端地址</dt>
            <dd className="af-mono" style={{ fontSize: "var(--fs-13)" }}>
              relay.example.cn : 443
            </dd>
            <dt>连通性探测</dt>
            <dd className="inline-flex items-center gap-2">
              <StatusDot state="online" />
              延迟 32 ms · 版本 v0.5.0
            </dd>
            <dt>心跳</dt>
            <dd className="af-mono" style={{ fontSize: "var(--fs-13)" }}>
              15 s · 连续 3 次丢失判离线
            </dd>
          </dl>
          <div style={{ display: "flex", gap: "10px", marginTop: "16px" }}>
            <Button variant="default" size="sm">
              测试连接
            </Button>
            <Button variant="default" size="sm">
              导入 / 导出配置
            </Button>
          </div>
        </div>
      </div>
    </section>
  );
}
