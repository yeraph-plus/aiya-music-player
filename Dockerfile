# Web 版镜像（docs/65 W5 + docs/68 v2）：
# node 构建前端 → cargo 构建 server → slim 运行时。liquidsoap **不在本镜像**
# （v2 双容器：官方 savonet 镜像外置 + 配置卷 worker——体积账见 docs/68 §8）。
# 网络环境适配：npm/crates/apt 走国内镜像。
#
# beets 集成已随全量解耦退役（docs/80）：镜像不带 beets 套件包与 Essentia
# 提取器，不再有 beets-bundle 构建阶段与 AIYA_BEETS_BUNDLE 安装握手；
# docker/beets/ 载体目录随之删除。

# ---- 前端 ----
FROM node:24-slim AS ui
WORKDIR /app
RUN npm config set registry https://registry.npmmirror.com
COPY ui/package.json ui/package-lock.json ./ui/
RUN npm ci --prefix ui
COPY ui/ ui/
RUN npm --prefix ui run build

# ---- 服务端 ----
FROM rust:1-bookworm AS rust
WORKDIR /app
# crates 源走 rsproxy（sparse）；构建缓存挂 BuildKit cache（重建增量）
RUN mkdir -p /usr/local/cargo && printf '[source.crates-io]\nreplace-with = "rsproxy"\n\n[source.rsproxy]\nregistry = "sparse+https://rsproxy.cn/index/"\n\n[net]\ngit-fetch-with-cli = true\n' > /usr/local/cargo/config.toml
COPY Cargo.toml Cargo.lock ./
COPY crates ./crates
COPY src-tauri/Cargo.toml src-tauri/Cargo.toml
# workspace 成员清单解析要求 [lib]/[bin] 的路径文件存在（不编译该成员）
COPY src-tauri/src src-tauri/src
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    cargo build --release -p aiya-server

# ---- 运行时 ----
FROM debian:bookworm-slim AS runtime
# 只装 server 的运行依赖：ca-certificates（HTTPS 出站）与 curl（healthcheck）。
# beets 提取器的 Qt5/ffmpeg/chromaprint 运行库随集成退役摘除（此前为
# beets 插件的 PATH 兜底而装，集成解除后无消费方）。
# liquidsoap 不在本镜像（docs/68 v2 双容器：官方 savonet 镜像外置 +
# 配置卷 worker——apt 全家依赖 ~450MB 摘除，体积账见 docs/68 §8）。
RUN sed -i 's|deb.debian.org|mirrors.aliyun.com|g' \
      /etc/apt/sources.list.d/debian.sources /etc/apt/sources.list 2>/dev/null || true \
 && apt-get update \
 && apt-get install -y --no-install-recommends ca-certificates curl \
 && rm -rf /var/lib/apt/lists/*
COPY --from=rust /app/target/release/aiya-server /app/aiya-server
COPY --from=ui /app/ui/dist /app/ui
ENV AIYA_BIND=0.0.0.0 \
    AIYA_PORT=8787 \
    AIYA_DATA_ROOT=/data \
    AIYA_STATIC_DIR=/app/ui
VOLUME ["/data", "/music"]
EXPOSE 8787
# start-period 放宽：首启种子扫描在 bind 之前同步跑（大曲库首启监听晚于容器起）
HEALTHCHECK --interval=30s --timeout=5s --start-period=60s \
  CMD curl -fsS "http://127.0.0.1:${AIYA_PORT}/" >/dev/null || exit 1
ENTRYPOINT ["/app/aiya-server"]
