# Local replica of the GitHub Actions environment used by .github/workflows/ci.yml:
#   ubuntu-latest-equivalent (Debian bookworm) + stable Rust (clippy, rustfmt)
#   + Python 3.12 + maturin/mcp + cargo-audit + gitleaks.
#
# Build:  docker build -f ci/Dockerfile -t agentir-ci .
# Run:    docker run --rm -v "$PWD":/src -w /src agentir-ci bash ci/run-ci.sh all
FROM python:3.12-slim-bookworm

RUN apt-get update && apt-get install -y --no-install-recommends \
      build-essential curl ca-certificates git pkg-config \
 && rm -rf /var/lib/apt/lists/*

# Stable toolchain with the same components as dtolnay/rust-toolchain@stable.
RUN curl -sSf https://sh.rustup.rs \
      | sh -s -- -y --profile minimal --component clippy,rustfmt
ENV PATH="/root/.cargo/bin:${PATH}"

# rustsec/audit-check equivalent (advisory DB fetched at run time).
RUN cargo install cargo-audit --locked

# gitleaks/gitleaks-action equivalent; pick the right arch tarball.
ARG TARGETARCH
RUN case "$TARGETARCH" in \
      arm64) A=arm64 ;; \
      amd64) A=x64 ;; \
      *) echo "unsupported TARGETARCH: $TARGETARCH" >&2; exit 1 ;; \
    esac \
 && curl -sSfL "https://github.com/gitleaks/gitleaks/releases/download/v8.30.1/gitleaks_8.30.1_linux_${A}.tar.gz" \
      | tar -xz -C /usr/local/bin gitleaks

# MCP job deps (mirrors `pip install 'maturin>=1.5,<2' 'mcp>=1.8,<2'`).
RUN pip install --no-cache-dir 'maturin>=1.5,<2' 'mcp>=1.8,<2'

WORKDIR /src
