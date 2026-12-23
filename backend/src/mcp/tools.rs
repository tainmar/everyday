use laravel::prelude::*;
use laravel::str::Uuid;
use laravel::time::civil::Date;
use laravel::url;
use rmcp::ErrorData;
use rmcp::handler::server::common::schema_for_type;
use rmcp::model::{CallToolRequestParams, CallToolResult, ContentBlock, Tool, ToolAnnotations};
use rmcp::schemars::{self, JsonSchema};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use super::{Agent, previews::preview};
use crate::exports::{self, LIFETIME_HOURS, Pictures};
use crate::http::handlers::export_zips;
use crate::http::handlers::tracks::authorize;
use crate::models::{Export, ExportPhoto, ExportStatus, Photo, Track};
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
        description = "one_per_day (default) keeps one picture a day, the first with a clear face, which makes the smoothest timelapse. every_photo keeps them all."
    )]
    pictures: Pictures,
}

#[derive(Deserialize, JsonSchema)]
struct GetExport {
    #[schemars(with = "String", description = "The export_id returned by export_photos.")]
    export_id: Uuid,
}

pub fn all() -> Vec<Tool> {
    vec![
        tool::<NoArguments>(
            "list_tracks",
            "List tracks",
            "List the person's tracks: name, subject, number of photos, first and last day, and whether the pictures can be opened at once or first need approval on their phone.",
            true,
        ),
        tool::<ListPhotos>(
            "list_photos",
            "List photos",
            "List a track's photos in order, without the pictures: id, day, time, note, and whether the picture can be viewed now.",
            true,
        ),
        tool::<ViewPhotos>(
            "view_photos",
            "View photos",
            "Look at up to 6 pictures, reduced in size. For full pictures or a video, use export_photos.",
            true,
        ),
        tool::<ExportPhotos>(
            "export_photos",
            "Export photos",
            "Prepare a track's pictures for download, for example to make a timelapse video. If they live on the person's phone, this sends a request they must approve in the Everyday app. The export is erased after 24 hours. Follow with get_export.",
            false,
        ),
        tool::<GetExport>(
            "get_export",
            "Check an export",
            "Check an export. Once ready, returns links to zip files holding the pictures in order, their dates, notes and face positions, and a script that turns them into an MP4 with the faces aligned.",
            true,
        ),
    ]
}

fn tool<T: JsonSchema + 'static>(
    name: &'static str,
    title: &'static str,
    description: &'static str,
    read_only: bool,
) -> Tool {
    Tool::new(name, description, schema_for_type::<T>())
        .with_title(title)
        .with_annotations(
            ToolAnnotations::new()
                .read_only(read_only)
                .destructive(false)
                .open_world(false),
        )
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
    let mut tracks = Track::visible_to(&agent.user).await?;
    tracks.load_count(Track::live_photos).await?;
    tracks.load_min(Track::live_photos, Photo::taken_on).await?;
    tracks.load_max(Track::live_photos, Photo::taken_on).await?;

    let tracks: Vec<Value> = tracks
        .into_iter()
        .map(|track| {
            json!({
                "track_id": track.id,
                "name": track.name,
                "subject": track.subject,
                "shared_by_someone_else": track.user_id != agent.user.id,
                "photos": track.live_photos.count(),
                "first_day": track.live_photos.min(Photo::taken_on),
                "last_day": track.live_photos.max(Photo::taken_on),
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
    let page = track
        .playback(input.from, input.to)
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
                "face_found": photo.has_usable_face(),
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
        .playback(None, None)
        .filter(Photo::id.is_in(&input.photo_ids))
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
            .and_then(|copy| copy.path.clone());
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
                "{label}: can't be shown here (HEIC, or too large). export_photos gives the original file."
            ))),
        }
    }
    Ok(CallToolResult::success(content))
}

async fn export_photos(agent: &Agent, input: ExportPhotos) -> laravel::Result<CallToolResult> {
    let track = visible_track(agent, input.track_id).await?;
    let export = exports::create(&agent.user, &track, &agent.key, input.from, input.to, input.pictures).await?;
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
            let mut zips = Vec::new();
            for part in exports::zips(&exports::pictures(&export).await?) {
                let range = (export.id, part[0].position, part[part.len() - 1].position);
                zips.push(json!({
                    "url": url::temporary_signed_route(export_zips::show, LIFETIME_HOURS.hours(), range)?,
                    "pictures": part.len(),
                    "megabytes": part.iter().map(|picture| picture.byte_size).sum::<i64>() / 1_000_000 + 1,
                }));
            }
            answer["zips"] = json!(zips);
            json!(
                "Download every zip and unpack them all into one folder. For each: curl -fsSo part.zip 'URL' && python3 -m zipfile -e part.zip everyday. photos.json lists the pictures in order, for whatever you want to do with them. To make the aligned video: python3 everyday/make-video.py -o timelapse.mp4 (needs ffmpeg and Pillow; see --help for speed, size, dates and music). The links work without a key, so share them with nobody but the person. If you can't run commands, give the person the links, or tell them the Everyday app makes the same video from the track's player."
            )
        }
    };
    reply(answer)
}

async fn visible_track(agent: &Agent, id: Uuid) -> laravel::Result<Track> {
    let track = Track::find_or_fail(id).await?;
    authorize(&agent.user, &track).await?;
    Ok(track)
}

/// Copies this key was already given in an export that is still open.
async fn exported_copies(agent: &Agent, photos: &[Photo]) -> laravel::Result<Vec<ExportPhoto>> {
    let ids: Vec<Uuid> = photos.iter().map(|photo| photo.id).collect();
    ExportPhoto::query()
        .filter(ExportPhoto::photo_id.is_in(&ids) & ExportPhoto::path.is_not_null())
        .has_where(
            ExportPhoto::export,
            Export::access_token_id.eq(agent.key.id) & Export::open(),
        )
        .get()
        .await
}
