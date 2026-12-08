FROM rust:1.99.1-bookworm AS build
WORKDIR /src
COPY . .
# Cache mounts keep the registry and target directory across builds. The
# binary is copied out because a cache mount is not part of the image.
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/src/target \
    cargo build --release --locked -p open-badges-reissuer-server \
    && cp target/release/reissuer /reissuer

FROM debian:bookworm-slim
# rustls reads the system trust store for status list and did:web requests.
RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates \
    && rm -rf /var/lib/apt/lists/* \
    && mkdir /data && chown 65532:65532 /data
COPY --from=build /reissuer /usr/local/bin/reissuer
USER 65532:65532
# The issuer key. Keep the volume, or the issuer DID changes.
VOLUME /data
ENV KEY_FILE=/data/issuer-key.json
EXPOSE 3000
ENTRYPOINT ["reissuer"]
