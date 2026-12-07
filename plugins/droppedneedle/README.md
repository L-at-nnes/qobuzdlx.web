# QobuzDLX for DroppedNeedle

A [DroppedNeedle](https://github.com/DroppedNeedle/DroppedNeedle) plugin that makes a QobuzDLX server one of its download sources.

| File | What it is |
|---|---|
| `plugin.toml`, `plugin.py` | The plugin: copy these two into DroppedNeedle's plugin folder as `qobuzdlx/` |
| `docker-compose.example.yml` | QobuzDLX and DroppedNeedle sharing a download folder |
| `tests/` | Tests against a fake QobuzDLX: `python -m unittest discover -s plugins/droppedneedle/tests` |

The full guide is [docs/droppedneedle.md](../../docs/droppedneedle.md).
