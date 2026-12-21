# Burnarr's microsite: one static page served by nginx.
# Build from the repo root: docker build -f site/Dockerfile -t burnarr-site .
# The shared files are copied from where they live, so there is one copy of each.
FROM nginx:alpine

RUN rm -rf /usr/share/nginx/html/*
COPY site/nginx.conf /etc/nginx/conf.d/default.conf

WORKDIR /usr/share/nginx/html

COPY site/index.html site/robots.txt ./
COPY docs/design/logo/burnarr-logo.svg favicon.svg
COPY site/site.css docs/design/tokens.css docs/design/components.css css/
COPY docs/screenshot.png docs/design/logo/burnarr-logo-1024.png docs/design/logo/burnarr-social-preview.png img/
COPY crates/burnarr-ui/assets/fonts/*.ttf crates/burnarr-ui/assets/fonts/*-OFL.txt fonts/

# Fonts are self-hosted: drop tokens.css's Google Fonts @import from this copy.
RUN sed -i '/^@import /d' css/tokens.css \
 && ! grep -q '@import' css/tokens.css
