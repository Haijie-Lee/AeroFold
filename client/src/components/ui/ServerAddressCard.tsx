import { useEffect, useState } from "react";
import Button from "./Button";
import StatusDot from "./StatusDot";
import {
  getServerBaseInfo,
  isTauri,
  onPresenceStatus,
  presenceStart,
  presenceStatus,
  setServerBase,
  toCmdError,
  type ServerBaseInfo,
} from "../../lib/api/invoke";
import { maskSids } from "../../lib/format";
import { codeText } from "../../lib/copy";

/* 服务器连接卡（AN-10 T2）：地址可编辑单件——发送/接收双设置页同消费（同 app 单
   身份单服务端，双入口同权同链）。初值预填生效基址（get_server_base_info 单源，
   override>env>内置常量）；「保存」= set_server_base 落 override + presence_start
   以新址重起（异 server 不复用）+ reload 全量重建 WS/REST 面（connectWS 无热换址
   缝——最小诚实重建）；「恢复默认」= 空串删 override。来源标注 = 后端 source 字段
   照抄（禁前端按「等于内置常量」重推——env 形态会被误标）。 */
const SOURCE_LABEL: Record<string, string> = {
  override: "自定义",
  env: "环境变量",
  default: "内置默认",
};

export function ServerAddressCard() {
  const tauri = isTauri();
  const [draft, setDraft] = useState("");
  const [info, setInfo] = useState<ServerBaseInfo | null>(null);
  const [online, setOnline] = useState<boolean | null>(null);
  const [busy, setBusy] = useState(false);
  // 就地错误短行（前端预检与后端校验共用一槽；G4：只显 code+脱敏 message）
  const [err, setErr] = useState<string | null>(null);

  useEffect(() => {
    if (!tauri) return;
    void getServerBaseInfo()
      .then((i) => {
        setInfo(i);
        setDraft(i.base);
      })
      .catch(() => {});
    // null 三分支：presence 未回包=pending 半填充（勿与「未连接」失败态混淆）
    void presenceStatus().then((p) => setOnline(p.online));
    const sub = onPresenceStatus((p) => setOnline(p.online));
    return () => {
      void sub.then((u) => u());
    };
  }, [tauri]);

  /* 保存/恢复共用执行臂：写 override → presence 新址重起 → reload（成功路径不落
     本地态——reload 全量重建，组件态清零是预期）；失败就地报错解锁重试。 */
  const apply = (next: string) => {
    setBusy(true);
    setErr(null);
    void setServerBase(next)
      .then((i) => presenceStart(i.base))
      .then(() => {
        location.reload();
      })
      .catch((e) => {
        const ce = toCmdError(e);
        setErr(`${codeText(ce.code)}：${maskSids(ce.message)}`);
        setBusy(false);
      });
  };

  /* 前端预检臂（后端 normalize_server_base 同闸双面一致）：非 http(s) 或带路径
     就地报错禁 invoke——非法输入禁写盘由 Rust 侧强制，此处只省一次注定失败的桥。 */
  const onSave = () => {
    if (busy) return;
    const trimmed = draft.trim();
    let valid = false;
    try {
      const u = new URL(trimmed);
      valid =
        (u.protocol === "http:" || u.protocol === "https:") &&
        u.hostname !== "" &&
        u.pathname === "/" &&
        u.search === "" &&
        u.hash === "";
    } catch {
      valid = false;
    }
    if (!valid) {
      setErr(`${codeText("INVALID_SERVER_URL")}`);
      return;
    }
    apply(trimmed);
  };

  const onReset = () => {
    if (busy) return;
    // 空串 = 删 override 恢复默认（双态同命令，Rust 侧幂等）
    apply("");
  };

  return (
    <div className="af-card" style={{ marginBottom: 0 }}>
      <div className="af-card-h">
        <span className="af-card-t">服务器连接</span>
      </div>
      <div className="af-card-b">
        <dl className="af-kv">
          <dt>服务端地址</dt>
          <dd>
            <div
              style={{
                display: "flex",
                gap: "var(--space-10)",
                alignItems: "center",
                flexWrap: "wrap",
              }}
            >
              <input
                className="af-input"
                aria-label="服务端地址"
                placeholder="https://server.example.com"
                value={draft}
                disabled={!tauri || busy}
                onChange={(e) => {
                  setDraft(e.target.value);
                  setErr(null);
                }}
                style={{
                  flex: "1",
                  minWidth: "240px",
                  fontFamily: "var(--font-mono)",
                  fontSize: "var(--fs-13)",
                }}
              />
              {/* 无变更禁按（draft 与生效值同 = 无事可保存）；恢复默认仅自定义态有意义 */}
              <Button
                size="sm"
                variant="default"
                disabled={!tauri || busy || draft.trim() === (info?.base ?? "")}
                onClick={onSave}
              >
                保存
              </Button>
              <Button
                size="sm"
                variant="ghost"
                disabled={!tauri || busy || info?.source !== "override"}
                onClick={onReset}
              >
                恢复默认
              </Button>
            </div>
            {info !== null && (
              <span
                style={{
                  display: "block",
                  marginTop: "var(--space-6)",
                  fontSize: "var(--fs-11)",
                  color: "var(--color-text-secondary)",
                }}
              >
                来源：{SOURCE_LABEL[info.source] ?? info.source}
              </span>
            )}
            {err !== null && (
              <span
                style={{
                  display: "block",
                  marginTop: "var(--space-6)",
                  fontSize: "var(--fs-11)",
                  color: "var(--color-state-danger)",
                }}
                role="alert"
              >
                {err}
              </span>
            )}
          </dd>
          <dt>连通状态</dt>
          <dd className="inline-flex items-center gap-2">
            <StatusDot state={online === null ? "pending" : online ? "online" : "offline"} />
            {online === null ? "连接中" : online ? "已连接（心跳保活）" : "未连接"}
          </dd>
        </dl>
        <div className="af-annot" style={{ marginTop: "var(--space-14)" }}>
          保存后立即以新地址重连（presence 心跳与信令全量重建）；「恢复默认」清除自定义
          地址回内置默认。连接状态来自 presence 心跳。
        </div>
      </div>
    </div>
  );
}
