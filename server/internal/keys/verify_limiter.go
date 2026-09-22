package keys

// Argon2id 并发信号量（U-M1-03 编排 R2 兑现；plan §5 常量表单一出处）：
// 64 MiB 内存参数 × 高并发键校验会内存放大（plan 风险登记：CI runner 7G OOM 半径），
// 以 buffered chan 信号量把全进程 Argon2 派生并发钉死在 MaxConcurrentVerify。
// 唯一接线点 = Hasher.derive（Hash/Verify 共用路径，plan Review Focus 5），先于 /pair 消费路径落地。

// MaxConcurrentVerify 为进程内 Argon2 派生并发上限（U-M1-02 风险登记终审强制触发器）。
var MaxConcurrentVerify = 4

// verifySem 容量在包初始化时绑定 MaxConcurrentVerify；测试占满/释放须配平，防污染同包其他用例。
var verifySem = make(chan struct{}, MaxConcurrentVerify)

// verifyHook 信号量生命周期探针：生产恒 nil（短路零开销）；测试注入以零 sleep 断言
// "before"（acquire 前）/ "after"（acquire 后、派生前）的到达顺序。
var verifyHook func(stage string)
