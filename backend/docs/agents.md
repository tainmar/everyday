# Everyday API — guide for agents

You are importing a person's historical daily photos into Everyday on their behalf.
They gave you an API key that starts with `evk_`. Treat it as a secret.

Base URL: the host serving this file, e.g. `https://<host>/api/v1`.
Every request: `Authorization: Bearer evk_...` and `Accept: application/json`.

## 1. Find (or create) the track

```
GET /api/v1/tracks
```

Each track is one subject (the user, a kid, a dog). Match by `name` with the user.
If it does not exist, create it:

```
POST /api/v1/tracks
{"name": "Rex", "subject": "pet"}          # subject: person | pet | other
```

## 2. Upload one photo per day

```
POST /api/v1/tracks/{track_id}/photos      (multipart/form-data)
  photo     = <file>          JPEG, PNG, WebP or HEIC, max 20 MB
  taken_on  = 2016-05-01      the calendar day the photo represents (required)
  captured_at = 2016-05-01T08:14:00Z   optional exact moment (from EXIF DateTimeOriginal)
  id        = <uuid>          optional; makes retries idempotent
  replace   = true            optional; overwrite an existing photo for that day
```

- A track holds **one photo per day**. A second upload for the same day returns
  `409 Conflict` unless you send `replace=true`. Ask the user before replacing.
- Take `taken_on` from EXIF `DateTimeOriginal` in the photo's local time, not from
  file modification dates. If several candidates exist for one day, pick the one
  where the face is most frontal and centered, or ask.
- Send a client-generated UUID as `id` so a retried upload after a network error
  doesn't create a duplicate.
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

Returns `{"data": [...], "next_after": "2016-12-30" | null}`. Pass `after=<next_after>` for the next page.
Use it to skip days that already have a photo before uploading.

## Limits

- 120 requests/minute and 10,000/day per user across all of their API keys.
  On `429`, wait for the `Retry-After` seconds, then continue. Don't parallelize beyond ~2 uploads.
- API keys cannot delete anything, change settings or mint keys. Those need the app.

## Where the pixels go

If the track stores photos on Everyday's servers, your upload lands there. If the user chose
Apple Photos, iCloud or Google Drive, your upload waits in an inbox until their iPhone copies it
into that storage and deletes the server copy. Either way, tell the user to open the app once after
a large import.
