# Everyday

A photo a day (or as many as you like), played back as a timelapse. Several tracks (you, a kid, the dog), each with its own
reminder schedule, alignment guides and storage choice. Users can hand an API key to an AI agent to
backfill years of old photos.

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
| Reminders | Local notifications, planned on device by `ReminderPlanner` | No push server. Fixed time or random in a window, per weekday; random times are derived from a hash of (track, day), so they don't reshuffle on every launch. Today's reminder is cancelled once that day has at least one photo |
| Guides | Per track: vertical center line + eye line + mouth line, set by dragging when you create the track | Shown on the camera with an onion skin of the last frame |
| Playback | Every photo in capture order, or **one per day** (the day's first well-aligned shot) for a steady rhythm | Only offered when some day has several photos |
| Alignment | Vision on device (face landmarks for people, animal body pose for pets) → eye positions stored on the photo → similarity transform at playback/export | Non-destructive: originals are never rewritten, and imported photos get aligned too |
| Agent imports | User mints an API key (`evk_…`) in the app; agent follows `/api/agents.md` | Keys can read, create tracks and upload; they can't delete, change settings or mint keys. 120 req/min and 10k/day **per user** (more keys don't buy more quota) |
| Agent uploads into a Photos/iCloud/Drive track | Land in a server **inbox**; the app copies them into the track's storage, then deletes the server copy | Keeps "my photos aren't on your server" true once the phone has synced |

## Backend

```bash
cd backend
cp .env.example .env                 # point DATABASE_URL at Postgres
cargo run -- key:generate
cargo run -- migrate
cargo run                            # http://127.0.0.1:8000
cargo test                           # needs Postgres; 28 feature tests
```

Requires Rust ≥ 1.99. The `laravel` CLI is optional; `cargo run -- <command>` does the same thing.

API summary (all JSON, `Authorization: Bearer …`):

```
POST   /api/v1/auth/apple                         identity_token, name?, device_name → {token, user}
GET    /api/v1/me            DELETE /api/v1/me     DELETE /api/v1/auth/token
GET    /api/v1/tracks        POST /api/v1/tracks   GET|PATCH|DELETE /api/v1/tracks/{id}
GET    /api/v1/tracks/{id}/photos?from&to&changed_since&limit&cursor  → {data, next_cursor}
POST   /api/v1/tracks/{id}/photos                 multipart photo + taken_on (+ captured_at, id); same id twice = no-op
GET|PATCH|DELETE /api/v1/tracks/{id}/photos/{photo}
DELETE /api/v1/tracks/{id}/photos/{photo}/blob    device confirms it moved an inbox photo
GET    /api/v1/inbox
GET|POST /api/v1/api-keys    DELETE /api/v1/api-keys/{id}
GET    /api/agents.md                             instructions written for agents
```

### Deploying to Railway (not done yet)

1. New service from this repo, **root directory `/backend`** (it picks up `Dockerfile` and `railway.toml`,
   which runs `migrate --force` before each deploy and health-checks `/up`).
2. Add a Postgres database and set `DATABASE_URL=${{Postgres.DATABASE_URL}}`.
3. Set `APP_KEY` (`cargo run -- key:generate --show`), `APP_URL`, `APPLE_AUDIENCES=<your bundle id>`,
   `CACHE_STORE=database`, `SESSION_DRIVER=database`.
4. For Everyday Cloud tracks, add a Railway Bucket and set `FILESYSTEM_DISK=s3` plus its
   `AWS_ACCESS_KEY_ID`, `AWS_SECRET_ACCESS_KEY`, `AWS_DEFAULT_REGION`, `AWS_BUCKET`, `AWS_ENDPOINT`,
   `AWS_USE_PATH_STYLE_ENDPOINT=true`. **Don't run on the local disk in production**: container disks are
   wiped on redeploy.

## iOS

```bash
brew install xcodegen
cd ios && xcodegen && open Everyday.xcodeproj
```

Set your team, bundle ID (`io.everyday.app` by default), the iCloud container, and in `Info.plist`:
`EverydayAPIURL`, and `GoogleClientID` plus its reversed URL scheme if you want Drive.

`cd ios/EverydayKit && swift test` runs the shared logic's tests on macOS or Linux.

## Status, honestly

- **Backend**: compiles, 28 feature tests pass against Postgres, clippy clean, release build OK. Not deployed.
  The Docker image has not been built (no Docker daemon where it was written).
- **EverydayKit**: 14 tests pass on Linux (Swift 6.4).
- **iOS app target**: written but **never compiled**. It was authored on Linux without Xcode. Expect a round
  of compile fixes on first open, then device testing (camera, PhotoKit, CloudKit, Drive OAuth all need a real
  device and real credentials).
- **Laravel Rust is a 0.x beta released Dec 1, 2026.** It's pinned to `=0.2.0` because 0.2.0 already
  broke 0.1.x APIs. Budget for upgrade churn.
- Not built yet: multi-device reconciliation for Photos-library tracks (PHAsset IDs are per device),
  manual alignment nudging UI, background inbox draining, Android.
