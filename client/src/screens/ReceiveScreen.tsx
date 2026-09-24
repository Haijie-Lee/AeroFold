import Button from "../components/ui/Button";

/* 接收屏骨架：临时密钥卡 / 固定槽位表（字面 5 行）/ 白名单空态 / 暂停条，行为接线留 U-UI-03 */
export function ReceiveScreen() {
  return (
    <section>
      <h1 className="text-xl font-bold" style={{ fontFamily: "var(--font-display)" }}>
        接收
      </h1>

      <div className="af-card mt-6">
        <div className="flex items-center gap-10">
          <div>
            <p className="af-muted">临时密钥</p>
            <p className="text-2xl font-bold" style={{ fontFamily: "var(--font-display)" }}>
              AF7K-••••
            </p>
          </div>
          <div>
            <p className="af-muted">剩余有效期</p>
            <p className="text-2xl font-bold">--:--</p>
          </div>
        </div>
        <div className="mt-4 flex items-center gap-6">
          <label className="flex items-center gap-2">
            <input type="checkbox" defaultChecked />
            自动刷新（默认开启）
          </label>
          <Button>手动刷新</Button>
        </div>
      </div>

      <div className="af-card mt-6">
        <h2 className="font-bold">固定密钥槽位</h2>
        {/* 字面 5 行 JSX：T4-A4 对源码做字面断言，禁 .map 生成 */}
        <table className="mt-3 w-full max-w-xl text-left">
          <thead>
            <tr className="af-muted">
              <th className="py-2">槽位</th>
              <th className="py-2">启用</th>
              <th className="py-2">操作</th>
            </tr>
          </thead>
          <tbody>
            <tr className="border-t border-[var(--color-border)]">
              <td className="py-2">槽位 1</td>
              <td>
                <input type="checkbox" />
              </td>
              <td>
                <Button variant="ghost">更换</Button>
              </td>
            </tr>
            <tr className="border-t border-[var(--color-border)]">
              <td className="py-2">槽位 2</td>
              <td>
                <input type="checkbox" />
              </td>
              <td>
                <Button variant="ghost">更换</Button>
              </td>
            </tr>
            <tr className="border-t border-[var(--color-border)]">
              <td className="py-2">槽位 3</td>
              <td>
                <input type="checkbox" />
              </td>
              <td>
                <Button variant="ghost">更换</Button>
              </td>
            </tr>
            <tr className="border-t border-[var(--color-border)]">
              <td className="py-2">槽位 4</td>
              <td>
                <input type="checkbox" />
              </td>
              <td>
                <Button variant="ghost">更换</Button>
              </td>
            </tr>
            <tr className="border-t border-[var(--color-border)]">
              <td className="py-2">槽位 5</td>
              <td>
                <input type="checkbox" />
              </td>
              <td>
                <Button variant="ghost">更换</Button>
              </td>
            </tr>
          </tbody>
        </table>
        <p className="af-muted mt-2">未放入槽位的密钥进暂存区且不生效</p>
      </div>

      <div className="af-card mt-6">
        <h2 className="font-bold">发送端白名单</h2>
        <p className="af-muted mt-3">尚无登记设备</p>
        <Button className="mt-3">登记设备</Button>
      </div>

      <div className="af-panel mt-6 flex max-w-xl items-center justify-between">
        <p>暂停接收将立即使全部密钥失效</p>
        <Button variant="ghost">暂停接收</Button>
      </div>
    </section>
  );
}
