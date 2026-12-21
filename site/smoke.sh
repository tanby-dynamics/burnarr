#!/usr/bin/env bash
# Smoke test for the microsite container: checks what it serves over HTTP.
# Usage: site/smoke.sh [base url], default http://localhost:8080
# Run against a running container, for example:
#   docker run -d --rm -p 8080:80 --name burnarr-site burnarr-site && site/smoke.sh
set -u

base="${1:-http://localhost:8080}"
failures=0

fail() {
  echo "FAIL: $*"
  failures=$((failures + 1))
}

# status <path>: the HTTP status code for a GET of the path.
status() {
  curl -s -o /dev/null -w '%{http_code}' "$base$1"
}

# header <path> <name>: the value of one response header, without the CR.
header() {
  curl -s -D - -o /dev/null "${@:3}" "$base$1" | tr -d '\r' |
    awk -v name="$(echo "$2" | tr '[:upper:]' '[:lower:]')" -F': ' 'tolower($1) == name { print $2 }'
}

expect_status() {
  local got
  got="$(status "$1")"
  [ "$got" = "$2" ] || fail "$1 returned $got, expected $2"
}

html="$(curl -s "$base/")"
[ -n "$html" ] || { echo "FAIL: nothing served at $base/"; exit 1; }

# The page and every file it is made of.
assets=(
  /
  /index.html
  /robots.txt
  /favicon.svg
  /css/tokens.css
  /css/components.css
  /css/site.css
  /img/screenshot.png
  /img/burnarr-logo-1024.png
  /img/burnarr-social-preview.png
  /fonts/Audiowide-Regular.ttf
  /fonts/Audiowide-OFL.txt
  /fonts/ChakraPetch-Regular.ttf
  /fonts/ChakraPetch-Medium.ttf
  /fonts/ChakraPetch-SemiBold.ttf
  /fonts/ChakraPetch-Bold.ttf
  /fonts/ChakraPetch-OFL.txt
  /fonts/VT323-Regular.ttf
  /fonts/VT323-OFL.txt
)
for path in "${assets[@]}"; do
  expect_status "$path" 200
done

# Every local reference in the page and its stylesheets resolves.
css="$(for f in tokens components site; do curl -s "$base/css/$f.css"; done)"
refs="$(
  {
    echo "$html" | grep -oE '(src|href)="[^"#][^"]*"' | sed -E 's/^(src|href)="([^"]*)"$/\2/'
    echo "$css" | grep -oE 'url\([^)]*\)' | sed -E "s/^url\(['\"]?([^'\")]*)['\"]?\)$/\1/" | sed 's#^\.\./#/#'
  } | grep -vE '^(https?:|mailto:|data:)' | sort -u
)"
[ -n "$refs" ] || fail "found no local references in the page"
for ref in $refs; do
  case "$ref" in /*) ;; *) ref="/$ref" ;; esac
  expect_status "$ref" 200
done

# Nothing is fetched from another origin: no remote src, stylesheet, icon or
# font. Links (<a href>) and the absolute og:image/og:url are not requests.
echo "$html" | grep -qE 'src="https?:' && fail "the page loads something from another origin (src)"
echo "$html" | grep -E '<link[^>]*href="https?:' | grep -vE 'rel="canonical"' | grep -q . &&
  fail "the page links a stylesheet or icon from another origin"
echo "$css" | grep -qE '@import|https?:' && fail "a stylesheet imports or references another origin"
echo "$html" | grep -qE '<script' && fail "the page has a script"

# Open Graph: the preview image is absolute.
echo "$html" | grep -q 'property="og:image" content="https://burnarr.tanbydynamics.co/img/burnarr-social-preview.png"' ||
  fail "og:image is missing or not absolute"

# Unknown paths and directories are 404, never a listing.
expect_status /no-such-page 404
expect_status /fonts/ 404
expect_status /img/ 404
expect_status /css/ 404

# Cache headers: HTML is revalidated, everything else is kept for an hour.
for path in / /index.html; do
  got="$(header "$path" Cache-Control)"
  [ "$got" = "no-cache" ] || fail "$path Cache-Control is '$got', expected no-cache"
done
for path in /css/site.css /fonts/VT323-Regular.ttf /img/screenshot.png /favicon.svg /robots.txt; do
  got="$(header "$path" Cache-Control)"
  [ "$got" = "max-age=3600" ] || fail "$path Cache-Control is '$got', expected max-age=3600"
done

# Fonts are served as fonts.
got="$(header /fonts/VT323-Regular.ttf Content-Type)"
[ "$got" = "font/ttf" ] || fail "fonts are served as '$got', expected font/ttf"

# Text is gzipped.
for path in / /css/components.css; do
  got="$(header "$path" Content-Encoding -H 'Accept-Encoding: gzip')"
  [ "$got" = "gzip" ] || fail "$path is not gzipped (Content-Encoding '$got')"
done

if [ "$failures" -gt 0 ]; then
  echo "$failures check(s) failed"
  exit 1
fi
echo "All smoke checks passed against $base"
