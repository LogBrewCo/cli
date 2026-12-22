# ClusterFuzzLite builds the fuzz targets in fuzz/ in this image.
FROM gcr.io/oss-fuzz-base/base-builder-rust:v1@sha256:541705229a909aa61d989856bd20f69229b593ab1d8cf298dddb02e1f7a8ba13
# The image's nightly is older than the CLI's newest dependencies need.
ENV RUSTUP_TOOLCHAIN=nightly-2026-09-23
RUN rustup toolchain install "$RUSTUP_TOOLCHAIN" --profile minimal
COPY . $SRC/cli
WORKDIR $SRC/cli
COPY .clusterfuzzlite/build.sh $SRC/
