FROM rust:1.96.1-bookworm
RUN apt-get update && apt-get install -y --no-install-recommends xz-utils && rm -rf /var/lib/apt/lists/* \
 && curl -fsSL https://ziglang.org/download/0.16.0/zig-x86_64-linux-0.16.0.tar.xz | tar -xJ -C /opt \
 && ln -s /opt/zig-x86_64-linux-0.16.0/zig /usr/local/bin/zig \
 && rustup component add rustfmt clippy
ENV CARGO_HOME=/cargo CARGO_BUILD_JOBS=1
