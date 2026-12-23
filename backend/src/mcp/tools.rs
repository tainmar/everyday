use std::sync::Arc;

use laravel::db;
use laravel::prelude::*;
use laravel::str::Uuid;
use laravel::time::civil::Date;
use laravel::url;
use rmcp::ErrorData;
use rmcp::handler::server::common::schema_for_type;
use rmcp::model::{CallToolRequestParams, CallToolResult, ContentBlock, JsonObject, Tool, ToolAnnotations};
use rmcp::schemars::{self, JsonSchema};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use super::{Agent, previews::preview};
use crate::exports::{self, Frames, LIFETIME_HOURS, Selection};
use crate::http::handlers::export_manifests;
use crate::http::handlers::tracks::authorize;
use crate::models::{Export, ExportStatus, Photo, Track};
use crate::notifications;

const MAX_VIEWED: usize = 6;
/// claude.ai cuts a tool result at about 150,000 characters; base64 adds a third.
const VIEW_BUDGET_BYTES: usize = 96_000;

#[derive(Deserialize, JsonSchema)]
struct NoArguments {}

#[derive(Deserialize, JsonSchema)]
struct ListPhotos {
    #[schemars(with = "String", description = "A track id from list_tracks.")]
    track_id: Uuid,
    #[schemars(with = "Option<String>", description = "First day, YYYY-MM-DD.")]
    from: Option<Date>,
    #[schemars(with = "Option<String>", description = "Last day, YYYY-MM-DD.")]
    to: Option<Date>,
    #[schemars(description = "How many to return, 1 to 200. Default 50.", range(min = 1, max = 200))]
    limit: Option<u64>,
    #[schemars(description = "next_cursor from the previous page.")]
    cursor: Option<String>,
}

#[derive(Deserialize, JsonSchema)]
struct ViewPhotos {
    #[schemars(with = "String", description = "A track id from list_tracks.")]
    track_id: Uuid,
    #[schemars(
        with = "Vec<String>",
        description = "1 to 6 photo ids from list_photos.",
        length(min = 1, max = 6)
    )]
    photo_ids: Vec<Uuid>,
}

#[derive(Clone, Copy, Default, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
enum Pictures {
    #[default]
    OnePerDay,
    EveryPhoto,
}

#[derive(Deserialize, JsonSchema)]
struct ExportPhotos {
    #[schemars(with = "String", description = "A track id from list_tracks.")]
    track_id: Uuid,
    #[schemars(
        with = "Option<String>",
        description = "First day, YYYY-MM-DD. Default: the beginning."
    )]
    from: Option<Date>,
    #[schemars(with = "Option<String>", description = "Last day, YYYY-MM-DD. Default: today.")]
    to: Option<Date>,
    #[serde(default)]
    #[schemars(
        description = "one_per_day (default) picks each day's best-aligned picture, which makes the smoothest timelapse. every_photo keeps them all."
    )]
    pictures: Pictures,
}

#[derive(Deserialize, JsonSchema)]
struct GetExport {
    #[schemars(with = "String", description = "The export_id returned by export_photos.")]
    export_id: Uuid,
}

pub fn all() -> Vec<Tool> {
    let reads = || {
        ToolAnnotations::new()
            .read_only(true)
            .destructive(false)
            .open_world(false)
    };
    vec![
        tool::<NoArguments>(
            "list_tracks",
            "List tracks",
            "List the person's tracks: name, subject, number of photos, first and last day, and whether the pictures can be opened at once or first need approval on their phone.",
            reads(),
        ),
        tool::<ListPhotos>(
            "list_photos",
            "List photos",
            "List a track's photos in order, without the pictures: id, day, time, note, and whether the picture can be viewed now.",
            reads(),
        ),
        tool::<ViewPhotos>(
            "view_photos",
            "View photos",
            "Look at up to 6 pictures, reduced in size. For full pictures or a video, use export_photos.",
            reads(),
        ),
        tool::<ExportPhotos>(
            "export_photos",
            "Export photos",
            "Prepare a track's pictures for download, for example to make a timelapse video. If they live on the person's phone, this sends a request they must approve in the Everyday app. The export is erased after 24 hours. Follow with get_export.",
            ToolAnnotations::new()
                .read_only(false)
                .destructive(false)
                .open_world(false),
        ),
        tool::<GetExport>(
            "get_export",
            "Check an export",
            "Check an export. Once ready, returns a manifest link (every picture's download link, day and face position) and the command that turns it into an MP4 with the faces aligned.",
            reads(),
        ),
    ]
}

fn tool<T: JsonSchema + 'static>(
    name: &'static str,
    title: &'static str,
    description: &'static str,
    annotations: ToolAnnotations,
) -> Tool {
    let schema: Arc<JsonObject> = schema_for_type::<T>();
    Tool::new(name, description, schema)
        .with_title(title)
        .with_annotations(annotations)
}

