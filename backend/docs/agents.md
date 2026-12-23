# Everyday API — guide for agents

Everyday keeps one or more daily photos per track (a person, a child, a pet) and plays them back as
a timelapse. A person gave you an API key that starts with `evk_`. Treat it as a secret, and their
pictures as private: never publish them or send them to another service unless they ask.

- **To look at photos or make a video**, connect to the MCP server (next section).
- **To import old photos**, use the REST API (sections 1 to 3).

## Look at photos and make videos: MCP

Streamable HTTP server at `https://<host>/api/mcp`, with the header `Authorization: Bearer evk_...`.
In Claude Code:

```bash
claude mcp add --transport http everyday https://<host>/api/mcp --header "Authorization: Bearer evk_..."
```

| Tool | What it does |
|---|---|
| `list_tracks` | Tracks, how many photos, first and last day, where the pictures are |
| `list_photos` | A track's photos in order: day, time, note |
| `view_photos` | Shows up to 6 pictures, reduced |
| `export_photos` | Prepares a period for download: one picture per day (default) or all of them |
| `get_export` | Progress, then links to the zip files |

Unless a track is on Everyday Cloud, its pictures are on the person's phone. `export_photos` then
sends them a request, and nothing is available until they approve it in the app. Ask them to do so
instead of polling. An export is erased after 24 hours, or as soon as the person stops it.

A finished export is one or more zips of up to about 500 MB, downloadable without the key, so share the
links with nobody but the person. Unpack them all into one folder:

```bash
curl -fsSo part.zip "$ZIP_URL" && python3 -m zipfile -e part.zip everyday    # once per zip
```

- `photos/` holds the pictures, numbered in playback order: `00001_2025-03-14.jpg`. A missing number is a
  picture that was deleted, or that the phone could not find. A track on Everyday Cloud gives the
  originals, any other track 1440-pixel copies.
- `photos.json` lists them in the same order: `frames`, each with `file`, `taken_on`, `captured_at`, `note`
  and `alignment` (eye positions as fractions of the upright picture), plus the track's `guides`.
- `make-video.py` makes an MP4 with the face held in place, as in the app. It needs ffmpeg and Pillow:

```bash
python3 everyday/make-video.py -o timelapse.mp4 --fps 12 --dates --music song.mp3
```

A download that stops halfway fails instead of leaving a zip that looks complete: start that zip again.

## Importing photos: REST

Base URL: the host serving this file, e.g. `https://<host>/api/v1`.
Every request: `Authorization: Bearer evk_...` and `Accept: application/json`.

## 1. Find (or create) the track

```
GET /api/v1/tracks
```

Each track is one subject (the user, a kid, a dog). Match by `name` with the user.
The list includes tracks other people shared with the user (`"role": "contributor"`, with the
`owner`'s name): the user's key can upload to those too, and the photos are credited to the user.
Confirm with the user before uploading into someone else's track. If the track does not exist,
create it:

```
POST /api/v1/tracks
{"name": "Rex", "subject": "pet"}          # subject: person | pet | other
```

## 2. Upload photos

```
POST /api/v1/tracks/{track_id}/photos      (multipart/form-data)
  photo     = <file>          JPEG, PNG, WebP or HEIC, max 20 MB
  taken_on  = 2016-05-01      the calendar day the photo represents (required)
  captured_at = 2016-05-01T08:14:00Z   optional exact moment (from EXIF DateTimeOriginal)
  id        = <uuid>          optional but recommended; makes retries idempotent
```

- A day can hold **any number of photos**: upload every one that belongs to the track.
  Always send `captured_at` so photos of the same day play back in the right order.
- Take `taken_on` and `captured_at` from EXIF `DateTimeOriginal` in the photo's local time,
  not from file modification dates.
- Send a client-generated UUID as `id`. Retrying with the same `id` returns the stored photo
  instead of creating a duplicate, so derive it from the source file (e.g. a UUIDv5 of its path
  or hash) to make a re-run of the whole import safe.
- You do not need to crop or align faces: the app detects landmarks and aligns
  every frame at playback.

```bash
curl -X POST "$BASE/tracks/$TRACK/photos" \
  -H "Authorization: Bearer $EVERYDAY_KEY" -H "Accept: application/json" \
  -F photo=@IMG_2041.HEIC -F taken_on=2016-05-01 -F id=$(uuidgen)
```

## 3. Check progress

```
GET /api/v1/tracks/{track_id}/photos?from=2016-01-01&to=2016-12-31&limit=500
```

Returns `{"data": [...], "next_cursor": "..." | null}`, ordered by day then `captured_at`.
Pass `cursor=<next_cursor>` for the next page.

## Limits

- 120 requests/minute and 10,000/day per user across all of their API keys.
  On `429`, wait for the `Retry-After` seconds, then continue. Don't parallelize beyond ~2 uploads.
- API keys cannot delete anything, change settings, invite people or mint keys. Those need the app.
- Imported photos dated before yesterday send no notifications to the other people on a shared
  track, so a large backfill stays quiet.

## Where the pixels go

If the track stores photos on Everyday's servers, your upload lands there. If the user chose
Apple Photos, iCloud or Google Drive, your upload waits in an inbox until their iPhone copies it
into that storage and deletes the server copy. Either way, tell the user to open the app once after
a large import.
