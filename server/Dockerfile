# AeroFold 服务端镜像（多阶段；Go 版本与 plan §5 三处一致：本机/Dockerfile/CI = 1.27）
FROM golang:1.27-alpine AS build
WORKDIR /src
# GOPROXY 经 build-arg 可覆盖（中国区构建用 goproxy.cn；默认值=Go 内建默认，CI 无感）
ARG GOPROXY=https://proxy.golang.org,direct
ENV GOPROXY=${GOPROXY}
# 交付版本戳：--build-arg VERSION=vX.Y.Z-<sha>（缺省 dev 与 git describe 落空时行为一致）
ARG VERSION=dev
COPY go.mod go.sum ./
RUN go mod download
COPY . .
RUN CGO_ENABLED=0 go build -trimpath -ldflags "-s -w -X main.version=${VERSION}" -o /bin/aerofold-server ./cmd/server

# 运行段：alpine 自带 busybox wget（容器 healthcheck 用），ca-certs 供后续 TLS 出站
FROM alpine:3.22
RUN apk add --no-cache ca-certificates tzdata
COPY --from=build /bin/aerofold-server /bin/aerofold-server
ENV SERVER_ADDR=:8080
EXPOSE 8080
USER nobody
ENTRYPOINT ["/bin/aerofold-server"]