pub async fn call(agent: &Agent, request: CallToolRequestParams) -> Result<CallToolResult, ErrorData> {
    let arguments = Value::Object(request.arguments.unwrap_or_default());
    let result = match request.name.as_ref() {
        "list_tracks" => list_tracks(agent).await,
        "list_photos" => list_photos(agent, parse(arguments)?).await,
        "view_photos" => view_photos(agent, parse(arguments)?).await,
        "export_photos" => export_photos(agent, parse(arguments)?).await,
        "get_export" => get_export(agent, parse(arguments)?).await,
        name => return Err(ErrorData::invalid_params(format!("Unknown tool: {name}"), None)),
    };

    // The agent can act on "no photos in that period", not on a database error...
    result.or_else(|error| {
        let message = match error.status().as_u16() {
            404 => "Not found. Use list_tracks and list_photos for valid ids.".to_owned(),
            400..=499 => error.to_string(),
            _ => {
                tracing::error!(%error, tool = %request.name, "MCP tool failed");
                "Everyday had a problem. Try again in a minute.".to_owned()
            }
        };
        Ok(CallToolResult::error(vec![ContentBlock::text(message)]))
    })
}

fn parse<T: DeserializeOwned>(arguments: Value) -> Result<T, ErrorData> {
    serde_json::from_value(arguments).map_err(|error| ErrorData::invalid_params(error.to_string(), None))
}

fn reply(value: Value) -> laravel::Result<CallToolResult> {
    Ok(CallToolResult::success(vec![ContentBlock::text(value.to_string())]))
}

async fn list_tracks(agent: &Agent) -> laravel::Result<CallToolResult> {
    #[derive(db::FromRow)]
    struct Row {
        track_id: Uuid,
        photos: i64,
        first_day: Option<Date>,
        last_day: Option<Date>,
    }

    let tracks = Track::visible_to(&agent.user).await?;
    let ids: Vec<Uuid> = tracks.iter().map(|track| track.id).collect();
    let counts = if ids.is_empty() {
        Vec::new()
    } else {
        db::query!(
            "SELECT track_id, COUNT(*) AS photos, MIN(taken_on) AS first_day, MAX(taken_on) AS last_day
             FROM photos WHERE deleted_at IS NULL AND track_id IN ({...ids}) GROUP BY track_id"
        )
        .select_as::<Row>()
        .await?
    };

    let tracks: Vec<Value> = tracks
        .into_iter()
        .map(|track| {
            let count = counts.iter().find(|row| row.track_id == track.id);
            json!({
                "track_id": track.id,
                "name": track.name,
                "subject": track.subject,
                "shared_by_someone_else": track.user_id != agent.user.id,
                "photos": count.map_or(0, |row| row.photos),
                "first_day": count.and_then(|row| row.first_day),
                "last_day": count.and_then(|row| row.last_day),
                "pictures": if track.storage.is_on_server() {
                    "available now"
                } else {
                    "on the person's phone: exporting needs their approval in the Everyday app"
                },
            })
        })
        .collect();
    reply(json!({ "tracks": tracks }))
}

async fn list_photos(agent: &Agent, input: ListPhotos) -> laravel::Result<CallToolResult> {
    let track = visible_track(agent, input.track_id).await?;
    let mut query = track
        .photos()
        .filter(Photo::deleted_at.is_null())
        .order_by(Photo::taken_on)
        .order_by(Photo::captured_at)
        .order_by(Photo::id);
    if let Some(from) = input.from {
        query = query.filter(Photo::taken_on.ge(from));
    }
    if let Some(to) = input.to {
        query = query.filter(Photo::taken_on.le(to));
    }
    let page = query
        .cursor_paginate(input.limit.unwrap_or(50).clamp(1, 200))
        .cursor(input.cursor)
        .await?;
    let next_cursor = page.next_cursor();
    let photos = page.into_items();
    let copies = exported_copies(agent, &photos).await?;

    let photos: Vec<Value> = photos
        .into_iter()
        .map(|photo| {
            json!({
                "photo_id": photo.id,
                "taken_on": photo.taken_on,
                "captured_at": photo.captured_at,
                "note": photo.note,
                "face_found": photo.alignment.as_ref().is_some_and(|alignment| alignment.is_plausible()),
                "viewable_now": photo.blob_path.is_some() || copies.iter().any(|copy| copy.photo_id == photo.id),
            })
        })
        .collect();
    reply(json!({ "photos": photos, "next_cursor": next_cursor }))
}

