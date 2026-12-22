# QobuzDLX

A self-hosted web application that searches Qobuz and downloads what your subscription gives you into a tidy, tagged library. One small Rust executable with its interface inside, made to run in a container on a NAS or a home server.

[![License](https://img.shields.io/badge/License-MIT-green)](LICENSE)
[![Docker image](https://github.com/L-at-nnes/qobuzdlx.web/actions/workflows/docker.yml/badge.svg)](https://github.com/L-at-nnes/qobuzdlx.web/actions/workflows/docker.yml)

<p align="center">
  <img src="docs/screenshots/search-light.png" alt="Searching Beethoven symphonies, results as rows with their quality" width="880">
</p>

https://github.com/user-attachments/assets/aac6d955-fa88-41eb-afc6-641508b3a3be

<br>

> Qobuz is a trademark of its owner. This project is not affiliated with Qobuz. It downloads what an active subscription is entitled to: use it for your own library and respect the terms of the service.

## Where it comes from

QobuzDLX started as a fork of [thimble9057's `qobuzdlx.web`](https://gitlab.com/thimble9057/qobuzdlx.web), a Blazor Server application, and this is a rewrite of it in Rust with a new interface. The behaviour, the naming variables and many of the lessons learned (how the Qobuz API really answers, what the CDN does to a download) come from that project and from the desktop program it was itself inspired by, and the rewrite follows them closely. It is an adaptation, not an independent invention: thimble9057 is credited in the [license](LICENSE) next to my own name, and the .NET version is the first part of this repository's history, up to the commit "fix(ui): version the stylesheet URL so an update is not shown with the old CSS".

I rewrote it because I was not happy with the interface or with the language it was written in for a tool like this one, and I wanted something lighter, more powerful and nicer to use.

## Features

- **Search** albums, tracks, artists and playlists; sort by title, artist, date, quality, track count, label or duration; keep only Hi-Res; open an album or a playlist to read its tracks (discs, durations, artists), tick only the ones you want and download just those.
- **Samples are told apart.** When Qobuz only offers a 30-second sample of some tracks of an album (the web player shows them too), the tracks of the opened album mark them, a note counts the tracks that can be downloaded (`18 of 19`), the row of the album says `18/19 tracks`, and *Select all* leaves the samples out. The queue counts them as unavailable, as before. The plugin for DroppedNeedle uses it to ask before taking such an album: see [DroppedNeedle](#droppedneedle).
- **Select like in a file explorer**: shift-click takes every row from the last click to this one, ctrl-click adds or removes a row, in the results as well as in the tracks of an album or a playlist.
- **Download** albums, single tracks, playlists, whole discographies, labels and the favourites of the account, in MP3 320, FLAC 16-bit, FLAC up to 24-bit 96 kHz or FLAC up to 24-bit 192 kHz. The default is the highest FLAC. A track that does not exist in the quality asked for is taken in the next one down, and the log says which; a quality that exists but could not be fetched fails the track, to be retried, instead of being quietly replaced by a lower one. FLAC never falls back to MP3, and the log tells the quality that was really served.
- **A queue that runs unattended.** It survives a restart: what was waiting resumes, files already on disk are recognised, and the saved Qobuz session is opened again. Reorder, skip an album, cancel an item, open the Qobuz page of an item, or of the album in progress, in a new tab, retry only the tracks that failed, or everything that failed with one button. In a discography, a label or the favourites, an album that Qobuz no longer has is left out and said so in the log; one that fails for another reason makes the item fail, and the retry then goes through those albums only. An album for which Qobuz announces tracks and lists none is asked for again, then track by track, before it is given up.
- **Made for large libraries.** Several tracks of an album download at once (1 to 6, 3 by default): Qobuz serves each file at a modest speed, so this is what turns weeks into days. A queue of tens of thousands of albums stays light in the interface (the page is given only the part it shows),  an album already on disk is gone through with one request, and the queue stops by itself, with a notice, when the disk is full instead of failing every item.
- **Paste links.** The Downloads page has a *Paste links* panel: paste one or several Qobuz links, one per line, and they are queued as an imported list is.
- **Import a list.** A text file with one Qobuz link per line (`play.qobuz.com`, `open.qobuz.com`, `www.qobuz.com` store links, with or without `https://`); blank lines, lines starting with `#` and links to other sites are skipped. The whole list is read, then queued in one step, in order, and the queue goes through it one item at a time: lists of several thousand links are expected.
- **Switch accounts** under **Settings → Qobuz account**. Sign out and use the form that appears in the same section. You can also sign in from the home screen.
- **An expired session renews itself.** Tick *Renew the session by itself* when you sign in and the password is kept, enciphered, to sign in again the moment Qobuz ends the session: nothing stops, nothing is typed. See [Renewing an expired session](#renewing-an-expired-session).
- **Statistics.** A tab with the volume of the last 24 hours against the daily limit, the tracks of the hour, a chart by hour or by day, the speed, the albums and tracks counted over 24 hours, 7 days, 30 days or since the start, and what held the queue back, how many times and for how long: it tells which limit of the account is reached first. See [Statistics](#statistics).
- **Signing out does not lose the queue.** Sign out, or let the session expire: the running item goes back to waiting instead of failing, and everything resumes by itself once you sign in again, with this account or another one. The queue can also be paused and resumed by hand, and a pause lasts until you lift it, a restart of the server included. The queue and the settings stay within reach while signed out.
- **When Qobuz cannot be reached, nothing is failed.** A network that drops or a gateway that answers in Qobuz's place: the item goes back to its place, the queue waits and tries again by itself, 10 seconds at first, doubling up to 10 minutes, and the saved session is kept and opened again when Qobuz answers. An address Qobuz refuses outright (a VPN, a hosted server) is another matter: waiting would not change it, so the queue stops with a notice instead of trying every hour. The Downloads page and the sign-in screen say what is going on.
- **An optional VPN, through [gluetun](https://github.com/qdm12/gluetun).** Start the `gluetun` container beside the application (one extra compose file, your WireGuard key in `.env`) and the requests to Qobuz go through it. A band at the top of the page says it is connected, with the address and the place the requests come from, and says so when Qobuz refuses that address; *Change IP* asks `gluetun` for another server. Without `gluetun` the section stays grey and nothing changes. See [Using a VPN](#using-a-vpn).
- **Requests that look like the web player's.** The TLS handshake, the HTTP/2 settings and the headers are those of a recent Chrome on Windows, in the order Chrome writes them, with the headers the player of Qobuz sends to its own API.
- **A subscription that ends does not burn through the queue.** A free account still signs in, but Qobuz only gives it 30 second previews. When three tracks in a row are refused with not a single file written in between, the queue stops with a notice, puts the item back where it was and fails nothing; the same happens if Qobuz says outright, when the account is checked at each long break (one request), that it can stream neither lossless nor hi-res. Sign in with another account and it goes on by itself, or press *Go on* once the subscription is back.
- **It tells you when it stops.** A queue left to run for days can stop without anyone looking: the session expired, the disk is full, the subscription ended, the network is refused. Each sends a `queue_halted` event to [extensions](#extensions), which is what a notification webhook listens to.
- **Download pacing.** Set the hourly track cap, speed, daily volume and quiet hours. Long breaks can start between tracks in the same album. The [Ultra-patient profile](#importing-thousands-of-links) adds a 30-minute gap after each track once you reach 80 in 24 hours.
- **Time left.** A queue of thousands of albums says how long it still needs, as a range and a finishing time, learned from the albums it has finished (albums of ten tracks and of five hundred alike), and counting the waits and long breaks of the settings. See [Time left](#time-left).
- **Resilient transfers.** The Qobuz CDN cuts connections after a few megabytes; a download goes on from where it stopped. Every FLAC file is decoded after the transfer to be sure it is whole, and a damaged file is fetched again. A track in progress is written in a hidden folder of the download folder (`.qobuzdlx-partial`) and takes its place by being renamed: it is never half there under its own name, whatever stops the server.
- **Albums that appear whole.** Optionally, give a folder for unfinished downloads in the settings: an album is written there and moved to the download folder once it is complete, so a program that watches the library never picks up half an album. Tracks left there by an item that stopped are reused by the next try.

<p align="center">
  <img src="docs/screenshots/settings-folders-light.png" alt="The general settings: the download folder and the folder of unfinished downloads" width="430">
</p>
- **Tags and covers.** Vorbis comments and ID3v2.4 with every tag switchable, embedded and saved covers at a size you choose, parental advisory markers, an option to leave `(Original Mix)` out of titles (the other versions always stay), optional repair of the missing FLAC checksum. The optional comment is your own text and is visible wherever you share the file.
- **Naming you control.** Templates with more than thirty variables for artist, album, track, compilation, playlist and disc folders, tried live on an invented release, with the problems of each template pointed out. A template can never leave the download folder.
- **Playlists** keep their order: tracks numbered by their position in the playlist (an option in the advanced settings turns it off), one `.m3u8` per playlist with relative paths, and tracks of the same name from different albums never overwrite each other.
- **Bonus files** (booklets) are downloaded next to the music.
- **A live view** of the current album and transfer speed. Open **Log** for dated entries, the reason and planned end of a wait, or a text export. The queue and log show existing files and unavailable tracks separately.
- **French and English**, two themes (dark and light, following the system or chosen by hand), usable on a phone and installable from the browser.
- **Extensions.** React to a track saved, an album finished or an empty queue with a program, a webhook or a bit of Rust, without touching the download code. Add one by dropping a folder: see [Extensions](#extensions).
- **DroppedNeedle.** A plugin makes QobuzDLX a download source of [DroppedNeedle](https://github.com/DroppedNeedle/DroppedNeedle), so that the people who request albums there never see QobuzDLX: see [DroppedNeedle](#droppedneedle).
- **Version and updates.** The header shows the version that runs. When a newer release is published on GitHub, a badge next to it says so and opens its page: nothing is installed for you, you update when you choose (see [Updating](#updating)). The check is one request to GitHub every 12 hours, through the VPN when it is on, and can be turned off under *Settings, Advanced*.
- **Protected access.** An optional password (Argon2id, with a progressive lock after wrong attempts and cookies signed by a key kept on disk) keeps the interface, and the Qobuz account behind it, to those who know it. The Qobuz password, if you let it be kept, is enciphered.

<p align="center">
  <img src="docs/screenshots/downloads-dark.png" alt="The downloads page with an album in progress" width="880">
</p>

<p align="center">
  <img src="docs/screenshots/album-tracks-dark.png" alt="An album opened onto its movements" width="430">
  <img src="docs/screenshots/settings-light.png" alt="Naming templates with a live preview" width="430">
</p>
<p align="center">
  <img src="docs/screenshots/search-phone.png" alt="The search on a phone" width="240">
</p>

<p align="center">
  <img src="docs/screenshots/samples-light.png" alt="An album opened: the row says 4/5 tracks, a note says 4 of 5 tracks can be downloaded, and the fourth track is marked as a 30-second sample with its checkbox disabled" width="880">
</p>

## Running it

### With Docker Compose

GitHub builds the image for x86 and ARM at every change and publishes it, so the server downloads it in a few seconds and compiles nothing. There are two Compose files, and you use one of them: the first is the simple one, the second adds a VPN.

**Without a VPN** (the default), `docker-compose.yml`:

```yaml
# Ready-made image, built by GitHub for x86 and ARM (a few seconds to download):
#   docker compose pull && docker compose up -d
# Or build it here from the source (takes a while the first time):
#   docker compose up -d --build
#
# Then open http://localhost:8080. Set ACCESS_PASSWORD in a .env file next to this one
# (see .env.example).
#
# With a VPN (gluetun) in the same file: docker-compose.vpn.yml, see the README, "Using a VPN".
services:
  qobuzdlx:
    build: .
    # A version can be chosen in .env: QOBUZDLX_IMAGE=ghcr.io/l-at-nnes/qobuzdlx.web:1.2.3
    image: ${QOBUZDLX_IMAGE:-ghcr.io/l-at-nnes/qobuzdlx.web:latest}
    container_name: qobuzdlx
    ports:
      - "${PUBLISH_HOST:-127.0.0.1}:${PORT:-8080}:8080"
    environment:
      # Password of the interface, 8 characters at least.
      ACCESS_PASSWORD: ${ACCESS_PASSWORD:-}
      # Optional. A key that enciphers the Qobuz password kept to renew the session (see the README).
      # Set, it is nowhere on the disk; left empty, a key is drawn and kept in the config volume.
      SECRET_KEY: ${SECRET_KEY:-}
      # Only set to 1 if you intentionally want an instance without an access password.
      ALLOW_OPEN: ${ALLOW_OPEN:-0}
      # Set to true only behind a reverse proxy that serves the interface over HTTPS.
      COOKIE_SECURE: ${COOKIE_SECURE:-false}
    volumes:
      - config:/config
      # A name keeps the music in a Docker volume. A path (/srv/music) puts it in that folder of the
      # host, which then has to belong to the user below (65532 unless PUID and PGID are set)
      - ${DOWNLOADS_DIR:-downloads}:/downloads
      # Extensions: uncomment to load the folders of ./extensions (see docs/extensions.md)
      # - ./extensions:/config/extensions:ro
    restart: unless-stopped
    # The user the application runs as. The default owns the folders of the image; with another id (a
    # folder of the host that belongs to you), give a folder of the host for /config as well.
    user: "${PUID:-65532}:${PGID:-65532}"
    # The application needs no privilege: it runs as an unprivileged user and listens on a high port.
    security_opt:
      - no-new-privileges:true
    cap_drop:
      - ALL

volumes:
  config:
  downloads:
```

```bash
git clone https://github.com/L-at-nnes/qobuzdlx.web.git
cd qobuzdlx.web
cp .env.example .env
# Set ACCESS_PASSWORD in .env before starting the container.
sudo docker compose pull
sudo docker compose up -d
```

Then open `http://localhost:8080` and sign in to Qobuz. Set `PUBLISH_HOST` to a LAN address if you need to reach it from another machine. The settings, the session and the queue live in a Docker volume and survive an update. To update, `git pull`, then run the same two `docker compose` commands (see [Updating](#updating)).

**With a VPN**, `docker-compose.vpn.yml`: the same application plus a [gluetun](https://github.com/qdm12/gluetun) container. The key of your VPN goes in `.env` (see [Using a VPN](#using-a-vpn)), and you start this file instead of the other one:

```yaml
# QobuzDLX with a VPN: the application and a gluetun container, in one file.
#
#   1. Put your WireGuard private key in .env (see .env.example): WIREGUARD_PRIVATE_KEY=...
#   2. docker compose -f docker-compose.vpn.yml up -d
#
# This is docker-compose.yml (no VPN) plus gluetun. Both files use the same volumes, so the settings,
# the session and the queue stay when you go from one to the other: run `docker compose down` for the
# file you were using, then `up -d` for the other.
#
# Gluetun holds the key, picks the server and keeps its firewall shut when the tunnel drops, so a
# dropped VPN stops the requests instead of sending them from your own address.
#
# Then open http://localhost:8080. Set ACCESS_PASSWORD in the .env file next to this one.
services:
  gluetun:
    image: qmcgaw/gluetun:v3
    container_name: gluetun-qobuzdlx
    cap_add:
      - NET_ADMIN
    devices:
      - /dev/net/tun:/dev/net/tun
    environment:
      # Proton VPN by default. The key alone is enough: the server is chosen from the countries below.
      # For another provider see https://github.com/qdm12/gluetun-wiki (it may also want
      # WIREGUARD_ADDRESSES).
      VPN_SERVICE_PROVIDER: ${VPN_SERVICE_PROVIDER:-protonvpn}
      VPN_TYPE: wireguard
      WIREGUARD_PRIVATE_KEY: ${WIREGUARD_PRIVATE_KEY:?put your WireGuard private key in .env}
      # Where the servers are picked from. A city narrows it further: some exits are refused by Qobuz
      # and others are not, and a good city keeps the "Change IP" button from landing on a bad one.
      SERVER_COUNTRIES: ${SERVER_COUNTRIES:-France}
      SERVER_CITIES: ${SERVER_CITIES:-}
      # The proxy QobuzDLX sends its requests to
      HTTPPROXY: "on"
    volumes:
      # Lets QobuzDLX read the state of the VPN and ask for another server, from this network only:
      # nothing is published on the host
      - ./gluetun/auth.toml:/gluetun/auth/config.toml:ro
    restart: unless-stopped

  qobuzdlx:
    build: .
    # A version can be chosen in .env: QOBUZDLX_IMAGE=ghcr.io/l-at-nnes/qobuzdlx.web:1.2.3
    image: ${QOBUZDLX_IMAGE:-ghcr.io/l-at-nnes/qobuzdlx.web:latest}
    container_name: qobuzdlx
    ports:
      - "${PUBLISH_HOST:-127.0.0.1}:${PORT:-8080}:8080"
    environment:
      # Password of the interface, 8 characters at least.
      ACCESS_PASSWORD: ${ACCESS_PASSWORD:-}
      # Optional. A key that enciphers the Qobuz password kept to renew the session (see the README).
      # Set, it is nowhere on the disk; left empty, a key is drawn and kept in the config volume.
      SECRET_KEY: ${SECRET_KEY:-}
      # Only set to 1 if you intentionally want an instance without an access password.
      ALLOW_OPEN: ${ALLOW_OPEN:-0}
      # Set to true only behind a reverse proxy that serves the interface over HTTPS.
      COOKIE_SECURE: ${COOKIE_SECURE:-false}
      # Where gluetun is: naming it switches the VPN on, until it is switched off in the settings
      GLUETUN_URL: http://gluetun:8000
      GLUETUN_PROXY: http://gluetun:8888
    volumes:
      - config:/config
      # A name keeps the music in a Docker volume. A path (/srv/music) puts it in that folder of the
      # host, which then has to belong to the user below (65532 unless PUID and PGID are set)
      - ${DOWNLOADS_DIR:-downloads}:/downloads
      # Extensions: uncomment to load the folders of ./extensions (see docs/extensions.md)
      # - ./extensions:/config/extensions:ro
    depends_on:
      - gluetun
    restart: unless-stopped
    # The user the application runs as. The default owns the folders of the image; with another id (a
    # folder of the host that belongs to you), give a folder of the host for /config as well.
    user: "${PUID:-65532}:${PGID:-65532}"
    # The application needs no privilege: it runs as an unprivileged user and listens on a high port.
    security_opt:
      - no-new-privileges:true
    cap_drop:
      - ALL

volumes:
  config:
  downloads:
```

```bash
# In .env, besides ACCESS_PASSWORD: WIREGUARD_PRIVATE_KEY=... (and SERVER_COUNTRIES, SERVER_CITIES)
sudo docker compose -f docker-compose.vpn.yml pull
sudo docker compose -f docker-compose.vpn.yml up -d
```

Both files use the same volumes: to go from one to the other, run `docker compose down` for the file you were using (the data stays), then `up -d` for the other.

The image is `ghcr.io/l-at-nnes/qobuzdlx.web`. An image is built when a version tag is pushed, once: `v1.2.3` gives `1.2.3`, `1.2` and `latest`, which are the same image (a pre-release such as `v1.2.3-rc1` gives `1.2.3-rc1` only). A push to the main branch is checked, not published, so `latest` is the last release, not the last commit; every image is also kept under its short commit hash. If `docker compose pull` is refused, the package is still private: on GitHub, open the package, then Package settings, then Change visibility, then Public (or run `docker login ghcr.io` on the server).

To build the image on the server from the source instead, run `sudo docker compose up -d --build`. The first time it compiles for 10 to 40 minutes depending on the machine.

The Compose file reads these values from `.env`:

| Setting | Default | Meaning |
|---|---|---|
| `QOBUZDLX_IMAGE` | `ghcr.io/l-at-nnes/qobuzdlx.web:latest` | The image to run; a version pins it |
| `PORT` | `8080` | Port of the interface on the host |
| `ACCESS_PASSWORD` | none | Interface password, at least 8 characters |
| `PUBLISH_HOST` | `127.0.0.1` | Host address on which Docker publishes the port |
| `ALLOW_OPEN` | `0` | Set to `1` if you intentionally run without an interface password |
| `SECRET_KEY` | none | Enciphers the [saved Qobuz password](#renewing-an-expired-session). Set, the key is not kept on the disk |
| `DOWNLOADS_DIR` | `downloads` | A name keeps the music in a Docker volume; a path (`/srv/music`) puts it in that folder of the host |
| `COOKIE_SECURE` | `false` | `true` behind a reverse proxy that serves the interface over HTTPS |
| `GLUETUN_URL` | none | The control server of the [`gluetun`](#using-a-vpn) that provides the VPN. Naming it switches the VPN on; `docker-compose.vpn.yml` sets it |
| `GLUETUN_PROXY` | the same host, port 8888 | The proxy of that `gluetun` |
| `PUID`, `PGID` | `65532` | The user and group the application runs as |

The application runs as an unprivileged user (uid 65532 unless you set `PUID` and `PGID`): a folder of the host given as `DOWNLOADS_DIR` has to belong to it (`sudo chown -R 65532 /srv/music`). To run as your own user, say `PUID=1000` and `PGID=1000`, give a folder of the host for the configuration too (the Docker volume of the image belongs to 65532), and make both belong to that user. With plain Docker, the same is `--user 1000:1000`.

### Updating

The application never updates itself. The version that runs is written in the header of the interface, and when a newer release exists a badge next to it links to the release notes. To update, pull the new image and start it again; the settings, the session and the queue are in the volume and stay:

```bash
docker compose pull && docker compose up -d
```

(With the VPN file, add `-f docker-compose.vpn.yml` to both commands.) The check asks `api.github.com` for the latest release, once every 12 hours at most, and sends nothing about you or your library; with the VPN on it goes through the VPN like every other request. *Settings, Advanced, Tell me when a new version is released* turns it off, and then the application asks nothing of GitHub.

<p align="center">
  <img src="docs/screenshots/version-update-light.png" alt="The header with the version and a badge saying that release 1.5.0 is available" width="880">
</p>
<p align="center">
  <img src="docs/screenshots/version-setting-light.png" alt="The advanced settings with the switch that turns the check for new versions off" width="430">
</p>

### With plain Docker

```bash
docker run -d --name qobuzdlx \
  -p 8080:8080 \
  -v qobuzdlx-config:/config \
  -v /srv/music:/downloads \
  -e ACCESS_PASSWORD='a long password' \
  ghcr.io/l-at-nnes/qobuzdlx.web:latest
```

To build it yourself, run `docker build -t qobuzdlx .` and use `qobuzdlx` as the image name.

The variables of the application, which Compose fills in for you:

| Variable | Default | Meaning |
|---|---|---|
| `BIND` | `127.0.0.1:8080` (`0.0.0.0:8080` in the image) | Address the server listens on |
| `CONFIG_PATH` | `/config` | Where settings, session, queue and keys are kept |
| `DOWNLOADS_PATH` | `/downloads` | Download folder used until you choose another in the settings |
| `ACCESS_PASSWORD` | none | Password of the interface, at least 8 characters. When set, it cannot be changed from the interface |
| `ALLOW_OPEN` | `0` | Set to `1` to allow a network bind without an interface password |
| `SECRET_KEY` | none | A phrase that enciphers the [saved Qobuz password](#renewing-an-expired-session). Without one, a key is drawn and kept in `CONFIG_PATH` |
| `COOKIE_SECURE` | `false` | Set to `true` when the interface is served over HTTPS, to mark the cookie `Secure` |
| `EXTENSIONS_PATH` | `<CONFIG_PATH>/extensions` | Where [extensions](#extensions) are looked for |

Network binds require an interface password at startup. This includes existing Docker installations that ran without one. A native server on loopback can still set its first password from the interface. The public `/healthz` endpoint returns `{"status":"ok"}`. Behind a reverse proxy, forward the `Host` header (or `X-Forwarded-Host`) so that the check of cross-site requests recognises your address.

Qobuz password sign-in uses a form POST. If the endpoint returns 404 or 405, it tries the older GET method, which puts the password in the upstream URL. Token sign-in uses a token from your own account. The app credentials are cached in `credentials.json` with owner-only access where the OS supports it. If Qobuz explicitly rejects the app signature, sign out, sign in again and resume the queue. The next sign-in checks the app credentials again.

### From source

You need Rust (1.88 or newer) and Node.js (22 or newer). The network layer imitates a browser's TLS handshake with BoringSSL, which is compiled with the project: install CMake and Clang (`libclang`), plus NASM on Windows. On Windows, build from a short path or set `CARGO_TARGET_DIR` to one (`C:	`), because MSBuild fails on paths longer than 260 characters.

```bash
cd web && npm ci && npm run build && cd ..
cargo run --release
```

The interface is built into `web/build` and carried inside the executable; build it before `cargo build --release`. For work on the interface, `cd web && npm run dev` serves it with hot reload and proxies the API to a server on `127.0.0.1:8080`.

Checks:

```bash
cargo fmt --check && cargo clippy --all-targets && cargo test
cd web && npm run check && npm test
```

## Using a VPN

The VPN is optional and off by default. It is a [`gluetun`](https://github.com/qdm12/gluetun) container that runs beside the application: `gluetun` holds your WireGuard key, picks the server, and keeps its firewall shut when its tunnel drops, so a dropped VPN stops the requests instead of sending them from your own address. QobuzDLX sends its requests to Qobuz through the proxy of `gluetun`, and talks to its control server to know where the requests come from and to ask for another server. Only those requests go through the VPN, not the interface.

1. Get the WireGuard private key of your provider. With Proton VPN: *Downloads*, *WireGuard configuration*, make a configuration (any server) and keep the `PrivateKey` line. Only that key is needed: `gluetun` chooses the servers itself.
2. Put it in the `.env` file next to `docker-compose.yml`, with the countries (and, if you like, a city) to choose servers from:

   ```bash
   WIREGUARD_PRIVATE_KEY=the-key-from-the-PrivateKey-line
   SERVER_COUNTRIES=France
   # SERVER_CITIES=Paris
   ```

3. Start the file that has both containers, instead of the usual one:

   ```bash
   docker compose -f docker-compose.vpn.yml up -d
   ```

   The VPN is then on, and connects again by itself each time the containers start. With the usual `docker-compose.yml`, nothing changes: no VPN.

<p align="center">
  <img src="docs/screenshots/vpn-connected-light.png" alt="The VPN settings: connected, with the server, the IP address, the place, the network and what Qobuz answers" width="880">
</p>

While the VPN is on, the page tells you whether it is connected, the server, the IP address the requests come from and where it is, the network that owns it and what Qobuz answers through it. The same, in short, is in a band at the top of every page; with the VPN off the band is not there at all. *Change IP* asks `gluetun` to stop its VPN and start it again, which picks another server; *Test Qobuz* sends one request to Qobuz through the VPN and says whether it answers or turns the address away. The switch turns the VPN off for the requests of QobuzDLX (they then go out directly), and on again.

<p align="center">
  <img src="docs/screenshots/vpn-blocked-dark.png" alt="Connected, but Qobuz refuses the address of the VPN: the band and the card say so and offer to change the IP" width="880">
</p>

<p align="center">
  <img src="docs/screenshots/vpn-none-light.png" alt="The VPN section greyed out, with the command that starts gluetun, when no gluetun is running" width="880">
</p>

<p align="center">
  <img src="docs/screenshots/vpn-searching-dark.png" alt="The band says it is looking for an address Qobuz accepts: try 7 of 100" width="880">
</p>

- **Qobuz refuses the addresses of many VPN servers**, and some others simply do not answer. Qobuz is tested as soon as the VPN is connected, and again after each *Change IP*. When Qobuz turns the address away the band says so, and a queue that stops on a block says it is the VPN that is refused instead of leaving you to guess. Nothing fails and what is waiting is kept. The servers of one provider are not all alike: if the exits of a country are mostly refused, try a city with `SERVER_CITIES`.
- **The server changes by itself until Qobuz accepts the address.** On by default, with its own switch under *Use the VPN*. When the test of Qobuz fails, the application asks `gluetun` for another server, waits, tests again, and goes on until Qobuz answers: at most 100 changes, with a pause before each that grows from 8 seconds to a minute (and a few seconds more by chance), so it is never a burst. The band says which try it is on. Switching the VPN off, switching this option off or pressing *Change IP* stops it; if the 100 are used up it stops and says so, and *Change IP* starts a new search.
- **It never falls back to your own address.** With the VPN on, a tunnel that is down makes the requests fail and wait; they do not go out directly. Only switching the VPN off sends them directly.
- **Without `gluetun`** the section is grey and shows the command above. A VPN that was on stays shown, with a switch to turn it off, if `gluetun` goes away.
- **The control server stays inside the Compose network.** Nothing is published on the host. `gluetun/auth.toml` lets the other containers of the project read the state of the VPN and restart it, and nothing else.
- **Another provider, or `gluetun` somewhere else.** `VPN_SERVICE_PROVIDER` and the other settings of `gluetun` are in [its wiki](https://github.com/qdm12/gluetun-wiki) and can be added to `docker-compose.vpn.yml` (some providers want `WIREGUARD_ADDRESSES` too). To use a `gluetun` that is not named `gluetun` in the same project, set `GLUETUN_URL` (and `GLUETUN_PROXY` if its proxy is not on the same host, port 8888).
- **What is asked outside the VPN:** the control server of `gluetun`. The address shown comes from `gluetun` itself.

## Renewing an expired session

A Qobuz session ends from time to time: the token that identifies the account stops being accepted. Left alone, a long queue would stop at that moment and wait for you.

Tick **Renew the session by itself** when you sign in with your e-mail and password (it is ticked by default) and the application keeps the password to sign in again by itself. When Qobuz refuses the token, one new sign-in is made, the request that was refused is made again, and the download goes on without anyone noticing. The same happens at start-up if the saved session expired while the server was off. Several downloads meeting the expiry at once make a single sign-in.

- The password is **enciphered** (ChaCha20-Poly1305) in `login.json` before it is written. The key is drawn once and kept in its own file, `vault-key.json`, readable by its owner only; or you give it with `SECRET_KEY`, and then it is nowhere on the disk and a copy of the configuration folder holds nothing that opens it. This keeps the password out of backups and listings of the folder; it does not protect against someone who can read both files of the folder as the application's user, which is why `SECRET_KEY` exists.
- Nothing is kept unless you tick the box. **Settings → Qobuz account** says whether a password is kept and has a button to forget it. Signing out, or signing in with a token, forgets it too.
- A token sign-in (for accounts that use Google or Apple) has no password to renew with: the session then ends as before, and the queue waits for you.
- A password that Qobuz refuses (you changed it) is forgotten after the first failed attempt: it is never tried again and again.

## Statistics

The **Statistics** tab reads what the downloads did, hour by hour, kept for 35 days and added up beyond that. The period changes the chart, the figures and the list of what held the queue back. It is a calendar day (**Today**, **Yesterday**, **2 days ago**, **3 days ago**), the last **7**, **15** or **30** days (today included), or all time. Today is shown as it stands, even though it is not over. Days begin at midnight of the clock of the browser you look at the page with, as the server has no time zone of its own; the limits at the top are always the last 24 hours, as the queue counts them.

- **Against the limits**: the volume of the last 24 hours against the daily limit and when the oldest part leaves the window, the tracks started this hour against the hourly limit, and the tracks of the last 24 hours against the 80 of the ultra-patient mode.
- **A chart** hour by hour (midnight to midnight, the hours to come empty and the one going on darker) for a single day, day by day for the last 7, 15, 30 days and all time, today being the last bar. It shows the **volume**, the **albums** or the **tracks**, as you choose above it; only one is drawn at a time, so the page stays as small as it was, and hovering a bar gives all three. On the volume, the daily limit, which counts the last 24 hours rather than a calendar day, is drawn across the days.
- **In figures**: volume, tracks, albums, the average album and track, the speed (over the time something was being received, not over idle time), the fastest, the time spent receiving, what was left alone and what failed.
- **What held the queue back**: for each reason (daily limit, hourly limit, ultra-patient mode, Qobuz asking to slow down, each long break, quiet hours, the pause between albums, Qobuz unreachable), how many times and for how long in all. The limits of the account come first, so that it reads which one you reach first.
- **Quality served**, over everything counted.

The history is in `stats.json` of the configuration folder. It starts with the first download made by a version that has it.

<p align="center">
  <img src="docs/screenshots/stats-dark.png" alt="The Statistics tab on Today: the limits of the last 24 hours, the volume hour by hour with the choice of volume, albums or tracks, the figures, what held the queue back and the quality served" width="880">
</p>

<p align="center">
  <img src="docs/screenshots/stats-month-light.png" alt="The same tab over 30 days, counting albums: one bar a day, today included" width="430">
  <img src="docs/screenshots/stats-phone.png" alt="The Statistics tab on a phone, counting tracks day by day" width="240">
</p>

## Importing thousands of links

Import the file from the Downloads page, or paste the links in the *Paste links* panel next to it: the text goes through the same reading, one link per line. Every line is read first, then the valid links are queued in one step: either all of them are, or (if the request is cut) none. The queue then works through them one item at a time, in order, and saves itself to disk as it goes, so a restart, a sign-out or a pause never loses the list. At most 500 items that ended well are kept in the list; older ones are forgotten, their files stay. An item that failed, or that left tracks behind, is never forgotten: it stays until a retry gets it, or until you remove it.

**How big a queue can be.** The page is never given the whole queue: it asks for the first hundred waiting items and the last twenty finished ones, and for more when you press *Show 100 more* (or *Show all*, up to 3,000 waiting items), together with the counts of the whole queue. The list of results ticks what is already downloaded by asking about its own addresses only. The queue is written to `queue.json` after a change, no more often than every half a second plus 0.3 ms per item: 3.5 s for ten thousand items, half a minute for a hundred thousand, so that a slow disk is not kept busy writing it. Measured on a development build, with 100,000 links in one file of 8 MB: imported in 1.6 s, the page given in 8 ms (34 KB), shown in under a second, the server using 62 MB of memory, and `queue.json` weighing 38 MB, written in about a second on a thread of its own, so the page is not kept waiting meanwhile. Importing the same list again takes under a second too. Nothing was downloaded in that test: a queue that size takes years to go through at the pace the waits set, and a session that expires on the way pauses it until you sign in again.

Choose a starting point in **Settings → Anti rate-limit**, then adjust it to suit your queue. As soon as a setting no longer matches any of the four starting points, the fifth card, *Custom*, is the one selected. The settings are shown one category per page, chosen in the list on the left. These are QobuzDLX settings. The project has no measured Qobuz limits.

| Profile | Before a track | Between albums | Long break after any of | Break length | Tracks at once | Tracks per hour |
|---|---|---|---|---|---:|---:|
| Light (default) | 2–6 s | 20–60 s | 4 albums, 40 tracks, 1.5 GB | 5–10 min | 2 | 60 |
| Careful | 3–7 s | 30–75 s | 3 albums, 32 tracks, 1.25 GB | 7–12 min | 2 | 50 |
| Patient | 4–8 s | 40–90 s | 2 albums, 25 tracks, 1 GB | 10–15 min | 1 | 40 |
| Ultra-patient | 4–8 s | 40–90 s | 80 tracks saved in the last 24 hours | 30 min after each track from then on | 1 | 60 |

- **Breaks.** The notice at the top of the Downloads page names the limit that started the break (tracks, albums or volume) and the time it ends. Once a threshold is reached, the tracks already in progress finish. The next track waits, even if it is part of the same album. An album counts when its first file is written, and a playlist counts as one album whatever the albums its tracks come from (the albums of the statistics follow the same rule). Files found on disk do not count.
- **Hourly cap.** Counts track downloads started in the last hour, including ones that fail. The count starts again when the server restarts. Set the cap to `0` to turn it off.
- **Ultra-patient.** Downloads one track at a time. Once 80 tracks have been saved in a rolling 24-hour window, waits 30 minutes after each track while the count is at or above 80. You can use the switch without changing your other pacing settings.
- **Volume.** The default is 25 GB over the last 24 hours. Settings shows the amount used and when the oldest entry drops out of the window. Once the cap is reached, the queue waits until enough space is available. Usage is kept in `usage.json`, saved every 30 seconds and on normal shutdown. An abrupt stop can lose the last few seconds of usage.
- **Speed.** The default is 5 MB/s shared across active transfers. MB and GB use decimal units. Set the speed or volume limit to `0` to remove it. Applying a profile keeps the speed, volume and quiet hours you set.
- **Quiet hours.** The schedule follows the time zone of the browser that saved it, including daylight saving time. If you set up quiet hours in an older version, edit the schedule once to save your time zone.
- **HTTP 429.** The item keeps its place. The wait grows after consecutive refusals, up to an hour by default. A longer `Retry-After` from Qobuz takes precedence. Temporary server errors are retried at the requested quality.
- **Manual pauses and sign-out.** The queue stays on disk. After a pause, an unfinished audio file can resume from its last byte if the server supports byte ranges. At startup, resumable partials older than seven days are removed.
- **Upgrades.** Values already saved in your settings are kept. Missing settings take the current defaults.

## Time left

The Downloads page tells how long the queue still needs, once three albums have been finished. The finishing time is said as it can be used: the time of day for what ends within the next 18 hours, the weekday and the time within a week, and beyond a week the date alone (with the year if it is another one), since a time of day means nothing for a queue that needs months:

> Time left: **about 3 d 3 h** · between 3 d 1 h and 3 d 4 h · done around Sat 3:02 PM

> Time left: **about 101 d 23 h** · between 92 d 15 h and 111 d 20 h · done around March 23

A queue mixes albums of ten tracks and albums of five hundred, and nothing says which is which before they run, so the figure is worked out, not read:

- **What an album costs** is learned from the latest 200 finished albums (the server keeps, for each, its duration, the tracks it wrote and skipped, and its weight, in `queue-history.json` of the configuration folder: a few kilobytes, and apart from the list, so clearing the finished albums, or the bound of 500 on that list, does not make the estimate start again from nothing): seconds per written track, which includes the speed of the transfers and the wait before each track. An album that was interrupted by a pause is recognised by its duration and left out. An album found already on the disk costs a couple of seconds, so going through an old list again gives a short estimate.
- **The queue is played through, not multiplied.** The albums that wait are drawn at random from the albums already done (so a queue that holds albums of ten tracks and albums of five hundred is made of both, in their proportions), then gone through as the worker will go through them: the time of the tracks, the wait between two albums, and a long break, of the average length, whenever tracks, albums or megabytes reach their limit. Playing it through is what lets one huge album bring its break sooner than an average one would; an average cannot. The album in progress counts only for what it has left.
- **Many times.** The queue is played through from 20 to 400 times (fewer for a long queue, whose runs differ little), with the same draws every time, so that the figure does not jitter by itself. The time is the mean of the runs, and the **range is where eight runs in ten fall**; the speed of the transfers is drawn once per run, since a wrong guess about it is wrong for every album. The range **narrows as more albums wait**: wide for a few, a few hours for thousands. Before ten albums are finished, the page says the figure is rough.
- **The settings are counted for what they are**: change the wait between albums or a break condition and the figure follows at once. A hundred thousand albums are played through in well under a second.
- **Not counted**: items whose size cannot be guessed (a discography, a label, a playlist, the favourites), which the page says; the speed, volume and hourly limits, quiet hours and ultra-patient waits; a refusal from Qobuz, a pause, a sign-out. The figure is hidden while the queue is paused.

The code is `web/src/lib/eta.ts`, a function of what the server sends (the finished albums, the count of what waits) and the settings, with its own tests.

## A tour with a queue of 2,400 albums

Everything below is the real interface, filled with fake data: the account, the progress and the queue are simulated, nothing talks to Qobuz. The queue holds 2,400 albums built from the 141 real Qobuz links of classical music in [`docs/demo/classical-links.txt`](docs/demo/classical-links.txt), repeated in a shuffled order, with covers drawn from the title.

The list is a good one to try the import with: it mixes the spellings of a link (`play.qobuz.com`, `open.qobuz.com`, `www.qobuz.com` with its country and title), comments, blank lines, a YouTube and a Spotify link and a line that is not a link at all. 141 are kept, 10 lines are reported as ignored. A test (`the_demo_list_of_classical_albums_is_read_whole`) keeps that true.

### The queue

<p align="center">
  <img src="docs/screenshots/queue-thousands-dark.png" alt="2232 albums to go: the album in progress with two tracks downloading at once, then the finished items" width="880">
</p>

<p align="center">
  <img src="docs/screenshots/queue-waiting-dark.png" alt="The waiting items, with the button that shows all remaining items" width="430">
  <img src="docs/screenshots/queue-log-dark.png" alt="The Log tab showing timestamps, pause reasons and resume times" width="430">
</p>

Only the first hundred waiting items and the last twenty finished ones are asked for: a queue of thousands stays light, and a button shows more.

### Import

<p align="center">
  <img src="docs/screenshots/paste-links-light.png" alt="The Paste links panel open on the Downloads page, with two links typed in" width="880">
</p>

<p align="center">
  <img src="docs/screenshots/import-list-light.png" alt="After importing the file: 141 added, 10 lines ignored" width="880">
</p>

### Time left

<p align="center">
  <img src="docs/screenshots/queue-estimate-dark.png" alt="The time left with its range and finishing time, and the explanation of how it is worked out" width="880">
</p>

### Waits, breaks and pauses

<p align="center">
  <img src="docs/screenshots/queue-break-light.png" alt="The queue takes a long break and says which limit started it and until when" width="430">
  <img src="docs/screenshots/queue-rate-limited-light.png" alt="Qobuz asked to slow down: the queue waits, then tries again by itself" width="430">
</p>

<p align="center">
  <img src="docs/screenshots/queue-paused-dark.png" alt="The queue paused by hand, what is waiting is kept" width="430">
  <img src="docs/screenshots/queue-phone.png" alt="The queue on a phone" width="240">
</p>

### The Anti rate-limit settings

<p align="center">
  <img src="docs/screenshots/rate-limit-light.png" alt="The starting points, the short waits and the download limits" width="880">
</p>

<p align="center">
  <img src="docs/screenshots/rate-limit-patient-dark.png" alt="The Patient starting point chosen: a break every 2 albums, 25 tracks or 1 GB" width="430">
  <img src="docs/screenshots/rate-limit-phone.png" alt="The starting points on a phone" width="240">
</p>

### Search

<p align="center">
  <img src="docs/screenshots/rate-limit-ultra-dark.png" alt="The Ultra-patient profile with a 30-minute wait after each track once it reaches 80 tracks in 24 hours" width="430">
  <img src="docs/screenshots/rate-limit-quota-light.png" alt="The daily usage counter showing 18.36 GB of 25 GB and when it next frees up" width="430">
</p>

<p align="center">
  <img src="docs/screenshots/search-goldberg-dark.png" alt="Ten recordings of the Goldberg Variations, with their quality" width="880">
</p>

### Making these screenshots again

1. Start the server on another port than the usual one, with throwaway folders: `CONFIG_PATH=/tmp/demo/config DOWNLOADS_PATH=/tmp/demo/music BIND=127.0.0.1:8091 cargo run`.
2. Start the interface in development, in `web/`: `npm run dev`.
3. With Playwright, run [`docs/demo/mock-api.js`](docs/demo/mock-api.js) on a page (it answers the account, the catalogue, the queue and the log, and forwards the settings and the import to the server of step 1), then open `http://localhost:5173/downloads?scene=break`. The scene is one of `queue` (the default), `short`, `break`, `rate_limited`, `paused` or `empty`. Open `/journal` for the log, `/stats` for the statistics or `/settings#rate-limit` for the pacing controls. `/settings?scene=vpn#vpn` shows the VPN connected, `scene=vpn_blocked` connected to an address Qobuz refuses, `scene=vpn_searching` looking for another one and `scene=vpn_none` the grey section of an installation without `gluetun`. `scene=update` shows the badge of a newer release in the header. On the search page, `/?scene=samples` opens an album with a track that Qobuz only gives as a sample.

## Extensions

QobuzDLX tells **extensions** what it does, so that you can add your own actions after a download: move or convert files, rescan a media server, send a notification. They never get in the way of a download.

| Event | When |
|---|---|
| `track_saved` | A track is in its final place, tagged and verified |
| `item_finished` | An album, playlist, discography... ended, with its counts and the folders written |
| `queue_drained` | Nothing is left to download |
| `queue_halted` | The queue stopped by itself (session expired, disk full...) and waits for you |

There are three kinds, and the first two are added without recompiling: a **command** (a program that gets the event as JSON on its standard input), a **webhook** (the event is `POST`ed to an address) and a **built-in** extension (Rust). To add one, put a folder with an `extension.json` into `<config>/extensions` (`/config/extensions` in the image) and restart:

```json
{
  "name": "notify",
  "events": ["item_finished"],
  "webhook": { "url": "http://my-service:9000/qobuzdlx" }
}
```

The container image has no shell, so in it a webhook is the easy way; see the guide for programs. The complete guide, with the manifest, every event, Docker, Rust, guarantees and troubleshooting, is in [docs/extensions.md](docs/extensions.md), and two examples are in [examples/extensions/](examples/extensions). `GET /api/extensions` lists what is loaded.

## DroppedNeedle

[DroppedNeedle](https://github.com/DroppedNeedle/DroppedNeedle) is a music server where people request albums. A plugin in [`plugins/droppedneedle/`](plugins/droppedneedle) lets it download them through QobuzDLX: DroppedNeedle searches the Qobuz catalogue and queues the album in QobuzDLX, which downloads it as usual into a folder both share, and DroppedNeedle imports the files. QobuzDLX itself does not change and needs nothing set; the plugin runs inside DroppedNeedle.

To use it: mount QobuzDLX's download folder in DroppedNeedle too, copy `plugin.py` and `plugin.toml` into DroppedNeedle's plugin folder as `qobuzdlx/`, then enable it in *Settings, Plugins* with the address and password of QobuzDLX. The guide, with a Docker Compose example, the limits and troubleshooting, is [docs/droppedneedle.md](docs/droppedneedle.md).

## How it is organised

| Path | What it holds |
|---|---|
| `src/qobuz/` | The Qobuz client: sign-in, app identifiers found in the web player, signed requests, retries, pagination |
| `src/download/` | The queue, the track pipeline (quality fallback, resuming, integrity check), jobs per kind of item, the manager |
| `src/naming/`, `src/tagging/` | Folder and file names from templates; tags and covers written with `lofty` |
| `src/extensions/` | The extension system: events, the manifest and loader, the command and webhook runners, the per-extension queues |
| `src/access/` | The password, the lock after wrong attempts, the signed cookie |
| `src/web/` | The HTTP API, the live events, and the interface served from the executable |
| `web/` | The interface (SvelteKit, built to static files) |
| `examples/extensions/` | Ready-to-copy extensions |
| `plugins/droppedneedle/` | The plugin that makes QobuzDLX a download source of DroppedNeedle, with its tests |
| `tests/` | Integration tests against a scripted fake of Qobuz and its CDN: no network, no account |

## Credits and license

Released under the [MIT license](LICENSE). Original project: [thimble9057/qobuzdlx.web](https://gitlab.com/thimble9057/qobuzdlx.web). The covers shown in the screenshots belong to their labels.
