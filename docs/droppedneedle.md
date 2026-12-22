# DroppedNeedle

[DroppedNeedle](https://github.com/DroppedNeedle/DroppedNeedle) is a self-hosted music server with requests: someone asks for an album, and DroppedNeedle finds it, downloads it and adds it to the library. The plugin in [`plugins/droppedneedle/`](../plugins/droppedneedle) makes QobuzDLX one of the places DroppedNeedle downloads from, so that the people who use DroppedNeedle never see QobuzDLX.

**Nothing changes in QobuzDLX.** The plugin runs inside DroppedNeedle and only calls the HTTP API QobuzDLX already has. If you do not use DroppedNeedle, you can ignore all of this.

- [How it works](#how-it-works)
- [What you need](#what-you-need)
- [Setting it up](#setting-it-up)
- [The settings](#the-settings)
- [How an album is chosen](#how-an-album-is-chosen)
- [Limits](#limits)
- [Security](#security)
- [Troubleshooting](#troubleshooting)
- [Developing it](#developing-it)

## How it works

```
 a request in DroppedNeedle
          │
          ▼
  plugin: search ──────────►  QobuzDLX  GET /api/search/albums
          │                       (the Qobuz catalogue)
          ▼
  DroppedNeedle scores the results and picks one
          │
          ▼
  plugin: enqueue ─────────►  QobuzDLX  POST /api/downloads
  plugin: get_status ──────►  QobuzDLX  GET  /api/downloads   (until the album is done)
          │
          ▼
  the audio files, in the folder QobuzDLX downloads into ──► DroppedNeedle imports them
```

When DroppedNeedle has imported the album, it tells the plugin to let go of it. The plugin then [tidies up](#tidying-up) and removes the album from the queue of QobuzDLX.

QobuzDLX does the downloading, the tagging and the pacing exactly as it does for you: its quality, naming, rate-limit and VPN settings all apply. The plugin only asks it to queue an album and waits.

## What you need

- QobuzDLX **signed in to Qobuz** (open its page once; with *Remember* ticked it renews the session by itself, see [Renewing an expired session](../README.md#renewing-an-expired-session)).
- DroppedNeedle with plugins (plugin API 2, DroppedNeedle 3 and later) and Python in its image, which the official image has.
- **One folder seen by both containers**: the download folder of QobuzDLX, also mounted in DroppedNeedle. This is how the files get from one to the other.
- DroppedNeedle able to reach QobuzDLX over the network (the same Docker network is enough).

## Setting it up

1. **Put both services side by side**, sharing the folder. [`plugins/droppedneedle/docker-compose.example.yml`](../plugins/droppedneedle/docker-compose.example.yml) is a complete example; the parts that matter are:

   ```yaml
   qobuzdlx:
     volumes:
       - ./music:/downloads
   droppedneedle:
     volumes:
       - ./plugins:/app/plugins          # plugins must survive a recreated container
       - ./music:/qobuzdlx-downloads     # the same folder
   ```

   Give both containers the same user (`PUID` and `PGID` for DroppedNeedle, `user:` for QobuzDLX): DroppedNeedle has to read the files, and may move them when it imports them.

2. **Copy the plugin** into DroppedNeedle's plugin folder, as `qobuzdlx`:

   ```bash
   mkdir -p plugins/qobuzdlx
   cp plugins/droppedneedle/plugin.py plugins/droppedneedle/plugin.toml plugins/qobuzdlx/
   ```

   (DroppedNeedle can also install a plugin from a GitHub address, but only when `plugin.toml` is at the root of the repository, which is not the case here. Copying the two files is the way.)

3. **Sign in to Qobuz in QobuzDLX** (`http://localhost:8080`), if it is not yet.

4. **Enable the plugin** in DroppedNeedle: *Settings, Plugins*, *QobuzDLX*, fill in [the settings](#the-settings), switch it on and save. The card shows its health: green when QobuzDLX answers and is signed in to Qobuz and the folder is there; otherwise the card says what is missing.

5. **Put it in the source list**: *Settings*, the download sources, where `plugin:qobuzdlx` now appears. Sources not listed are tried after the listed ones, so you can have it first, or as the fallback of another source.

6. Request an album in DroppedNeedle. It shows up in the queue of QobuzDLX with its title, goes through it like any other, and ends in DroppedNeedle's library.

## The settings

| Setting | Default | Meaning |
|---|---|---|
| QobuzDLX address | `http://qobuzdlx:8080` | Where DroppedNeedle reaches QobuzDLX. With both in one compose file, the service name works |
| QobuzDLX password | empty | The `ACCESS_PASSWORD` of QobuzDLX. Stored encrypted by DroppedNeedle. Leave empty if QobuzDLX has no password |
| Downloads folder | none, required | The download folder of QobuzDLX **as DroppedNeedle sees it**, for example `/qobuzdlx-downloads`. Only this folder is read |

## Tidying up

DroppedNeedle takes the music and fetches its own tags and cover, so QobuzDLX's `cover.jpg` (and the booklets, if you download them) would stay behind in an otherwise empty folder. Once the import is done, the plugin deletes them and then the folders left empty, up to but never including the downloads folder. It only does so when:

- the files were written while that album was downloading (like the music, they are found by time);
- they are a picture or a PDF (`.jpg`, `.jpeg`, `.png`, `.pdf`);
- no music is left in the folder: if the import failed and DroppedNeedle keeps the tracks to retry, the cover stays with them.

Anything else in the folder (a note you put there, another album) is left alone. This happens when the album is still in the queue of QobuzDLX; if you cleared it from there first, there is nothing to tell the plugin where to look, and the folder stays.

## How an album is chosen

DroppedNeedle asks for an artist and an album title (and sometimes a year and a track count). The plugin searches Qobuz with them and gives each result a score from 0 to 1:

- the share of the wanted artist and title words found in the result;
- minus 0.4 when the result carries a number of one or two digits or a numeral that was not asked for (`Silence 2` and `Silence 3` are not `Silence`), and 0.1 per other extra word, at most 0.2. Words that only say which edition it is (`Remastered`, `Deluxe`, `Edition`, `Anniversary`...), years (`2009`) and the version Qobuz puts in brackets (`Original Mix`) are not counted;
- minus 0.05 when the track count is known and differs (a deluxe edition against the standard one);
- minus 0.03 when the year is known and differs.

- **Albums with samples.** Qobuz offers only a 30-second sample of some tracks of some albums (the web player shows them as such), and those tracks cannot be downloaded. For the best three results that could be picked (a score of 0.5 or more), the plugin reads the tracks of the album in QobuzDLX. When some are samples, the score is held at **0.69** at most and the title says how many tracks can be had (`Miles Davis - Kind of Blue [4/5 tracks available]`). That puts it under DroppedNeedle's default cut-off for downloading by itself, so it is offered to a person, who sees the count and confirms, instead of arriving incomplete in the library. It costs one request per album looked into, and nothing when QobuzDLX cannot say.

DroppedNeedle then applies its own policy to the scores: by default it downloads by itself from 0.70, offers the result for a person to confirm from 0.50, and shows lower ones last with the reason. Those cut-offs are in DroppedNeedle's download policy settings. The plugin only ranks; it does not decide. If you changed the cut-off for downloading by itself to 0.69 or less, an incomplete album can be picked by itself again: leave it above that.

## Titles with `(Original Mix)`

Qobuz gives some releases (electronic music, mostly) a version on every track and on the album, `Original Mix`, which its web player shows and its Store does not. QobuzDLX writes it into the tags, the file names and the folders, so `Silence` becomes `Silence (Original Mix)` and DroppedNeedle 3.4.0 refuses the files with `wrong_album`: its check takes every word of the album tag that is not in the requested title (`original`, `mix`) as a sign of another album.

In QobuzDLX, *Settings, Tags*, **Leave "(Original Mix)" out of titles** removes exactly that version, from the tags and from the names. It is off by default, so nothing changes unless you switch it on. Every other version stays, because on a release with several versions of one song they are what tells the tracks apart: `Right Back (Extended Mix)`, `Right Back (Original Extended Mix)` and `Right Back (Anton Firtich Remix)` keep their names, and only a track that Qobuz calls `Right Back (Original Mix)` becomes `Right Back`.

## Limits

- **Albums only.** A request for a single track finds nothing in this source.
- **The quality is QobuzDLX's.** The plugin does not say whether a result is lossless: QobuzDLX decides by its own settings (and falls back as it does for you), and DroppedNeedle judges the files when they land.
- **It finds the files by time.** QobuzDLX goes through its queue one item at a time, so the plugin takes the audio files written between the start and the end of the album, never into the album that follows it in the queue, and never the unfinished tracks in the `.qobuzdlx-partial` folder. Two consequences:
  - Tracks **already in QobuzDLX's folder** (an album asked for again after a refused import, or cut short before) are not written again, so they have no date to find them by. For those, the plugin asks QobuzDLX for the titles of the album and takes the folder whose file names carry most of them (with or without the version). It needs the default `{tracknumber} - {tracktitle}`-style names: with templates that leave the title out of the file name, an album already there cannot be found and the download fails with `no new file found`.
  - Files you **changed by hand** (retagged, renamed) are found by their titles too, as long as the title is still in the name. Moving them elsewhere is not followed: for files you fixed yourself, put them in DroppedNeedle's import folder instead of asking the plugin for them.
  - Do not touch the files in the download folder while an album is running (copying other music in, touching dates).
- **It follows the queue of QobuzDLX.** If someone clears the finished items of QobuzDLX before DroppedNeedle has seen the album end, the album is reported lost and DroppedNeedle tries again elsewhere.
- QobuzDLX's own pacing applies: an album waits behind what is already queued, and behind a [rate-limit break](../README.md#the-anti-rate-limit-settings) if there is one. DroppedNeedle waits with it.

## Security

DroppedNeedle plugins are not sandboxed: a plugin runs as a program on the DroppedNeedle server. This one is two short files, `plugin.py` and `plugin.toml`; read them before you copy them. It talks only to the address you give it, with the password you give it, and writes nothing: it reads the file names in the download folder.

QobuzDLX is not changed, and the plugin enters it the way a browser does: it unlocks with the password, keeps the cookie in memory and sends it back. Your Qobuz account is never given to DroppedNeedle.

## When DroppedNeedle shows no good result

A release that fails DroppedNeedle's checks after its download is **quarantined for 7 days**: it no longer appears in the results of that album, whatever the plugin says, and the lower-scored ones that are left are shown as weak matches. If the right album has disappeared from the list after a failed attempt, open the **Downloads** page of DroppedNeedle, its quarantine list, and use *Delete & allow retry* on the entries of the plugin.

## Troubleshooting

| Symptom (card of the plugin) | Likely cause |
|---|---|
| `QobuzDLX is unreachable at ...` | Wrong address, or the containers do not share a network. Try `docker exec droppedneedle` and `curl http://qobuzdlx:8080/healthz` |
| `QobuzDLX is locked` / `refused the password` | The password setting is empty or not the `ACCESS_PASSWORD` |
| `QobuzDLX is not signed in to Qobuz` | Open QobuzDLX in a browser and sign in |
| `... is not a folder this plugin can see` | The volume is not mounted in DroppedNeedle, or the path in the settings differs from the mount |
| The album is queued in QobuzDLX but DroppedNeedle never imports it | DroppedNeedle cannot read the files: same user for both containers, same folder mounted. The DroppedNeedle log says what the importer refused |
| `no new file found` in the log | Neither the files written for this album nor a folder carrying its titles were found: the names have no track titles, or the files were moved, see [Limits](#limits) |
| Never picked by itself | Its score is under DroppedNeedle's cut-off: look at the result in a manual search, and at the title Qobuz gives the album |

The log of DroppedNeedle tags the plugin's lines with `plugin=qobuzdlx`.

## Developing it

The tests run the plugin against a fake QobuzDLX server, with a small stand-in for the module DroppedNeedle provides; they need only Python 3.11:

```bash
python -m unittest discover -s plugins/droppedneedle/tests
```

The protocol and the capabilities are described in DroppedNeedle's [PLUGINS.md](https://github.com/DroppedNeedle/DroppedNeedle/blob/main/PLUGINS.md).