async fn view_photos(agent: &Agent, input: ViewPhotos) -> laravel::Result<CallToolResult> {
    if input.photo_ids.is_empty() || input.photo_ids.len() > MAX_VIEWED {
        laravel::abort!(422, "Ask for 1 to {MAX_VIEWED} photos at a time.");
    }
    let track = visible_track(agent, input.track_id).await?;
    let photos = track
        .photos()
        .filter(Photo::id.is_in(&input.photo_ids) & Photo::deleted_at.is_null())
        .order_by(Photo::taken_on)
        .order_by(Photo::captured_at)
        .order_by(Photo::id)
        .get()
        .await?;
    if photos.is_empty() {
        laravel::abort!(404);
    }

    let copies = exported_copies(agent, &photos).await?;
    let budget = VIEW_BUDGET_BYTES / photos.len();
    let mut content = Vec::new();
    for photo in photos {
        let copy = copies
            .iter()
            .find(|copy| copy.photo_id == photo.id)
            .map(|copy| copy.path.clone());
        let label = format!("{} (photo {})", photo.taken_on, photo.id);
        let Some(path) = photo.blob_path.or(copy) else {
            content.push(ContentBlock::text(format!(
                "{label}: this picture is on the person's phone. Use export_photos so they can approve sending it."
            )));
            continue;
        };
        match preview(&path, budget).await? {
            Some(jpeg) => {
                content.push(ContentBlock::text(label));
                content.push(ContentBlock::image(jpeg, "image/jpeg"));
            }
            None => content.push(ContentBlock::text(format!(
                "{label}: stored as HEIC, which can't be shown here. export_photos gives the original file."
            ))),
        }
    }
    Ok(CallToolResult::success(content))
}

async fn export_photos(agent: &Agent, input: ExportPhotos) -> laravel::Result<CallToolResult> {
    let track = visible_track(agent, input.track_id).await?;
    let selection = Selection {
        from: input.from,
        to: input.to,
        frames: match input.pictures {
            Pictures::OnePerDay => Frames::OnePerDay,
            Pictures::EveryPhoto => Frames::EveryPhoto,
        },
    };
    let export = exports::create(&agent.user, &track, &agent.key, selection).await?;
    if export.approved_at.is_none() {
        let photos = exports::progress(&export).await?.total;
        notifications::export_requested(&agent.user, &track, &agent.key, photos).await?;
    }
    describe(export, &track).await
}

async fn get_export(agent: &Agent, input: GetExport) -> laravel::Result<CallToolResult> {
    let export = Export::find_or_fail(input.export_id).await?;
    laravel::abort_if(export.access_token_id != agent.key.id, 404)?;
    let track = visible_track(agent, export.track_id).await?;
    describe(export, &track).await
}

async fn describe(export: Export, track: &Track) -> laravel::Result<CallToolResult> {
    let progress = exports::progress(&export).await?;
    let status = exports::status(&export, &progress);
    let mut answer = json!({
        "export_id": export.id,
        "track": track.name,
        "status": status,
        "pictures": progress.total,
        "pictures_ready": progress.ready,
        "expires_at": export.expires_at,
    });
    if progress.missing > 0 {
        answer["pictures_not_found_on_phone"] = json!(progress.missing);
    }

    answer["next_step"] = match status {
        ExportStatus::WaitingForApproval => json!(
            "Tell the person to open the Everyday app on their phone and approve the request. Then call get_export again when they say it is done; don't poll."
        ),
        ExportStatus::Copying => json!(
            "The phone is sending the pictures. Ask the person to keep the Everyday app open, then call get_export again in a minute."
        ),
        ExportStatus::Declined => json!("The person declined. Don't ask again unless they tell you to."),
        ExportStatus::Expired => json!("This export was erased. Call export_photos again if it is still needed."),
        ExportStatus::Ready if progress.ready == 0 => {
            json!("The phone could not find any of these pictures. Tell the person.")
        }
        ExportStatus::Ready => {
            let manifest = url::temporary_signed_route(export_manifests::show, LIFETIME_HOURS.hours(), export.id)?;
            let script = url::to("/api/make-video.py");
            answer["manifest_url"] = json!(manifest);
            json!(format!(
                "To make the video, run: curl -fsSLo make-video.py '{script}' && python3 make-video.py '{manifest}' -o timelapse.mp4 (needs ffmpeg and Pillow; see --help for speed, size, dates and music). To edit it another way, fetch the manifest: `frames` lists the pictures in order. The link works without a key, so keep it private. If you can't run commands, tell the person the Everyday app exports the same video from the track's player."
            ))
        }
    };
    reply(answer)
}

async fn visible_track(agent: &Agent, id: Uuid) -> laravel::Result<Track> {
    let track = Track::find_or_fail(id).await?;
    authorize(&agent.user, &track).await?;
    Ok(track)
}

#[derive(db::FromRow)]
struct Copy {
    photo_id: Uuid,
    path: String,
}

/// Copies this key was already given in an export that is still open.
async fn exported_copies(agent: &Agent, photos: &[Photo]) -> laravel::Result<Vec<Copy>> {
    let ids: Vec<Uuid> = photos.iter().map(|photo| photo.id).collect();
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    let now = laravel::now().timestamp();
    db::query!(
        "SELECT export_photos.photo_id, export_photos.path
         FROM export_photos JOIN exports ON exports.id = export_photos.export_id
         WHERE export_photos.photo_id IN ({...ids}) AND export_photos.path IS NOT NULL
           AND exports.access_token_id = {agent.key.id} AND exports.declined_at IS NULL
           AND exports.files_purged_at IS NULL AND exports.expires_at > {now}"
    )
    .select_as::<Copy>()
    .await
}
