# U-R-01 复盘：双引擎互喂=契约真源的最强对账 / 写穿透落盘序不变量

> 来源：U-R-01 recv-engine 单元（2026-09-26）。两条均有实证出处
> （分支 2026-09-26-u-r-01-recv-engine 各 commit 与
> docs/plans/2026-09-26-u-r-01-recv-engine-plan.md C-4/C-5/C-9/GC-B 可复核）。

## 何时需要

- 为成对引擎（send/recv、client/server、producer/consumer）设计验收测试面时；
- 收编对端实现、评估「stub 对端 vs 真实现互喂」取舍时；
- 设计文件+DB 双介质写穿透协议（ACK 前置落盘序）时；
- 评审「synchronous=FULL 只是调优项」「失步不会发生」类断言前；
- .part+位图崩溃恢复语义推理（谁缺谁有、重传为何安全）时。

## 一、双引擎互喂测试=契约真源的最强对账形态

aerofold-send 与 aerofold-recv 是两 crate **独立实现**，对账链三层同源：
①同一冻结契约页（docs/architecture/wire-contract-transfer.md，U-C-02
冻结真源）两侧各按字面实现；②wire/vectors/transfer-*.json 五件 29 向量
三吃——wire 定形、send 侧断言、recv 侧双吃直吃同一字节快照（T3 commit
38300ce，tests/vectors.rs 367 行镜像 wire crate 模式，plan §GC-B）；
③dev-dep 引真 send 喂真 recv 八场景（T5 commit 27a6516，
tests/recv_loop.rs 916 行：happy 11 分片/断点续传只补缺/VERIFY 失败环/
crc 错拒+重传/重复分片幂等/.part 崩溃窗口/向量五件/越界拒收——plan C-9）。

- 机理：契约页是文档、向量是字节快照、互喂是活体互证——两实现各自独立
  解读真源后，漂移在**测试期即死**（编译期 dev-dep 引用+运行期帧级断言），
  到不了真网期；单侧 mock 对端只能证「我对我的理解负责」，证不了
  「双方对同一份真源负责」。
- 纪律：**凡成对引擎，验收测试最低形态=双实现+同源向量+互喂**——冻结
  契约页时同步冻结向量件（外置 JSON 而非硬编码），收编对端时直接 dev-dep
  喂真实现，不另写 stub 对端（stub 只会复制自己的理解，恰好掩盖漂移）。

## 二、写穿透语义的落盘序不变量：把「失步不可能」改造成「失步方向安全」

C-4/C-5 钉死三步序 `.part write+flush → SQLite insert+commit → ACK`
（partfile.rs:4-5、store.rs:7-8，T2 commit 0a6af5e / T4 commit b135630）。
关键钉法有二：①`synchronous=FULL` 是写穿透语义的一部分而非调优项——
WAL 下 FULL 保证 commit 返回时位图已物理落盘，且每次重开必再钉
（store.rs:435-437 有测试）；②commit 点用显式事务钉成代码可寻址锚
（store.rs:146-148「写穿透记账」），ACK 只在 commit 返回后发。

推论即不变量：位图与 .part 的失步**不可能双向**——commit 先于 ACK、
flush 先于 commit，故任一时刻崩溃只剩一种失步方向：**位图缺而 .part 有
→ 重载后重传覆盖，幂等无害**（同 offset 同字节）；反向（位图有而 .part
缺=finalize 出脏数据）被物理序排除。T5 场景⑥实测：写 .part 后不 commit
即崩溃重载→重传覆盖安全（recv_loop.rs:701），场景⑤同帧双发重 ACK 不重写。

- 纪律：**多介质落盘协议的关键不是证明「永不失步」，而是钉死「失步方向
  单一且安全侧」**——物理序（谁先 flush/commit）落成可寻址的显式事务点，
  崩溃窗口就只剩安全侧失步，重传/幂等覆盖即愈；任何把 commit 挪到 flush
  前、或把 synchronous 降级的「调优」都在翻转失步方向，属语义变更而非优化。
