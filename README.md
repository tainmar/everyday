# Everyday

A photo a day (or as many as you like), played back as a timelapse. Several tracks (you, a kid, the dog), each with its own
reminder schedule, alignment guides and storage choice. Users can connect an AI agent, which looks at
their photos, makes videos from them (MCP), or backfills years of old ones.

```
backend/   Laravel Rust (0.2.0, beta) API, deployable to Railway
ios/       SwiftUI app (iOS 17+), project generated with XcodeGen
  EverydayKit/   platform-free logic: models, API client, reminder planner, alignment math
```

## How it fits together

| Concern | Where it lives | Why |
|---|---|---|
| Accounts | Sign in with Apple → server issues a device token (`evd_…`) | No passwords. App Store requires account deletion: `DELETE /api/v1/me` |
| Tracks + photo index | Postgres | Lets agents see which days exist; follows the user across devices. **No per-day limit**: a day holds any number of photos, ordered by capture time |
| Pixels | Per track: **Apple Photos** album, **iCloud** (user's private CloudKit DB), **Google Drive** (`drive.file` scope, REST + PKCE, no SDK), or **Everyday Cloud** (S3-compatible bucket) | Only Everyday Cloud puts images on our servers |
| Playback copies | On-device cache (1440 px JPEGs) | Playing 3,000 frames straight from PhotoKit/CloudKit/Drive would stall |
| Reminders | Local notifications, planned on device by `ReminderPlanner`; per person on shared tracks (a new member starts from the owner's) | No push server. Fixed time or random in a window, per weekday; random times are derived from a hash of (track, day), so they don't reshuffle on every launch. Today's reminder is cancelled once that day has at least one photo |
| Guides | Per track: vertical center line + eye line + mouth line, set by dragging when you create the track | Shown on the camera with an onion skin of the last frame |
| Playback | Every photo in capture order, or **one per day** (the day's first well-aligned shot) for a steady rhythm | Only offered when some day has several photos |
| Video | Made on the phone and shared from there: speed, one per day or every photo, 3:4 or 9:16, faces lined up or not, dates or not | Nothing is uploaded, and it costs the server nothing |
| Alignment | Vision on device (face landmarks for people, animal body pose for pets) → eye positions stored on the photo → similarity transform at playback/export | Non-destructive: originals are never rewritten, and imported photos get aligned too |
| Agent imports | User mints an API key (`evk_…`) in the app; agent follows `/api/agents.md` | Keys can read, create tracks and upload; they can't delete, change settings or mint keys. 120 req/min and 10k/day **per user** (more keys don't buy more quota) |
| Agent videos (MCP) | MCP server at `/api/mcp`, authenticated with the same `evk_…` keys. Tools: list tracks and photos, view up to 6 reduced pictures, export a period. A finished export gives signed links to zips (about 500 MB each, because Railway cuts a request after 15 minutes): the pictures in order, `photos.json`, and a script (Pillow + ffmpeg) that builds an MP4 with the app's own alignment maths | A zip works for any use, not only a video. It is made while it downloads, so nothing extra is stored or erased, and our server never renders video. Railway bills about $0.05 per GB sent, hence at most 60 zips an hour per address. The links expire after 24 h and die with the export or the key |
| Exports of Photos/iCloud/Drive tracks | The server has no pixels for these, so the phone gets a push: "Claude is asking for photos". **Nothing is sent until the owner approves on the phone.** The app then sends 1440 px copies without metadata; the server erases them after 24 h (hourly tick), or at once when the owner stops the export, erases the photo, moves the track to another storage or revokes the key | New tracks default to iCloud, so without this the MCP server would have nothing to show most people. An API key alone can't pull pictures off a phone |
| Shared tracks | Owner sends an invite link (`https://everyday.procrastination.land/join/ABCD-EFGH`) through the share sheet; it opens the app via Universal Links. Owner + contributors; contributors add photos and delete only their own | **Everyday Cloud only**: nobody else can write to the owner's Photos/iCloud/Drive, so sharing moves the track there first (uploads every original, resumable). No email: Sign in with Apple hides most addresses, so invite-by-email couldn't match accounts |
| Recently Deleted | Deleting is a **soft delete**: the track/photo row gets `deleted_at` and is kept in the database for good, hidden everywhere. It can be restored for **7 days**. An hourly tick inside the web server (one replica at a time, via a cache lock) then erases the **stored images** and the personal details on the rows (note, face landmarks, device reference, and the track name, replaced by "Deleted track"), and sets `files_purged_at`; from then on restore answers 410. "Delete now" / "Delete all" erase the images at once | No cron service needed on Railway. Device-storage photos get `files_purged_at` at once, since the app also deletes the original in Photos/iCloud/Drive (Apple Photos keeps its own 30-day Recently Deleted). Account deletion is the exception: it hard-deletes the user's rows and files immediately (App Store 5.1.1(v), GDPR art. 17) |
| Push | APNs from the backend (token auth, HTTP/2). A fresh photo on a shared track sends everyone else a silent push that cancels their reminder for today ("whoever is with them" took it), plus a "Ada added a photo" alert at most every 10 min per track, if they keep alerts on. Backfills older than yesterday notify no one | Reminders stay local notifications; push only coordinates between people |
| Agent uploads into a Photos/iCloud/Drive track | Land in a server **inbox**; the app copies them into the track's storage, then deletes the server copy | Keeps "my photos aren't on your server" true once the phone has synced |

## Backend

```bash
cd backend
cp .env.example .env                 # point DATABASE_URL at Postgres
cargo run -- key:generate
cargo run -- migrate
cargo run                            # http://127.0.0.1:8000
cargo test                           # needs Postgres; 67 tests
python3 tests/make_video_test.py      # needs ffmpeg and Pillow; 7 tests
```

Requires Rust ≥ 1.99. The `laravel` CLI is optional; `cargo run -- <command>` does the same thing.

API summary (all JSON, `Authorization: Bearer …`):

```
POST   /api/v1/auth/apple                         identity_token, name?, device_name → {token, user}
GET    /api/v1/me            DELETE /api/v1/me     DELETE /api/v1/auth/token
GET    /api/v1/tracks        POST /api/v1/tracks   GET|PATCH|DELETE /api/v1/tracks/{id}
GET    /api/v1/tracks/{id}/photos?from&to&changed_since&limit&cursor  → {data, next_cursor}
POST   /api/v1/tracks/{id}/photos                 multipart photo + taken_on (+ captured_at, id); same id twice = no-op
GET|PATCH|DELETE /api/v1/tracks/{id}/photos/{photo}     DELETE = soft delete (7-day restore on cloud); ?permanently=true erases the image now
POST   /api/v1/tracks/{id}/restore   POST /api/v1/tracks/{id}/photos/{photo}/restore
GET|DELETE /api/v1/recently-deleted              list with purges_at · erase every image now (rows stay soft-deleted)
DELETE /api/v1/tracks/{id}/photos/{photo}/blob    device confirms it moved an inbox photo
GET    /api/v1/inbox
GET|POST /api/v1/api-keys    DELETE /api/v1/api-keys/{id}
PUT|DELETE /api/v1/auth/token/push                apns token (hex), sandbox
PUT    /api/v1/tracks/{id}/photos/{photo}/blob    owner uploads pixels when moving a track to Everyday Cloud
GET|POST /api/v1/tracks/{id}/invites  DELETE …/invites/{invite}   owner; {expires_in_days?, max_uses?} → {code, url}
GET    /api/v1/tracks/{id}/members   DELETE …/members/{membership} owner removes / contributor leaves
GET    /api/v1/invites/{code}                     public preview: track name, owner first name, member count
POST   /api/v1/invites/{code}/accept              join (idempotent)
GET    /.well-known/apple-app-site-association    GET /join/{code} (fallback page)
GET    /api/agents.md                             instructions written for agents
ANY    /api/mcp                                   MCP server (API keys only): list_tracks, list_photos, view_photos, export_photos, get_export
GET    /api/v1/exports       DELETE /api/v1/exports/{id}          app: open requests for the phone's photos · decline, or erase the copies
POST   /api/v1/exports/{id}/approval              app: the owner said yes
PUT    /api/v1/exports/{id}/photos/{photo}        app: one temporary JPEG copy, or an empty body when the original is gone
GET    /api/v1/exports/{id}/zip/{first}/{last}?signature=…  signed link, no key: those pictures, photos.json, make-video.py
```

### Deploying to Railway (not done yet)

1. New service from this repo, **root directory `/backend`** (it picks up `Dockerfile` and `railway.toml`,
   which runs `migrate --force` before each deploy and health-checks `/up`).
2. Add a Postgres database and set `DATABASE_URL=${{Postgres.DATABASE_URL}}`.
3. Set `APP_KEY` (`cargo run -- key:generate --show`), `APP_URL=https://everyday.procrastination.land`,
   `APPLE_AUDIENCES=<your bundle id>`, `APPLE_APP_IDS=<TEAMID>.<bundle id>`, `CACHE_STORE=database`,
   `SESSION_DRIVER=database`.
4. **Custom domain** `everyday.procrastination.land`: add it to the Railway service and create the CNAME it
   shows at your DNS provider. Universal Links need HTTPS on exactly that host, with no redirect on
   `/.well-known/apple-app-site-association`.
5. **Push**: create an APNs key (Apple Developer → Keys, "Apple Push Notifications service"), then set
   `APNS_KEY_ID`, `APNS_TEAM_ID`, `APNS_PRIVATE_KEY` (the `.p8` contents; `\n` escapes are fine) and
   `APNS_TOPIC=<bundle id>`. Without them everything works except pushes.
6. For Everyday Cloud tracks (and so for every shared track), add a Railway Bucket and set `FILESYSTEM_DISK=s3` plus its
   `AWS_ACCESS_KEY_ID`, `AWS_SECRET_ACCESS_KEY`, `AWS_DEFAULT_REGION`, `AWS_BUCKET`, `AWS_ENDPOINT`,
   `AWS_USE_PATH_STYLE_ENDPOINT=true`. **Don't run on the local disk in production**: container disks are
   wiped on redeploy. The server refuses to boot in production without an S3 disk, `APP_KEY`, an https
   `APP_URL` and `APPLE_AUDIENCES`, and says which one is missing.
7. **Backups**: turn on daily backups for Postgres (Railway only does it by default on Pro). **Railway Buckets
   have no versioning and no backups yet**, so a photo deleted or overwritten by mistake in the bucket is gone.
   Accepted for now; it concerns only Everyday Cloud tracks, which includes every shared one. Until Railway
   adds backups, the way to close the gap is a nightly copy to another provider (rclone in a Railway cron
   service). Keep deleted files there for about 30 days, never copy `exports/`, and say in the privacy policy
   that erased photos stay in backups that long.
8. **Safety net**: add a lifecycle rule on the bucket that deletes everything under `exports/` after 2 days.
   The server already erases those temporary copies after 24 hours; the rule covers a server that is down.
9. **Errors and traces**: set `SENTRY_DSN` (every logged error, 5xx, failed purge and rejected push is
   reported) and the `OTEL_*` variables from `.env.example` to send traces to Dash0. Logs are JSON on
   stderr, so Railway's log search can filter on fields.

## iOS

```bash
brew install xcodegen
cd ios && xcodegen && open Everyday.xcodeproj
```

Set your team (`DEVELOPMENT_TEAM` in `project.yml`). The bundle ID is `land.procrastination.everyday`
and the iCloud container is `iCloud.land.procrastination.everyday`; register both, then enable the
**iCloud (CloudKit)**, **Push Notifications**, **Sign in with Apple** and **Associated Domains**
capabilities on the App ID.

**Before the first TestFlight build**, open the CloudKit Console and choose *Deploy Schema Changes* to
Production. Debug builds create the record type in Development by themselves; TestFlight and App Store builds
only see Production, so without this step every photo saved to iCloud, the default storage, fails.

- **Server URL** comes from the build configuration (`ios/Config/*.xcconfig`): Debug talks to
  `http://localhost:8000`, Release to `https://everyday.procrastination.land`. A Release build refuses any
  non-https URL in code, so a TestFlight build can't ship pointing at localhost.
- **Crash reports**: set `SENTRY_DSN` (in the xcconfig, or on the `xcodebuild` line in CI). Empty = off.
  No PII, screenshots or view hierarchy are sent.
- **Google Drive** appears as a storage choice only when `GoogleClientID` (and its reversed URL scheme) is
  set in `Info.plist`.
- New tracks default to **iCloud**: it follows the person to a new phone. Apple Photos remains a choice, but
  its references are per-device (see Status).

Taking a photo writes the full-resolution JPEG to an on-disk outbox first. Storing it in the track's
storage and recording it on the server are then retried until each succeeds, so a dead network, a
signed-out iCloud or an expired Drive token never loses a picture. The track list shows "N photos
waiting to upload".

`cd ios/EverydayKit && swift test` runs the shared logic's tests on macOS or Linux. CI also compiles the app
(Debug and Release, simulator, unsigned) on macOS for every change under `ios/`.

## Status, honestly

- **Backend**: 67 tests pass against Postgres, clippy clean. CI also builds the Docker image (checked: runs
  as non-root, refuses an unsafe production config) and runs `cargo audit`. Not deployed.
- **APNs sending is untested against Apple**: the client (HTTP/2, ES256 provider token, dead-token cleanup)
  compiles and is faked in tests, but no real push has been sent. Expect to debug it once with a real key and device.
- **MCP**: checked end to end on a local server with the official Python MCP client: track list, pictures,
  export, a simulated phone approving and sending copies, then a real aligned MP4. Claude Code connects to it too. The tests cover the old
  `initialize` handshake and the stateless 2026-07-28 requests. **Not yet tried from claude.ai**, which needs
  the server deployed. An agent without a shell can look at pictures but can't build the video itself.
- **EverydayKit**: 24 tests pass on Linux (Swift 6.4).
- **iOS app target**: compiled in CI on macOS, but **never run**. It was written without Xcode or a
  device. Camera, PhotoKit, CloudKit, Drive OAuth and push all need a real device and real credentials.
  Expect a round of on-device fixes.
- **Laravel Rust is a 0.x beta released Dec 1, 2026.** It's pinned to `=0.2.0` because 0.2.0 already
  broke 0.1.x APIs. Budget for upgrade churn.
- Sharing limits: no ownership transfer (if the owner deletes their account, the shared track and everyone's photos
  go with it); moving a track to Everyday Cloud, or sending an agent the photos it asked for, runs in the foreground only; photos whose originals live only on
  another device can't be uploaded from this one.
- Not built yet: multi-device reconciliation for Photos-library tracks (PHAsset IDs are per device),
  manual alignment nudging UI, background inbox draining, Android.
