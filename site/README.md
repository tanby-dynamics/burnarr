# Burnarr's microsite

One static page at <https://burnarr.tanbydynamics.co>: what Burnarr does, a screenshot, and links to the latest release and the GitHub repo. Hand-written HTML and CSS, no JavaScript, served by an nginx container on the homelab and reached through a Cloudflare tunnel.

| File | What it is |
|---|---|
| `index.html` | The page. |
| `site.css` | The page's own styles and its `@font-face` rules. Every value is a token from `docs/design/tokens.css`, apart from geometry. |
| `robots.txt` | Allows everything. |
| `nginx.conf` | Port 80, gzip, `Cache-Control: no-cache` on HTML and an hour on everything else, 404 for unknown paths, no directory listings. |
| `Dockerfile`, `Dockerfile.dockerignore` | The image, built from the repo root. The ignore file keeps the context to this folder and the shared files below. |
| `smoke.sh` | Checks a running container: every file is served, unknown paths are 404, the cache and gzip headers, and that nothing is loaded from another origin. |

## Previewing locally

From the repo root:

```sh
docker build -f site/Dockerfile -t burnarr-site .
docker run --rm -p 8080:80 burnarr-site
```

Open <http://localhost:8080>. To check it the way CI does, run `bash site/smoke.sh http://localhost:8080` while it's up.

## Where the content comes from

The page and its styles are here. Everything else is copied into the image by the Docker build from where it already lives, so there is one copy of each:

| Source | Served at |
|---|---|
| `docs/design/tokens.css`, `docs/design/components.css` | `/css/` (the build deletes `tokens.css`'s Google Fonts `@import` from its copy) |
| `docs/design/logo/burnarr-logo.svg` | `/favicon.svg` |
| `docs/design/logo/burnarr-logo-1024.png`, `burnarr-social-preview.png` | `/img/` |
| `docs/screenshot.png` | `/img/screenshot.png` |
| `crates/burnarr-ui/assets/fonts/*.ttf` and `*-OFL.txt` | `/fonts/` |

`docs/screenshot.png` is also the README's screenshot, so a new one changes both. If its size changes from 1920×1200, update the `width` and `height` on the page's `<img>`. The icons are copied by hand into the page's inline sprite from `docs/design/reference.html`; if one of them changes there, copy it again.

## Publishing the image

`.github/workflows/site.yml` builds the image and runs `smoke.sh` against it on pull requests that touch the site or its shared files. On `main` it also pushes `ghcr.io/tanby-dynamics/burnarr-site`, tagged `latest` and `sha-<short sha>`. Run it by hand from the Actions tab with **Run workflow**.

### One-off: make the package public

GHCR creates new packages as private, and the homelab pulls without logging in. After the workflow's first push to `main`, open the `burnarr-site` package from the organisation's **Packages** tab, then **Package settings** → **Change visibility** → **Public**. This only needs doing once.

## Deploying on the homelab

Add a service to the Docker Compose file that runs `cloudflared`, on the same Docker network, with no published ports:

```yaml
services:
  burnarr-site:
    image: ghcr.io/tanby-dynamics/burnarr-site:latest
    restart: unless-stopped
    networks:
      - <the cloudflared network>
```

In the Cloudflare tunnel, add a public hostname `burnarr.tanbydynamics.co` with the service `http://burnarr-site:80` (the Compose service name). Cloudflare ends TLS, so the container only speaks plain HTTP.

Updating is by hand, after the workflow has pushed a new `latest`:

```sh
docker compose pull burnarr-site
docker compose up -d burnarr-site
```

Then purge the Cloudflare cache for the hostname, or wait out the hour that files are cached for. To go back to an earlier build, set the image to its `sha-<short sha>` tag.
