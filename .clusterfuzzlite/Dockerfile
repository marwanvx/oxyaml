FROM gcr.io/oss-fuzz-base/base-builder-rust

RUN apt-get update \
    && apt-get install -y --no-install-recommends jq zip \
    && rm -rf /var/lib/apt/lists/*

WORKDIR $SRC/oxyaml
COPY rust-toolchain.toml ./
RUN env -u RUSTUP_TOOLCHAIN rustup toolchain install --no-self-update

COPY . ./
COPY .clusterfuzzlite/build.sh $SRC/build.sh
