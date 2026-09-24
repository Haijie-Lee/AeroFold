import StatusDot from "../components/ui/StatusDot";
import Button from "../components/ui/Button";

/* 发送屏骨架：静态陈列，行为接线留 U-UI-03；禁用按钮必须带可见原因（handoff §3 诚实文案） */
export function SendScreen() {
  return (
    <section>
      <h1 className="text-xl font-bold" style={{ fontFamily: "var(--font-display)" }}>
        发送文件
      </h1>

      <div className="af-card mt-6 flex flex-col items-center justify-center border-2 border-dashed border-[var(--color-border)] py-16">
        <p className="font-semibold">拖拽文件到此处，或点击选择</p>
        <p className="af-muted mt-2">单次最多 9 个文件</p>
      </div>

      <div className="mt-6 max-w-xl">
        <label htmlFor="send-key-input" className="block font-semibold">
          接收密钥 / 分享链接
        </label>
        <input
          id="send-key-input"
          placeholder="粘贴 AF- 开头密钥或链接"
          className="mt-2 w-full rounded border border-[var(--color-border)] bg-[var(--color-bg-surface)] px-3 py-2"
        />
      </div>

      <div className="af-card mt-6 flex items-center gap-3">
        <StatusDot state="offline" />
        <div>
          <p className="font-semibold">对端离线</p>
          {/* aria-describedby 目标：解释发送为何禁用，缺它即违反 handoff §3 */}
          <p id="send-offline-reason" className="af-muted">
            上线后即可发送；已开启上线提醒
          </p>
        </div>
      </div>

      <Button disabled className="mt-6" aria-describedby="send-offline-reason">
        发送
      </Button>
    </section>
  );
}
