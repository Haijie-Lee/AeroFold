/** 双历史屏共用展示格式化（UR-02 D8；不引第三方库）。 */

/** 字节数：1024 进制，B/KB/MB/GB/TB，≥1 单位保留 1 位小数并去尾 0。 */
export function formatBytes(n: number): string {
  if (!Number.isFinite(n) || n < 0) return "—";
  const units = ["B", "KB", "MB", "GB", "TB"];
  let v = n;
  let i = 0;
  while (v >= 1024 && i < units.length - 1) {
    v /= 1024;
    i++;
  }
  const s = i === 0 ? String(v) : v.toFixed(1).replace(/\.0$/, "");
  return `${s} ${units[i]}`;
}

/** RFC3339 → 本地 "MM-DD HH:mm"；解析失败返回原串。 */
export function formatTime(iso: string): string {
  const d = new Date(iso);
  if (Number.isNaN(d.getTime())) return iso;
  const p = (x: number) => String(x).padStart(2, "0");
  return `${p(d.getMonth() + 1)}-${p(d.getDate())} ${p(d.getHours())}:${p(d.getMinutes())}`;
}

/** 设备/会话 ID 短形：前 8 字符 + "…"；≤8 字符原样。 */
export function shortId(id: string): string {
  return id.length <= 8 ? id : `${id.slice(0, 8)}…`;
}
