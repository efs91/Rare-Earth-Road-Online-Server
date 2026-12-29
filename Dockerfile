# Les deux programmes sont construits ensemble, puis chacun a sa petite image.
FROM rust:1.98-slim-bookworm AS construction
WORKDIR /src
COPY . .
# Les caches évitent de tout reconstruire à chaque mise à jour.
RUN --mount=type=cache,target=/usr/local/cargo/registry --mount=type=cache,target=/src/target \
    cargo build --release --locked && mkdir /sortie && cp target/release/general target/release/jeu /sortie/

FROM debian:bookworm-slim AS socle
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates && rm -rf /var/lib/apt/lists/* \
    && useradd --system --uid 10001 rero
WORKDIR /app
USER rero
EXPOSE 9080

FROM socle AS general
COPY --from=construction /sortie/general /app/general
COPY regles /app/regles
ENTRYPOINT ["/app/general"]

FROM socle AS jeu
COPY --from=construction /sortie/jeu /app/jeu
COPY carte /app/carte
COPY regles /app/regles
ENTRYPOINT ["/app/jeu"]
