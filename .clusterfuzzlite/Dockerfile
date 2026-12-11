# ClusterFuzzLite builds the fuzz targets in fuzz/ in this image.
FROM gcr.io/oss-fuzz-base/base-builder-rust:v1@sha256:44ed96e71c8e1123618695f19e2ff18801db978a919ef97fbd5fd9d21b880fa9
# The image's nightly is older than the CLI's newest dependencies need.
ENV RUSTUP_TOOLCHAIN=nightly-2026-09-23
RUN rustup toolchain install "$RUSTUP_TOOLCHAIN" --profile minimal
COPY . $SRC/cli
WORKDIR $SRC/cli
COPY .clusterfuzzlite/build.sh $SRC/
