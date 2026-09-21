package store

import "embed"

// 迁移 SQL 编译期嵌入二进制（SRS §7.1 单机容器部署：容器内无需挂载迁移目录）。
//
// 本仓迁移 forward-only：全新空库初始化，无既有数据需要回退，故只写
// `-- +goose Up`、不提供 DOWN 脚本（显式决定，非遗漏）；回滚方案 = 整个分支丢弃。
//
//go:embed migrations/*.sql
var migrationsFS embed.FS
