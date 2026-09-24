/* 设置屏骨架：静态三主题陈列（切换逻辑留 U-UI-03），行为接线留后续单元 */
export function SettingsScreen() {
  return (
    <section>
      <h1 className="text-xl font-bold" style={{ fontFamily: "var(--font-display)" }}>
        设置
      </h1>

      <fieldset className="af-card mt-6 max-w-xl">
        <legend className="px-2 font-bold">外观主题</legend>
        <div className="flex flex-col gap-2">
          <label className="flex items-center gap-2">
            <input type="radio" name="theme" defaultChecked />
            NHS Blue (light)
          </label>
          <label className="flex items-center gap-2">
            <input type="radio" name="theme" />
            Dark Clinical
          </label>
          <label className="flex items-center gap-2">
            <input type="radio" name="theme" />
            High Contrast
          </label>
        </div>
      </fieldset>

      <div className="af-card mt-6 max-w-xl">
        <h2 className="font-bold">镜像备份缓存</h2>
        <p className="af-muted mt-2">
          会话期间缓存已传分片的镜像副本；空间不足时暂停新会话并提示，不自动降级为无缓存续传
        </p>
        <p className="mt-2">
          路径：<span className="af-panel inline-block">client-mirror-cache/</span>
        </p>
      </div>

      <div className="af-card mt-6 max-w-xl">
        <label className="flex items-center gap-2 font-semibold">
          <input type="checkbox" defaultChecked />
          临时密钥自动刷新
        </label>
        <p className="af-muted mt-2">TTL 600s · 提前 120s 轮换 · 宽限 120s</p>
      </div>

      <div className="af-card mt-6 max-w-xl">
        <label htmlFor="settings-server" className="block font-semibold">
          服务器地址
        </label>
        <input
          id="settings-server"
          placeholder="wss://…"
          className="mt-2 w-full rounded border border-[var(--color-border)] bg-[var(--color-bg-surface)] px-3 py-2"
        />
      </div>
    </section>
  );
}
