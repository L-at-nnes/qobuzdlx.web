"""QobuzDLX as a download source for DroppedNeedle.

Two capabilities, in "folder mode" (the plugin reports no file names up front):

* ``indexer``: looks an album up in the Qobuz catalogue through the API of a QobuzDLX server
  and scores each result against what DroppedNeedle asked for.
* ``download_client``: queues the chosen album in QobuzDLX, follows it, and, once it is done, tells
  DroppedNeedle which files it wrote.

The plugin only talks to the public HTTP API of QobuzDLX. Nothing in QobuzDLX changes.
"""

import asyncio
import json
import os
import re
import time
from pathlib import Path

from droppedneedle_plugin import (
    DownloadFailure,
    DownloadMaterialization,
    DownloadTaskStatus,
    EnqueueRequest,
    IndexerResult,
    PluginSearchResult,
    ServiceStatus,
    TaskHandle,
)

DEFAULT_URL = "http://qobuzdlx:8080"
COOKIE = "qbdlx_access"
ALBUM_PREFIX = "https://play.qobuz.com/album/"
AUDIO_EXTENSIONS = {".flac", ".mp3", ".m4a", ".aac", ".ogg", ".opus", ".wav"}
# What QobuzDLX leaves next to the music (the cover, the booklets): swept once the music is gone
LEFTOVER_EXTENSIONS = {".jpg", ".jpeg", ".png", ".pdf"}

# QobuzDLX goes through its queue one item at a time, so the files of an album are the ones written
# between its start and its end, and before the next album started. Its timestamps are whole seconds,
# so a file is placed by the whole second it was written in.

# How much of the queue is read to find an album: the running item is always in it.
QUEUE_PENDING = 500
QUEUE_FINISHED = 200

SEARCH_LIMIT = 10

# An album with tracks Qobuz only offers as 30-second samples is never downloaded by itself: its score
# is held under the default cut-off of DroppedNeedle for downloading without asking (0.70), so that a
# person is offered it and confirms. Only the best results that could be picked are looked into, since
# each costs a request.
INCOMPLETE_SCORE_CAP = 0.69
CHECKED_MIN_SCORE = 0.5
CHECKED_RESULTS = 3


_ROMAN = re.compile(r"(xc|xl|l?x{0,3})(ix|iv|v?i{0,3})")


def _plain(text: str) -> str:
    """A title as letters and digits only, to compare it with a file name."""
    return re.sub(r"[\W_]+", "", (text or "").casefold())


def _words(text: str) -> set:
    return {word for word in re.split(r"[\W_]+", (text or "").casefold()) if word}


# What says "the same album, another edition": never held against a result
EDITIONS = {
    "remastered", "remaster", "remasterise", "remasterisé", "deluxe", "edition", "édition", "expanded",
    "anniversary", "version", "bonus", "tracks", "track", "mix", "mono", "stereo", "original", "special",
    "reissue", "super", "limited", "collector", "collectors", "explicit", "clean", "live", "ep", "lp",
    "the", "a", "an", "of", "and", "feat", "featuring", "ft", "with",
}


def _sequels(words: set) -> set:
    """The words that number a release: 2, 3, ii, iii, vol, part... A year (2009) is not a number of
    a sequel."""
    return {
        w
        for w in words
        if (w.isdigit() and len(w) <= 2) or (w and _ROMAN.fullmatch(w)) or w in {"vol", "volume", "part", "pt"}
    }


class QobuzdlxError(Exception):
    """QobuzDLX refused, or could not be reached."""


