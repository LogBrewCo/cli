# The LogBrew CLI release binary on Debian slim, so CI jobs that need a shell can
# use the image too. Build it from the directory that
# scripts/linux-release-binaries.sh fills:
#   docker build --file docker/Dockerfile --build-arg VERSION=... target/linux-release
# The image has no CA bundle: the CLI uses its bundled Mozilla roots when the
# system has none, and the system store when SSL_CERT_FILE or SSL_CERT_DIR names one.
FROM debian:trixie-slim@sha256:faa19aad47c2bab02ff384beff2e98af8a452d6a089015a639b502e123d48979

ARG TARGETARCH
ARG VERSION
ARG REVISION
ARG CREATED

LABEL org.opencontainers.image.title="LogBrew CLI" \
      org.opencontainers.image.description="Error tracking, logs, and performance monitoring from your terminal, CI, and AI coding agents." \
      org.opencontainers.image.url="https://logbrew.co" \
      org.opencontainers.image.documentation="https://docs.logbrew.co/guides/cli" \
      org.opencontainers.image.source="https://github.com/LogBrewCo/cli" \
      org.opencontainers.image.vendor="LogBrew" \
      org.opencontainers.image.licenses="MIT" \
      org.opencontainers.image.version="${VERSION}" \
      org.opencontainers.image.revision="${REVISION}" \
      org.opencontainers.image.created="${CREATED}" \
      org.opencontainers.image.base.name="docker.io/library/debian:trixie-slim"

COPY ${TARGETARCH}/logbrew /usr/local/bin/logbrew
WORKDIR /work
ENTRYPOINT ["logbrew"]
CMD ["--help"]
