# The LogBrew CLI release binary on Debian slim, so CI jobs that need a shell can
# use the image too. Build it from the directory that
# scripts/linux-release-binaries.sh fills:
#   docker build --file docker/Dockerfile --build-arg VERSION=... target/linux-release
# The image has no CA bundle: the CLI uses its bundled Mozilla roots when the
# system has none, and the system store when SSL_CERT_FILE or SSL_CERT_DIR names one.
FROM debian:trixie-slim@sha256:8aa5a7bf5a1955bddbe7d74fcdd0b91ab30e74362a8b73af672b0481b35b44a0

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
