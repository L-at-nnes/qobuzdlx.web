"""Tests of the plugin against a fake QobuzDLX server. Run: python -m unittest discover -s tests"""

import asyncio
import json
import os
import sys
import tempfile
import threading
import time
import unittest
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path[:0] = [str(HERE), str(HERE.parent)]
# Under DroppedNeedle the real module is on the path; here, the stand-in next to this file

from droppedneedle_plugin import Context, DownloadFailure, EnqueueRequest, TaskHandle  # noqa: E402
from plugin import QobuzdlxPlugin  # noqa: E402

TOKEN = "good-token"
ALBUM = {
    "id": "abc", "url": "https://play.qobuz.com/album/abc", "title": "Kind of Blue", "version": None,
    "artist": "Miles Davis", "release_date": "1959-08-17", "tracks_count": 5, "thumbnail": "t.jpg",
}
DELUXE = dict(ALBUM, id="def", url="https://play.qobuz.com/album/def", version="Deluxe", tracks_count=9)


class Fake(BaseHTTPRequestHandler):
    """What QobuzDLX answers. The state is shared through the server."""

    def log_message(self, *args):
        pass

    def _send(self, status, body=None, cookie=None):
        data = json.dumps(body).encode() if body is not None else b""
        self.send_response(status)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(data)))
        if cookie:
            self.send_header("Set-Cookie", f"qbdlx_access={cookie}; Path=/; HttpOnly")
        self.end_headers()
        self.wfile.write(data)

    def _body(self):
        length = int(self.headers.get("Content-Length") or 0)
        return json.loads(self.rfile.read(length)) if length else None

    def _locked(self):
        state = self.server.state
        if state["password"] and f"qbdlx_access={TOKEN}" not in (self.headers.get("Cookie") or ""):
            self._send(401, {"error": "locked", "message": "the application is locked"})
            return True
        return False

    def do_POST(self):
        state, path, body = self.server.state, self.path.split("?")[0], self._body()
        if path == "/api/access/unlock":
            if body.get("password") == state["password"]:
                return self._send(200, {"redirect": "/"}, cookie=TOKEN)
            return self._send(401, {"error": "wrong_password", "message": "wrong password"})
        if self._locked():
            return
        if path == "/api/downloads":
            state["posted"].append(body)
            invalid = sum(not i["url"].startswith("https://play.qobuz.com/") for i in body["items"])
            if not invalid:
                state["queue"] = [dict(i, id="item1", status="pending", kind="album") for i in body["items"]]
            return self._send(200, {"added": 1 - invalid, "requeued": 0, "duplicates": 0, "invalid": invalid})
        if path == "/api/downloads/cancel":
            state["cancelled"] = True
            return self._send(204)
        self._send(404, {"error": "not_found", "message": "no"})

    def do_GET(self):
        state, path = self.server.state, self.path.split("?")[0]
        if self._locked():
            return
        if path == "/api/session":
            return self._send(200, {"signed_in": state["signed_in"]})
        if path == "/api/search/albums":
            return self._send(200, {"total": 2, "offset": 0, "items": [DELUXE, ALBUM]})
        if path == "/api/downloads":
            return self._send(200, {"queue": state["queue"]})
        if path == "/api/albums/abc/tracks":
            return self._send(200, state.get("tracks", []))
        self._send(404, {"error": "not_found", "message": "no"})

    def do_DELETE(self):
        state = self.server.state
        if self._locked():
            return
        state["queue"] = [i for i in state["queue"] if i["id"] != self.path.rsplit("/", 1)[1]]
        self._send(204)


def run(coroutine):
    return asyncio.run(coroutine)


