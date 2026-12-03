# Converter sidecar: built once here, copied to the path src/bridge.js checks
# in development (rust/bridge/target/release/markitdown-bridge).
FROM rust:1-bookworm AS bridge

WORKDIR /bridge
COPY rust/bridge/Cargo.toml rust/bridge/Cargo.lock ./
COPY rust/bridge/src src
RUN cargo build --release --locked

FROM node:22-bookworm-slim

RUN apt-get update && apt-get install -y --no-install-recommends \
    libgtk-3-0 libnss3 libasound2 libgbm1 libdrm2 libxss1 libxtst6 \
    libatspi2.0-0 libx11-xcb1 libxcomposite1 libxdamage1 libxfixes3 \
    libxrandr2 libxkbcommon0 libpango-1.0-0 libcairo2 libcups2 \
    libgl1 libegl1 fonts-liberation \
    && rm -rf /var/lib/apt/lists/*

WORKDIR /app

COPY package.json package-lock.json ./
RUN npm ci && node node_modules/electron/install.js

COPY --from=bridge /bridge/target/release/markitdown-bridge rust/bridge/target/release/markitdown-bridge
COPY src src

ENV ELECTRON_OZONE_PLATFORM_HINT=auto

USER node

CMD ["npm", "start", "--", "--no-sandbox"]