class QobuzdlxPlugin:
    def __init__(self, context):
        self.ctx = context
        self._cookie = ""

    # -- settings --

    def _base(self) -> str:
        url = (self.ctx.settings.get("qobuzdlx_url") or DEFAULT_URL).strip().rstrip("/")
        return url

    def _password(self) -> str:
        return self.ctx.settings.get("password") or ""

    def _downloads_dir(self) -> Path | None:
        raw = (self.ctx.settings.get("downloads_dir") or "").strip()
        return Path(raw) if raw else None

    def is_configured(self) -> bool:
        return self._downloads_dir() is not None

    # -- talking to QobuzDLX --

    async def _send(self, method: str, path: str, **kwargs):
        headers = {"Cookie": f"{COOKIE}={self._cookie}"} if self._cookie else {}
        timeout = kwargs.pop("timeout", 30.0)
        try:
            response = await self.ctx.http.request(
                method, f"{self._base()}{path}", headers=headers, timeout=timeout, **kwargs
            )
        except Exception as exc:  # noqa: BLE001 - a refused connection, a timeout, a bad address
            raise QobuzdlxError(f"QobuzDLX is unreachable at {self._base()}: {exc}") from exc
        self._keep_cookie(response)
        return response

    def _keep_cookie(self, response) -> None:
        """Remembers the token QobuzDLX hands out when the password is right, or renews."""
        for name, value in response.headers.items():
            if name.lower() != "set-cookie":
                continue
            first = value.split(";", 1)[0]
            key, _, token = first.partition("=")
            if key.strip() == COOKIE and token:
                self._cookie = token.strip()

    async def _unlock(self) -> None:
        password = self._password()
        if not password:
            raise QobuzdlxError("QobuzDLX is locked: set the password in the settings of the plugin")
        response = await self._send("POST", "/api/access/unlock", json={"password": password})
        if response.status_code != 200 or not self._cookie:
            raise QobuzdlxError(f"QobuzDLX refused the password (HTTP {response.status_code})")

    async def _call(self, method: str, path: str, **kwargs):
        """One request to the API, unlocking first when QobuzDLX asks for it."""
        response = await self._send(method, f"/api{path}", **kwargs)
        if response.status_code == 401 and self._error_code(response) == "locked":
            await self._unlock()
            response = await self._send(method, f"/api{path}", **kwargs)
        if response.status_code >= 400:
            raise QobuzdlxError(self._explain(response))
        return response

    @staticmethod
    def _body(response) -> dict:
        try:
            body = response.json()
        except ValueError:
            return {}
        return body if isinstance(body, dict) else {}

    def _error_code(self, response) -> str:
        return str(self._body(response).get("error") or "")

    def _explain(self, response) -> str:
        message = self._body(response).get("message")
        return f"QobuzDLX answered HTTP {response.status_code}" + (f": {message}" if message else "")

    # -- health --

    async def health_check(self) -> ServiceStatus:
        if not self.is_configured():
            return ServiceStatus(status="error", message="the downloads folder is not set")
        try:
            session = (await self._call("GET", "/session", timeout=10.0)).json()
        except QobuzdlxError as exc:
            return ServiceStatus(status="error", message=str(exc))
        if not session.get("signed_in"):
            return ServiceStatus(
                status="error", message="QobuzDLX is not signed in to Qobuz: sign in from its own page"
            )
        directory = self._downloads_dir()
        if not directory.is_dir():
            return ServiceStatus(status="error", message=f"{directory} is not a folder this plugin can see")
        return ServiceStatus(status="ok")

    # -- indexer --

    async def search_album(
        self,
        artist_name: str,
        album_title: str,
        year: int | None = None,
        track_count: int | None = None,
        *,
        timeout: float = 30.0,
    ) -> list[IndexerResult]:
        if not self.is_configured():
            return []
        query = f"{artist_name or ''} {album_title or ''}".strip()
        if not query:
            return []
        try:
            response = await self._call(
                "GET", "/search/albums", params={"q": query, "limit": SEARCH_LIMIT}, timeout=timeout
            )
            albums = response.json().get("items", [])
        except (QobuzdlxError, ValueError) as exc:
            self.ctx.logger.warning("search failed: %s", exc)
            return []

        found = []
        for album in albums:
            url = album.get("url") or ""
            if not url.startswith(ALBUM_PREFIX):
                continue
            shown = f"{album.get('artist', '')} - {album.get('title', '')}"
            if album.get("version"):
                shown += f" ({album['version']})"
            score = self._score(album, artist_name, album_title, year, track_count)
            found.append({"album": album, "url": url, "shown": shown, "score": score})

        await self._hold_back_incomplete(found)

        results = []
        for entry in found:
            album = entry["album"]
            payload = json.dumps(
                {
                    "url": entry["url"],
                    "label": entry["shown"],
                    "sub_label": album.get("artist") or None,
                    "thumbnail": album.get("thumbnail") or None,
                }
            )
            results.append(
                IndexerResult(
                    source="plugin:qobuzdlx",
                    plugin=PluginSearchResult(title=entry["title"], score=entry["score"], payload=payload),
                )
            )
        return results

    async def _hold_back_incomplete(self, found: list) -> None:
        """Marks the best results that Qobuz only partly offers, and keeps them from being picked alone.

        The search of QobuzDLX does not say which tracks are samples; the tracks of an album do. The
        score of an incomplete album is capped, and its title says how many tracks can be had, which is
        what DroppedNeedle shows when it asks a person to confirm.
        """
        for entry in found:
            entry["title"] = entry["shown"]
        best = sorted(
            (entry for entry in found if entry["score"] >= CHECKED_MIN_SCORE),
            key=lambda entry: entry["score"],
            reverse=True,
        )[:CHECKED_RESULTS]
        counts = await asyncio.gather(*(self._available_tracks(entry["url"]) for entry in best))
        for entry, count in zip(best, counts):
            if count is None:
                continue
            available, total = count
            if available < total:
                entry["score"] = min(entry["score"], INCOMPLETE_SCORE_CAP)
                entry["title"] = f"{entry['shown']} [{available}/{total} tracks available]"

    async def _available_tracks(self, url: str) -> tuple[int, int] | None:
        """(tracks that can be downloaded, tracks) of an album, or None when it could not be read."""
        album_id = url.removeprefix(ALBUM_PREFIX)
        try:
            tracks = (await self._call("GET", f"/albums/{album_id}/tracks", timeout=20.0)).json()
        except (QobuzdlxError, ValueError):
            return None
        if not isinstance(tracks, list) or not tracks:
            return None
        # An answer that does not say (an older QobuzDLX) says nothing against the track
        available = sum(1 for track in tracks if isinstance(track, dict) and track.get("streamable", True))
        return available, len(tracks)

    async def search_track(self, *args, **kwargs) -> list[IndexerResult]:
        return []

    def _score(self, album: dict, artist: str, title: str, year, track_count) -> float:
        shown = f"{album.get('artist', '')} {album.get('title', '')}"
        score = self.ctx.scoring.album_match(artist or "", title or "", shown)
        # "Silence 2" holds every word of "Silence": a result with words that were not asked for is
        # another release. Numbers and numerals (a sequel) weigh more than the other words
        extra = _words(shown) - _words(f"{artist} {title}") - EDITIONS
        score -= 0.4 if _sequels(extra) else 0.1 * min(len(extra), 2)
        # Editions of one album look alike: the track count and the year tell them apart
        wanted_count, count = track_count or 0, album.get("tracks_count") or 0
        if wanted_count and count and wanted_count != count:
            score -= 0.05
        released = (album.get("release_date") or "")[:4]
        if year and released and str(year) != released:
            score -= 0.03
        return round(max(0.0, min(1.0, score)), 4)

    # -- download client --

    @staticmethod
    def _wanted(payload: str) -> dict:
        try:
            wanted = json.loads(payload)
        except (TypeError, ValueError):
            wanted = None
        return wanted if isinstance(wanted, dict) else {"url": payload}

    async def enqueue(self, request: EnqueueRequest) -> TaskHandle:
        wanted = self._wanted(request.payload)
        url = wanted.get("url") or ""
        if not url.startswith(ALBUM_PREFIX):
            raise DownloadFailure("this result is not a Qobuz album", fault="source")
        item = {key: wanted[key] for key in ("url", "label", "sub_label", "thumbnail") if wanted.get(key)}
        try:
            counts = (await self._call("POST", "/downloads", json={"items": [item]})).json()
        except QobuzdlxError as exc:
            raise DownloadFailure(str(exc), fault="local") from exc
        if counts.get("invalid"):
            raise DownloadFailure(f"QobuzDLX does not accept {url}", fault="source")
        return TaskHandle(
            source=request.source,
            job_name=request.job_name or f"droppedneedle-{request.task_id}",
            plugin_token=request.payload,
        )

    async def _item(self, handle: TaskHandle) -> dict | None:
        """The queue entry of an album, or None when QobuzDLX no longer holds it."""
        url = self._wanted(handle.plugin_token).get("url")
        response = await self._call(
            "GET", "/downloads", params={"pending": QUEUE_PENDING, "finished": QUEUE_FINISHED}
        )
        queue = response.json().get("queue", [])
        item = next((item for item in queue if item.get("url") == url), None)
        if item is not None and item.get("started_at") is not None:
            # What the album before the next one wrote ends where the next one starts
            later = [o["started_at"] for o in queue if (o.get("started_at") or 0) > item["started_at"]]
            item["next_started_at"] = min(later, default=None)
        return item

    async def get_status(self, handle: TaskHandle) -> DownloadTaskStatus:
        task_id = (handle.job_name or "").removeprefix("droppedneedle-")
        try:
            item = await self._item(handle)
        except QobuzdlxError as exc:
            raise DownloadFailure(str(exc), fault="local") from exc
        if item is None:
            raise DownloadFailure("the album is no longer in the QobuzDLX queue", fault="local")

        written = item.get("downloaded", 0) + item.get("skipped", 0) + item.get("already_there", 0)
        status = DownloadTaskStatus(
            task_id=task_id,
            files_completed=written,
            files_failed=len(item.get("failures") or []),
            bytes_downloaded=item.get("bytes", 0),
            has_active_transfer=item.get("status") == "running",
        )
        match item.get("status"):
            case "pending":
                status.status = "queued"
            case "running":
                status.status = "downloading"
            case "completed":
                status.status = "completed"
                status.files_total = written
                status.bytes_total = item.get("bytes", 0)
                status.progress_percent = 100.0
                status.succeeded_filenames = [path.name for path in await self._files(item)]
            case _:
                status.status = "failed"
                status.error = item.get("error") or f"QobuzDLX ended it as {item.get('status')}"
        return status

    async def inspect_materialization(self, handle: TaskHandle) -> DownloadMaterialization:
        directory = self._downloads_dir()
        healthy = directory is not None and directory.is_dir()
        try:
            item = await self._item(handle)
        except QobuzdlxError:
            item = None
        if item is None:
            return DownloadMaterialization(state="missing", mount_healthy=healthy)
        match item.get("status"):
            case "pending" | "running":
                return DownloadMaterialization(state="active", mount_healthy=healthy)
            case "completed":
                files = await self._files(item)
                if not files:
                    # Nothing new was written: the album was already in the folder of QobuzDLX
                    self.ctx.logger.warning("%s: no new file found", item.get("label"))
                    return DownloadMaterialization(state="failed", mount_healthy=healthy)
                workspace = os.path.commonpath([path.parent for path in files])
                self.ctx.logger.info(
                    "%s: handing %d of %d files from %s: %s",
                    item.get("label"),
                    len(files),
                    (item.get("downloaded") or 0) + (item.get("already_there") or 0),
                    workspace,
                    ", ".join(sorted({path.parent.name for path in files})),
                )
                return DownloadMaterialization(
                    state="completed",
                    workspace_path=workspace,
                    file_paths=[str(path) for path in files],
                    mount_healthy=healthy,
                )
            case _:
                return DownloadMaterialization(state="failed", mount_healthy=healthy)

    @staticmethod
    def _window(item: dict) -> tuple[int, int] | None:
        """The whole seconds in which QobuzDLX wrote this album: from its start to its end, and never
        into the album that came next."""
        started = item.get("started_at")
        if started is None:
            return None
        until = int(item.get("finished_at") or time.time())
        following = item.get("next_started_at")
        return started, min(until, following) if following else until

    async def _files(self, item: dict) -> list[Path]:
        """The audio files QobuzDLX wrote while it was on this item."""
        directory, window = self._downloads_dir(), self._window(item)
        if directory is None or window is None:
            return []
        files = await asyncio.to_thread(self._scan, directory, *window)
        # More files than the album wrote: the first ones are the end of the album before it
        wrote = item.get("downloaded") or 0
        if 0 < wrote < len(files):
            files = files[-wrote:]
        # Fewer than the album has: QobuzDLX left alone the tracks that were already in its folder
        # (an album asked for again, one that was cut short before), which were written earlier
        if len(files) < wrote + (item.get("already_there") or 0):
            known = await self._known_files(item, directory)
            if len(known) > len(files):
                return known
        return files

    async def _known_files(self, item: dict, directory: Path) -> list[Path]:
        """The files of the album already in the folder, found by the titles of its tracks."""
        album = item.get("url", "").removeprefix(ALBUM_PREFIX)
        try:
            tracks = (await self._call("GET", f"/albums/{album}/tracks")).json()
        except (QobuzdlxError, ValueError) as exc:
            self.ctx.logger.warning("could not list the tracks of %s: %s", item.get("label"), exc)
            return []
        wanted = []
        for track in tracks:
            title, version = track.get("title") or "", track.get("version") or ""
            # With the version in the name, or without it (the option of QobuzDLX that leaves it out)
            wanted.append({_plain(f"{title} ({version})") if version else "", _plain(title)} - {""})
        return await asyncio.to_thread(self._find_by_names, directory, wanted)

    @staticmethod
    def _find_by_names(directory: Path, wanted: list[set]) -> list[Path]:
        """The folder whose audio files carry the most titles of the album, with those files. A folder
        has to hold most of the album, or it is another one that shares a title."""
        folders: dict[Path, dict[int, Path]] = {}
        for folder, subfolders, names in os.walk(directory):
            subfolders[:] = [name for name in subfolders if not name.startswith(".")]
            for name in sorted(names):
                path = Path(folder, name)
                if path.suffix.lower() not in AUDIO_EXTENSIONS:
                    continue
                stem = _plain(path.stem)
                for index, titles in enumerate(wanted):
                    if any(title and title in stem for title in titles):
                        folders.setdefault(path.parent, {}).setdefault(index, path)
                        break
        if not folders:
            return []
        best = max(folders, key=lambda folder: len(folders[folder]))
        if len(folders[best]) * 5 < len(wanted) * 3:
            return []
        found = dict(folders[best])
        if len(found) < len(wanted):
            # A disc of its own in each folder: the others of the same parent complete the album
            for folder, matched in folders.items():
                if folder != best and folder.parent == best.parent:
                    found.update({index: path for index, path in matched.items() if index not in found})
        return sorted(found.values())

    @staticmethod
    def _scan(directory: Path, since: int, until: int) -> list[Path]:
        """The audio files written in the window, oldest first. Not what QobuzDLX is still writing:
        the folders that start with a dot (`.qobuzdlx-partial`) hold unfinished tracks."""
        found = []
        for folder, subfolders, names in os.walk(directory):
            subfolders[:] = [name for name in subfolders if not name.startswith(".")]
            for name in names:
                path = Path(folder, name)
                if path.suffix.lower() not in AUDIO_EXTENSIONS:
                    continue
                try:
                    written = path.stat().st_mtime
                except OSError:
                    continue
                if since <= int(written) <= until:
                    found.append((written, path))
        return [path for _, path in sorted(found)]

    async def abort(self, handle: TaskHandle) -> bool:
        try:
            item = await self._item(handle)
            if item is None:
                return False
            if item.get("status") == "running":
                await self._call("POST", "/downloads/cancel")
            await self._call("DELETE", f"/downloads/{item['id']}")
        except QobuzdlxError as exc:
            self.ctx.logger.warning("abort failed: %s", exc)
            return False
        return True

    async def discard_client_artifacts(self, handle: TaskHandle) -> bool:
        """Once DroppedNeedle is done with an album: sweeps what QobuzDLX left of it and forgets it.

        DroppedNeedle takes the music and fetches its own cover, which leaves QobuzDLX's `cover.jpg`
        (and booklets) alone in a folder.
        """
        try:
            item = await self._item(handle)
            if item is None or item.get("status") in ("pending", "running"):
                return False
            if item.get("status") == "completed":
                await self._sweep(item)
            await self._call("DELETE", f"/downloads/{item['id']}")
        except QobuzdlxError as exc:
            self.ctx.logger.warning("discard failed: %s", exc)
            return False
        return True

    async def _sweep(self, item: dict) -> None:
        directory, window = self._downloads_dir(), self._window(item)
        if directory is None or window is None:
            return
        try:
            await asyncio.to_thread(self._sweep_leftovers, directory, *window)
        except OSError as exc:
            self.ctx.logger.warning("could not sweep %s: %s", item.get("label"), exc)

    @staticmethod
    def _sweep_leftovers(directory: Path, since: int, until: int) -> None:
        """Deletes the covers and booklets written in the window from the folders that no longer
        hold any music, then the folders that are empty. Never the downloads folder itself."""
        root = directory.resolve()
        for folder, subfolders, names in os.walk(root):
            subfolders[:] = [name for name in subfolders if not name.startswith(".")]
            leftovers = []
            for name in names:
                path = Path(folder, name)
                if path.suffix.lower() in LEFTOVER_EXTENSIONS and not path.is_symlink():
                    try:
                        if since <= int(path.stat().st_mtime) <= until:
                            leftovers.append(path)
                    except OSError:
                        continue
            if not leftovers or QobuzdlxPlugin._holds_music(Path(folder)):
                continue
            for path in leftovers:
                path.unlink(missing_ok=True)
            current = Path(folder)
            while current != root and root in current.parents:
                try:
                    current.rmdir()
                except OSError:
                    break  # not empty: something else is in it
                current = current.parent

    @staticmethod
    def _holds_music(folder: Path) -> bool:
        return any(
            Path(name).suffix.lower() in AUDIO_EXTENSIONS for _, _, names in os.walk(folder) for name in names
        )
