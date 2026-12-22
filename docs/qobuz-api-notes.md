# What Qobuz answers: notes and fixtures

Real answers, kept in `tests/fixtures/qobuz/` and read by `tests/qobuz_fixtures.rs`. When Qobuz
changes the shape of an answer, a test fails before a download does.

**Captured** on 2 December 2026, with the web player 8.3.0-b029, from the API at
`www.qobuz.com/api.json/0.2`, with a paid account. Only catalogue data is kept: no token, no e-mail,
no account identifier. The lists are cut to their first three entries.

| File | Call | What it shows |
|---|---|---|
| `album_get.json` | `album/get?album_id=fk0xvf90l8lan` (no `extra`) | The tracks come with the album, complete enough for the tags, with no `url` and no `album` of their own |
| `playlist_get.json` | `playlist/get?playlist_id=17495305&extra=tracks` | Each track names its album (`album.id`) and has its rank in the playlist |
| `track_get.json` | `track/get?track_id=457391678` | A track asked for alone has its `album`, and no `url` either |

## What was checked on real answers

- `album/get` with `extra=tracks` is refused with a 400 since December 2026 (it accepts `track_ids`,
  `focus`, `focusAll` and `albumsFromSameArtist`); without `extra` the tracks are in the answer.
- The listing of an album gives the same title, numbers, duration, ISRC, performer, composer and
  flags as `track/get` (9 tracks of 3 albums compared, no difference). It leaves out its `album`, which
  the job has. Neither answer has a `url` for the track: the address tag always came from the album. So the application does not ask for
  each track of an album, and does not ask for each track of a playlist either (the playlist names
  the album of each track).
- For some albums the account gets an `album/get` with the tracks announced (`tracks_count`) and none
  listed, although the same call without a token lists them (checked on two albums of one label, 36
  and 42 tracks). The application asks again, then asks for the ids with `extra=track_ids` and for
  each track with `track/get`; when that gives nothing either, the item fails and says the album may not
  be available to the account. The cause on Qobuz's side was not found: the answers with a token could
  not be captured without a working account.
- The edge in front of Qobuz answers `403 Access Denied` in HTML to some VPN servers, for every call;
  others simply do not answer. The API itself answers in JSON.
- The web player no longer signs in with an e-mail and a password: it uses a browser login, and
  asks for files with `file/url` (encrypted segments). The application keeps to the older
  `track/getFileUrl`, whose answer is a plain file.

## Taking them again

Sign in with a test account, call the three endpoints above with the headers of the web player, cut
the lists, and check that nothing private is left (`grep` the files for the account id, the e-mail
and `token`) before committing.
