FROM rust:1.96.1-bookworm
RUN apt-get update && apt-get install -y --no-install-recommends xz-utils && rm -rf /var/lib/apt/lists/* \
 && curl -fsSL https://ziglang.org/download/0.16.0/zig-x86_64-linux-0.16.0.tar.xz | tar -xJ -C /opt \
 && ln -s /opt/zig-x86_64-linux-0.16.0/zig /usr/local/bin/zig \
 && rustup component add rustfmt clippy \
 && curl -fsSLo /tmp/nextest.tgz https://github.com/nextest-rs/nextest/releases/download/cargo-nextest-0.9.151/cargo-nextest-0.9.151-x86_64-unknown-linux-gnu.tar.gz \
 && echo '1d4ce302b820c41f4b89c5fb9bce45f0f0c94882c1cf08fc360caf08be6e7df4  /tmp/nextest.tgz' | sha256sum -c - \
 && tar -xzf /tmp/nextest.tgz -C /usr/local/bin && rm /tmp/nextest.tgz
ENV CARGO_HOME=/cargo CARGO_BUILD_JOBS=1
