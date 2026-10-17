/** 中文集中映射单源（UI-03）：PHASE_TEXT/CODE_TEXT 两表 + phaseText/codeText 两函数。
 *  未命中一律回退原串（?? 兜底）：新态/新码入库前显示不阻塞、不落空白。
 *  G4 纪律：本表只映射 code 不及 message——message 面必须过 maskSids（lib/format.ts）。 */

/** PHASE_TEXT：会话相位中文——11 相位 ∪ 服务端历史态（state.go:18-21 13 态，重合不重复）= 14 键。 */
export const PHASE_TEXT: Record<string, string> = {
  idle: "空闲",
  pending: "等待对方确认", // SessionCard.tsx:34 既有逐字
  connecting: "正在尝试直连…", // SessionCard.tsx:35 既有逐字
  relay_verifying: "正在测速…", // SessionCard.tsx:36 既有逐字
  awaiting_consent: "直连未达标，等待降级确认", // SessionCard.tsx:37 既有逐字
  transferring: "传输中",
  paused: "已暂停",
  completed: "已完成",
  rejected: "已拒绝",
  failed: "已失败",
  expired: "已过期",
  // 历史态并入三值（state.go:18-21；11 相位未覆盖）
  accepted: "已接受",
  verifying: "校验中",
  abandoned: "已废弃",
};

/** CODE_TEXT：错误码中文——commands/rest 10 + send_error 9 + recv_error 6 = 25 码
 *  （收发共享五码 Record 合键，去重后 20 键）+ 服务端信封透传 4 + 壳内本地态 3 +
 *  KI-063② coded 形态 2（send_engine.rs CmdError::coded 构造）= 实测 29 键
 *  （2026-10-17 终审 E1 复盘实数）；UNKNOWN 不入表（fallback 已盖）。 */
export const CODE_TEXT: Record<string, string> = {
  // commands/rest：commands.rs 字面量 6
  INTERNAL_ERROR: "内部错误", // commands.rs:44/241
  IDENTITY_CORRUPT: "设备身份损坏", // commands.rs:56
  IDENTITY_MISSING: "设备未注册", // commands.rs:250
  IDENTITY_MISMATCH: "设备身份不匹配", // commands.rs:726
  RECV_DIR_MISSING: "接收目录不存在", // commands.rs:1382
  RECV_DIR_NOT_DIR: "接收路径不是目录", // commands.rs:1389
  // commands/rest：fallback_code 4（commands.rs:235-243 实读）
  VALIDATION_FAILED: "参数校验失败", // commands.rs:237（400）
  DEVICE_AUTH_FAILED: "设备认证失败", // commands.rs:238（401）
  SESSION_NOT_FOUND: "会话不存在", // commands.rs:239（404）
  RATE_LIMITED: "请求过于频繁", // commands.rs:240（429）
  // send_error 9（send_engine.rs:150-165 变体名形态，RetriesExhausted@160/StateCorrupt@165）——收发共享五码行尾双锚
  Io: "文件读写失败", // send_engine.rs:152 + recv_answer.rs:123
  Protocol: "协议错误", // send_engine.rs:153 + recv_answer.rs:124
  Timeout: "操作超时", // send_engine.rs:154 + recv_answer.rs:125
  RetriesExhausted: "重试次数用尽", // send_engine.rs:155
  VerifyFailed: "校验失败", // send_engine.rs:156 + recv_answer.rs:126
  SourceLost: "源文件丢失", // send_engine.rs:157
  CacheLowSpace: "缓存空间不足", // send_engine.rs:158
  CacheIo: "缓存读写失败", // send_engine.rs:159
  StateCorrupt: "状态文件损坏", // send_engine.rs:160 + recv_answer.rs:128
  // recv_error 独有（recv_answer.rs:121-131）
  StoreError: "存储写入失败", // recv_answer.rs:127
  // 服务端信封透传码（rest.rs passthrough——契约码权威在服务端，用户可见面同 UI-10）
  KEY_SLOT_LIMIT_REACHED: "密钥槽位已满", // keys.go:79 409（固定密钥第 6 把）
  KEY_INVALID: "密钥无效或已过期", // keys.go:197 403（rotate 腿）
  KEY_ALREADY_USED: "密钥已被使用", // pair.go:396/sessions.go:244 409（GUI 验收 FI-4）
  SESSION_STATE_CONFLICT: "会话状态冲突", // relayoffer_handler.go:138 409（GUI 验收 FI-5 审查）
  // 壳内本地态码（PC-02 C6 checkup_cmd_error——非契约码，IDENTITY_MISSING 判例同位）
  CHECKUP_CANCELLED: "体检已取消", // checkup.rs Cancelled 臂（用户取消/令牌施放）
  CHECKUP_COOLDOWN: "体检冷却中，请稍后再试", // checkup.rs CooldownActive 臂（冷却门禁）
  // AN-10 T2：服务器地址校验（commands.rs normalize_server_base 本地态码）
  INVALID_SERVER_URL: "地址无效：须为 http(s)://主机[:端口]，不带路径",
  // KI-063②：发送面专用码（send_engine.rs CmdError::coded 构造——非变体名形态）
  RELAY_CONNECT_FAILED: "中继建连失败（网络受限），请稍后重试", // send_engine.rs:494
  SOURCE_LOST: "源已失效，请重新选件", // send_engine.rs:610（manifest_err_mapper）
  // C8 降级叙事 reason（T4 F：strict_direct.rs REASON_DIRECT_UNAVAILABLE_RELAY 镜像——
  // prefer 回退发生经 send/recv-event direct-fallback 帧落 lastReason，渲染走既有原因行）
  direct_unavailable_relay: "直连未达，已回中继", // strict_direct.rs 单源字面
};

/** phaseText：相位中文，未命中回退原串。 */
export function phaseText(s: string): string {
  return PHASE_TEXT[s] ?? s;
}

/** codeText：码中文，未命中回退原串。 */
export function codeText(c: string): string {
  return CODE_TEXT[c] ?? c;
}
