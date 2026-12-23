# tandem-server: statisch gelinkte Binärdatei (musl) in einem leeren Image.
# Build-Kontext: das Verzeichnis server/  (docker build -f ../deploy/Dockerfile .)
#
# Die Admin-Oberfläche (Rust/WASM, Lumivy 0.4.0 von crates.io) wird in einer
# eigenen Stufe gebaut; der Server bettet danach admin-ui/dist/ fest ein.

# --- Admin-Oberfläche (WASM) ---
FROM rust:1-alpine AS admin-ui
# bash/awk für build.sh und tools/inline-snippets.sh; binaryen liefert wasm-opt.
RUN apk add --no-cache bash gawk binaryen \
    && rustup target add wasm32-unknown-unknown \
    && cargo install wasm-bindgen-cli --version 0.2.130 --locked
WORKDIR /src/admin-ui
COPY admin-ui/ ./
RUN ./build.sh

# --- Server (musl) ---
FROM rust:1-alpine AS build
RUN apk add --no-cache musl-dev
WORKDIR /src
COPY Cargo.toml Cargo.lock build.rs ./
# Abhängigkeiten zwischenspeichern. build.rs braucht admin-ui/dist/; der leere
# main.rs baut nur die Abhängigkeiten (mit Platzhalter, TANDEM_SKIP_ADMIN_UI=1).
RUN mkdir -p src && echo 'fn main(){}' > src/main.rs \
    && TANDEM_SKIP_ADMIN_UI=1 cargo build --release \
    && rm -rf target/release/.fingerprint/tandem-server-* \
              target/release/build/tandem-server-* \
              target/release/deps/tandem_server* \
              target/release/tandem-server
# Echte Quellen und gebaute Oberfläche; ohne entfernte Altartefakte baut Cargo
# das Binary samt build.rs (und OUT_DIR) neu.
COPY --from=admin-ui /src/admin-ui/dist ./admin-ui/dist
COPY src ./src
RUN cargo build --release && strip target/release/tandem-server && mkdir -p /data

FROM scratch
COPY --from=build /src/target/release/tandem-server /tandem-server
# Benanntes Volume übernimmt Eigentümer aus dem Image → schreibbar für den unprivilegierten Nutzer
COPY --from=build --chown=10001:10001 /data /data
ENV TANDEM_DATA=/data TANDEM_LISTEN=0.0.0.0:8080 RUST_LOG=tandem_server=info
VOLUME /data
EXPOSE 8080
USER 10001:10001
HEALTHCHECK --interval=30s --timeout=5s --start-period=5s CMD ["/tandem-server", "healthcheck"]
ENTRYPOINT ["/tandem-server"]
CMD ["serve"]
