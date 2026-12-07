"""A stand-in for the `droppedneedle_plugin` module DroppedNeedle puts on a plugin's import path.

Only what plugin.py uses, with the same names and fields as the real one, so that the tests run
without DroppedNeedle. The real module is what runs the plugin in production.
"""

import asyncio
import json
import logging
import urllib.error
import urllib.parse
import urllib.request
from dataclasses import dataclass, field
from pathlib import Path
from typing import Any, Optional


@dataclass
class ServiceStatus:
    status: str = "ok"
    message: str = ""
    version: Optional[str] = None


@dataclass
class EnqueueRequest:
    task_id: str
    source: str
    files: list = field(default_factory=list)
    payload: str = ""
    job_name: Optional[str] = None
    download_type: str = "album"


@dataclass
class TaskHandle:
    source: str = ""
    username: str = ""
    filenames: list = field(default_factory=list)
    job_name: str = ""
    nzo_id: str = ""
    plugin_token: str = ""


@dataclass
class DownloadTaskStatus:
    task_id: str = ""
    status: str = ""
    files_total: int = 0
    files_completed: int = 0
    files_failed: int = 0
    bytes_total: int = 0
    bytes_downloaded: int = 0
    progress_percent: float = 0.0
    error: Optional[str] = None
    succeeded_filenames: list = field(default_factory=list)
    has_active_transfer: bool = False


class DownloadFailure(Exception):
    def __init__(self, message: str, fault: str = "unknown") -> None:
        super().__init__(message)
        self.fault = fault


@dataclass
class DownloadMaterialization:
    state: str = "missing"
    workspace_path: str = ""
    file_paths: list = field(default_factory=list)
    mount_healthy: bool = True


@dataclass
class PluginSearchResult:
    title: str = ""
    size_bytes: int = 0
    score: float = 0.0
    quality_tier: str = ""
    files: list = field(default_factory=list)
    payload: str = ""


@dataclass
class IndexerResult:
    source: str = ""
    plugin: Optional[PluginSearchResult] = None


class Response:
    def __init__(self, status_code: int, headers: dict, content: bytes) -> None:
        self.status_code = status_code
        self.headers = headers
        self.content = content

    def json(self) -> Any:
        return json.loads(self.content or b"null")


class HttpClient:
    async def request(self, method, url, *, params=None, headers=None, json=None, timeout=30.0):
        return await asyncio.to_thread(self._send, method, url, params, headers, json, timeout)

    @staticmethod
    def _send(method, url, params, headers, body, timeout):
        if params:
            url += "?" + urllib.parse.urlencode(params)
        data = None if body is None else __import__("json").dumps(body).encode()
        sent = dict(headers or {})
        if data is not None:
            sent["Content-Type"] = "application/json"
        request = urllib.request.Request(url, data=data, headers=sent, method=method)
        try:
            with urllib.request.urlopen(request, timeout=timeout) as answer:
                return Response(answer.status, dict(answer.headers), answer.read())
        except urllib.error.HTTPError as error:
            return Response(error.code, dict(error.headers or {}), error.read() or b"")


class ScoringHelper:
    def album_match(self, artist: str, album: str, candidate_title: str) -> float:
        def tokens(text):
            return {word for word in "".join(c if c.isalnum() else " " for c in (text or "").casefold()).split()}

        wanted = tokens(artist) | tokens(album)
        return round(len(wanted & tokens(candidate_title)) / len(wanted), 4) if wanted else 0.0


class Context:
    def __init__(self, settings: dict, data_dir: Path) -> None:
        self.settings = settings
        self.data_dir = data_dir
        self.logger = logging.getLogger("qobuzdlx-test")
        self.http = HttpClient()
        self.scoring = ScoringHelper()
