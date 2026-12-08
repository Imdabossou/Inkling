# Inkling container image: one static Rust binary with the browser files
# built in. distroless/static: no shell, no package manager, no libc.

FROM rust:1-alpine AS build
RUN apk add --no-cache musl-dev
WORKDIR /src
# Dependencies first, so source edits don't rebuild them.
COPY Cargo.toml Cargo.lock ./
RUN mkdir src && echo "fn main() {}" > src/main.rs \
    && CARGO_BUILD_JOBS=2 cargo build --release --locked \
    && rm -rf src
COPY src ./src
COPY web ./web
COPY words ./words
RUN touch src/main.rs && CARGO_BUILD_JOBS=2 cargo build --release --locked

FROM gcr.io/distroless/static-debian12:nonroot
COPY --from=build /src/target/release/inkling /inkling
ENV INKLING_BIND=0.0.0.0:8080
USER nonroot
EXPOSE 8080
HEALTHCHECK --interval=30s --timeout=5s --start-period=5s --retries=3 \
    CMD ["/inkling", "healthcheck"]
ENTRYPOINT ["/inkling"]
