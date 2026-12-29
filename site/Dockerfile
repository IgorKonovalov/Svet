FROM node:22-bookworm-slim
WORKDIR /app
COPY site/package.json site/yarn.lock ./site/
RUN yarn --cwd site install --frozen-lockfile
COPY Cargo.toml ./
COPY crates ./crates
COPY docs/consumer-guide.md ./docs/consumer-guide.md
COPY docs/nfr.md ./docs/nfr.md
COPY docs/images ./docs/images
COPY scripts/check-publish-hygiene.mjs scripts/sync-site.mjs ./scripts/
COPY site ./site
RUN node scripts/sync-site.mjs && yarn --cwd site build