class PluginTests(unittest.TestCase):
    def setUp(self):
        self.server = ThreadingHTTPServer(("127.0.0.1", 0), Fake)
        self.server.state = {"password": "secret", "signed_in": True, "queue": [], "posted": [], "cancelled": False}
        threading.Thread(target=self.server.serve_forever, daemon=True).start()
        self.addCleanup(self.server.server_close)
        self.addCleanup(self.server.shutdown)
        self.folder = tempfile.TemporaryDirectory()
        self.addCleanup(self.folder.cleanup)
        self.downloads = Path(self.folder.name)
        self.settings = {
            "qobuzdlx_url": f"http://127.0.0.1:{self.server.server_port}",
            "password": "secret",
            "downloads_dir": str(self.downloads),
        }
        self.plugin = QobuzdlxPlugin(Context(self.settings, self.downloads))

    def queue(self, **item):
        self.server.state["queue"] = [dict({"id": "item1", "url": ALBUM["url"], "status": "pending"}, **item)]

    def handle(self):
        return TaskHandle(source="plugin:qobuzdlx", job_name="droppedneedle-t1", plugin_token=ALBUM["url"])

    def write(self, relative, mtime):
        path = self.downloads / relative
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(b"x")
        os.utime(path, (mtime, mtime))
        return path

    # health

    def test_health_is_ok_when_signed_in_and_the_folder_is_there(self):
        self.assertEqual(run(self.plugin.health_check()).status, "ok")

    def test_health_says_when_qobuz_is_not_signed_in(self):
        self.server.state["signed_in"] = False
        status = run(self.plugin.health_check())
        self.assertEqual(status.status, "error")
        self.assertIn("not signed in", status.message)

    def test_health_says_when_the_password_is_wrong(self):
        self.settings["password"] = "nope"
        status = run(self.plugin.health_check())
        self.assertEqual(status.status, "error")
        self.assertIn("password", status.message)

    def test_health_says_when_the_server_is_unreachable(self):
        self.settings["qobuzdlx_url"] = "http://127.0.0.1:9"
        self.assertIn("unreachable", run(self.plugin.health_check()).message)

    def test_it_is_not_configured_without_a_downloads_folder(self):
        self.settings["downloads_dir"] = ""
        self.assertFalse(self.plugin.is_configured())
        self.assertEqual(run(self.plugin.search_album("Miles Davis", "Kind of Blue")), [])

    # indexer

    def test_a_search_scores_each_album_and_the_exact_one_wins(self):
        results = run(self.plugin.search_album("Miles Davis", "Kind of Blue", 1959, 5))
        by_title = {r.plugin.title: r.plugin.score for r in results}
        self.assertEqual(by_title["Miles Davis - Kind of Blue"], 1.0)
        self.assertLess(by_title["Miles Davis - Kind of Blue (Deluxe)"], 1.0)
        self.assertEqual({r.source for r in results}, {"plugin:qobuzdlx"})
        self.assertEqual(json.loads(results[1].plugin.payload)["url"], ALBUM["url"])

    def test_an_album_with_samples_is_offered_for_confirmation_not_downloaded_by_itself(self):
        self.server.state["tracks"] = [{"streamable": True}] * 4 + [{"streamable": False}]
        results = run(self.plugin.search_album("Miles Davis", "Kind of Blue", 1959, 5))
        exact = next(r.plugin for r in results if json.loads(r.plugin.payload)["url"] == ALBUM["url"])
        self.assertEqual(exact.score, 0.69)
        self.assertEqual(exact.title, "Miles Davis - Kind of Blue [4/5 tracks available]")
        # The label sent to QobuzDLX stays the plain name of the album
        self.assertEqual(json.loads(exact.payload)["label"], "Miles Davis - Kind of Blue")

    def test_a_complete_album_keeps_its_score_and_its_title(self):
        self.server.state["tracks"] = [{"streamable": True}] * 5
        results = run(self.plugin.search_album("Miles Davis", "Kind of Blue", 1959, 5))
        by_title = {r.plugin.title: r.plugin.score for r in results}
        self.assertEqual(by_title["Miles Davis - Kind of Blue"], 1.0)

    def test_a_server_that_does_not_say_which_tracks_are_samples_changes_nothing(self):
        self.server.state["tracks"] = [{"title": "So What"}] * 5
        results = run(self.plugin.search_album("Miles Davis", "Kind of Blue", 1959, 5))
        by_title = {r.plugin.title: r.plugin.score for r in results}
        self.assertEqual(by_title["Miles Davis - Kind of Blue"], 1.0)

    def test_a_search_that_fails_finds_nothing(self):
        self.settings["qobuzdlx_url"] = "http://127.0.0.1:9"
        self.assertEqual(run(self.plugin.search_album("Miles Davis", "Kind of Blue")), [])

    def test_a_sequel_never_scores_as_high_as_the_album_asked_for(self):
        silence = dict(ALBUM, title="Silence", artist="E-Mantra", version="Original Mix")
        for title in ("Silence 2", "Silence 3", "Silence II", "Silence Vol. 2"):
            sequel = dict(silence, title=title, version=None)
            self.assertLess(self.plugin._score(sequel, "E-Mantra", "Silence", None, None), 0.7, title)
        self.assertEqual(self.plugin._score(silence, "E-Mantra", "Silence", None, None), 1.0)

    def test_an_edition_of_the_album_asked_for_still_matches_by_itself(self):
        for artist, wanted, title in (
            ("The Beatles", "Abbey Road", "Abbey Road (Remastered 2009)"),
            ("Miles Davis", "Kind of Blue", "Kind of Blue (Legacy Edition)"),
            ("Daft Punk", "Random Access Memories", "Random Access Memories (10th Anniversary Edition)"),
            ("AC/DC", "Back in Black", "Back in Black (Deluxe Edition)"),
            ("Pink Floyd", "The Wall", "The Wall (2011 Remastered)"),
        ):
            album = dict(ALBUM, artist=artist, title=title, version=None)
            self.assertGreaterEqual(self.plugin._score(album, artist, wanted, None, None), 0.7, title)

    def test_other_extra_words_cost_a_little_but_not_a_sequel(self):
        deluxe = dict(ALBUM, title="Kind of Blue Sessions", version=None)
        score = self.plugin._score(deluxe, "Miles Davis", "Kind of Blue", None, None)
        self.assertTrue(0.7 <= score < 1.0, score)
        civic = dict(ALBUM, title="Kind of Blue Civic", version=None)
        self.assertGreaterEqual(self.plugin._score(civic, "Miles Davis", "Kind of Blue", None, None), 0.7)

    # download client

    def test_enqueue_queues_the_album_with_its_label(self):
        payload = run(self.plugin.search_album("Miles Davis", "Kind of Blue"))[1].plugin.payload
        handle = run(self.plugin.enqueue(EnqueueRequest(task_id="t1", source="plugin:qobuzdlx", payload=payload)))
        posted = self.server.state["posted"][0]["items"][0]
        self.assertEqual(posted["url"], ALBUM["url"])
        self.assertEqual(posted["label"], "Miles Davis - Kind of Blue")
        self.assertEqual(handle.job_name, "droppedneedle-t1")

    def test_enqueue_refuses_what_is_not_a_qobuz_album(self):
        with self.assertRaises(DownloadFailure) as caught:
            run(self.plugin.enqueue(EnqueueRequest(task_id="t1", source="s", payload="https://example.com/x")))
        self.assertEqual(caught.exception.fault, "source")

    def test_enqueue_is_a_local_failure_when_qobuzdlx_is_down(self):
        self.settings["qobuzdlx_url"] = "http://127.0.0.1:9"
        with self.assertRaises(DownloadFailure) as caught:
            run(self.plugin.enqueue(EnqueueRequest(task_id="t1", source="s", payload=ALBUM["url"])))
        self.assertEqual(caught.exception.fault, "local")

    def test_the_status_follows_the_item(self):
        for qobuz, wanted in (("pending", "queued"), ("running", "downloading"), ("failed", "failed")):
            self.queue(status=qobuz, error="disk full")
            self.assertEqual(run(self.plugin.get_status(self.handle())).status, wanted)

    def test_the_status_of_a_failed_item_carries_the_reason(self):
        self.queue(status="failed", error="subscription ended")
        self.assertEqual(run(self.plugin.get_status(self.handle())).error, "subscription ended")

    def test_the_status_of_an_item_gone_from_the_queue_is_a_local_failure(self):
        self.server.state["queue"] = []
        with self.assertRaises(DownloadFailure) as caught:
            run(self.plugin.get_status(self.handle()))
        self.assertEqual(caught.exception.fault, "local")

    def test_a_finished_album_is_the_audio_written_while_it_ran(self):
        start = int(time.time()) - 100
        before = self.write("Old/Album/01.flac", start - 50)
        first = self.write("Miles Davis/Kind of Blue/01.flac", start + 10)
        second = self.write("Miles Davis/Kind of Blue/02.flac", start + 20)
        self.write("Miles Davis/Kind of Blue/cover.jpg", start + 10)
        after = self.write("Next/Album/01.flac", start + 60)
        self.queue(status="completed", started_at=start, finished_at=start + 30, downloaded=2)

        status = run(self.plugin.get_status(self.handle()))
        done = run(self.plugin.inspect_materialization(self.handle()))

        self.assertEqual(status.status, "completed")
        self.assertEqual(status.succeeded_filenames, ["01.flac", "02.flac"])
        self.assertEqual(done.state, "completed")
        self.assertEqual(done.file_paths, [str(first), str(second)])
        self.assertEqual(Path(done.workspace_path), first.parent)
        self.assertNotIn(str(before), done.file_paths)
        self.assertNotIn(str(after), done.file_paths)

    def test_the_tracks_still_being_written_are_not_the_album(self):
        start = int(time.time()) - 100
        done = self.write("Miles Davis/Kind of Blue/01.flac", start + 10)
        self.write(".qobuzdlx-partial/qbdlx_downloading-1-6.flac", start + 30)
        self.finished(start)
        self.assertEqual(run(self.plugin.inspect_materialization(self.handle())).file_paths, [str(done)])

    def test_the_album_that_follows_is_not_claimed(self):
        start = int(time.time()) - 100
        mine = self.write("Silence 2/01.flac", start + 10)
        next_one = self.write("Silence 3/01.flac", start + 31)
        self.server.state["queue"] = [
            {"id": "item1", "url": ALBUM["url"], "status": "completed", "started_at": start, "finished_at": start + 31, "downloaded": 1},
            {"id": "item2", "url": "https://play.qobuz.com/album/zzz", "status": "running", "started_at": start + 30},
        ]
        done = run(self.plugin.inspect_materialization(self.handle()))
        self.assertEqual(done.file_paths, [str(mine)])
        self.assertNotIn(str(next_one), done.file_paths)

    def test_a_file_of_the_album_before_is_dropped_when_there_are_too_many(self):
        start = int(time.time()) - 100
        self.write("Before/01.flac", start)
        mine = self.write("Mine/01.flac", start + 10)
        self.queue(status="completed", started_at=start, finished_at=start + 30, downloaded=1)
        self.assertEqual(run(self.plugin.inspect_materialization(self.handle())).file_paths, [str(mine)])

    TRACKS = [
        {"title": "Silence", "version": "Original Mix", "number": 1},
        {"title": "Hymn", "version": "Original Mix", "number": 2},
        {"title": "Prelude", "version": None, "number": 3},
    ]

    def test_an_album_already_in_the_folder_is_found_by_the_titles_of_its_tracks(self):
        start = int(time.time()) - 100
        self.server.state["tracks"] = self.TRACKS
        old = start - 5000
        files = [self.write(f"E-Mantra/Silence/{n}", old) for n in (
            "01 - Silence (Original Mix).flac", "02 - Hymn (Original Mix).flac", "03 - Prelude.flac")]
        self.write("E-Mantra/Silence 2/01 - Silence II (Original Mix).flac", old)
        self.queue(status="completed", started_at=start, finished_at=start + 30, already_there=3)
        done = run(self.plugin.inspect_materialization(self.handle()))
        self.assertEqual(done.state, "completed")
        self.assertEqual(done.file_paths, [str(f) for f in sorted(files)])

    def test_the_tracks_left_alone_are_added_to_the_ones_just_written(self):
        start = int(time.time()) - 100
        self.server.state["tracks"] = self.TRACKS
        self.write("E-Mantra/Silence/01 - Silence (Original Mix).flac", start - 5000)
        self.write("E-Mantra/Silence/02 - Hymn (Original Mix).flac", start + 10)
        self.write("E-Mantra/Silence/03 - Prelude.flac", start + 12)
        self.queue(status="completed", started_at=start, finished_at=start + 30, downloaded=2, already_there=1)
        done = run(self.plugin.inspect_materialization(self.handle()))
        self.assertEqual([Path(p).name for p in done.file_paths], [
            "01 - Silence (Original Mix).flac", "02 - Hymn (Original Mix).flac", "03 - Prelude.flac"])

    def test_titles_left_without_their_version_are_found_too(self):
        start = int(time.time()) - 100
        self.server.state["tracks"] = self.TRACKS
        for name in ("01 - Silence.flac", "02 - Hymn.flac", "03 - Prelude.flac"):
            self.write(f"E-Mantra/Silence/{name}", start - 5000)
        self.queue(status="completed", started_at=start, finished_at=start + 30, already_there=3)
        self.assertEqual(len(run(self.plugin.inspect_materialization(self.handle())).file_paths), 3)

    def test_a_folder_that_shares_one_title_is_not_the_album(self):
        start = int(time.time()) - 100
        self.server.state["tracks"] = self.TRACKS
        self.write("Other/Album/01 - Silence.flac", start - 5000)
        self.queue(status="completed", started_at=start, finished_at=start + 30, already_there=3)
        self.assertEqual(run(self.plugin.inspect_materialization(self.handle())).state, "failed")

    def test_a_finished_album_with_no_new_file_is_a_failure(self):
        start = int(time.time()) - 100
        self.queue(status="completed", started_at=start, finished_at=start + 30, already_there=5)
        self.assertEqual(run(self.plugin.inspect_materialization(self.handle())).state, "failed")

    def test_materialization_waits_while_the_album_runs(self):
        self.queue(status="running", started_at=int(time.time()))
        self.assertEqual(run(self.plugin.inspect_materialization(self.handle())).state, "active")

    def test_a_missing_folder_is_reported(self):
        self.settings["downloads_dir"] = str(self.downloads / "nowhere")
        self.queue(status="running")
        self.assertFalse(run(self.plugin.inspect_materialization(self.handle())).mount_healthy)

    def test_abort_cancels_a_running_album_and_drops_it(self):
        self.queue(status="running")
        self.assertTrue(run(self.plugin.abort(self.handle())))
        self.assertTrue(self.server.state["cancelled"])
        self.assertEqual(self.server.state["queue"], [])

    def test_abort_drops_a_waiting_album_without_cancelling_another(self):
        self.queue(status="pending")
        self.assertTrue(run(self.plugin.abort(self.handle())))
        self.assertFalse(self.server.state["cancelled"])

    def test_discard_forgets_a_finished_album_only(self):
        self.queue(status="running")
        self.assertFalse(run(self.plugin.discard_client_artifacts(self.handle())))
        self.queue(status="completed")
        self.assertTrue(run(self.plugin.discard_client_artifacts(self.handle())))
        self.assertEqual(self.server.state["queue"], [])

    def finished(self, start):
        self.queue(status="completed", started_at=start, finished_at=start + 30)

    def test_discard_sweeps_the_cover_and_the_empty_folders_once_the_music_is_gone(self):
        start = int(time.time()) - 100
        cover = self.write("Miles Davis/Kind of Blue/cover.jpg", start + 5)
        booklet = self.write("Miles Davis/Kind of Blue/booklet.pdf", start + 40 - 12)
        self.finished(start)
        self.assertTrue(run(self.plugin.discard_client_artifacts(self.handle())))
        self.assertFalse(cover.exists())
        self.assertFalse(booklet.exists())
        self.assertFalse((self.downloads / "Miles Davis").exists())
        self.assertTrue(self.downloads.is_dir())

    def test_discard_keeps_the_cover_while_the_music_is_there(self):
        start = int(time.time()) - 100
        cover = self.write("Miles Davis/Kind of Blue/cover.jpg", start + 5)
        self.write("Miles Davis/Kind of Blue/01.flac", start + 10)
        self.finished(start)
        run(self.plugin.discard_client_artifacts(self.handle()))
        self.assertTrue(cover.exists())

    def test_discard_keeps_what_was_not_written_for_this_album(self):
        start = int(time.time()) - 100
        other = self.write("Other/Album/cover.jpg", start - 500)
        mine = self.write("Miles Davis/Kind of Blue/cover.jpg", start + 5)
        notes = self.write("Miles Davis/Kind of Blue/notes.txt", start + 5)
        self.finished(start)
        run(self.plugin.discard_client_artifacts(self.handle()))
        self.assertTrue(other.exists())
        self.assertFalse(mine.exists())
        self.assertTrue(notes.exists())

    def test_discard_sweeps_nothing_when_the_album_failed(self):
        start = int(time.time()) - 100
        cover = self.write("Miles Davis/Kind of Blue/cover.jpg", start + 5)
        self.queue(status="failed", started_at=start, finished_at=start + 30)
        run(self.plugin.discard_client_artifacts(self.handle()))
        self.assertTrue(cover.exists())

    def test_without_a_password_set_a_locked_server_is_explained(self):
        self.settings["password"] = ""
        self.assertIn("locked", run(self.plugin.health_check()).message)


if __name__ == "__main__":
    unittest.main()
