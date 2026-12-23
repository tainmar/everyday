use std::mem;

use async_zip::base::write::ZipFileWriter;
use async_zip::{Compression, ZipDateTimeBuilder, ZipEntry, ZipEntryBuilder};
use laravel::http::Download;
use laravel::prelude::*;
use laravel::storage::{self, NotFound};
use laravel::stream::{Stream, try_stream};
use laravel::time::{Timestamp, civil::Date};
use serde::{Deserialize, Serialize};

use crate::exports::{self, Picture};
use crate::http::handlers::tracks::authorize;
use crate::models::{Alignment, Export, Guides, Subject, Track, User};

const MAKE_VIDEO: &str = include_str!("../../../docs/make-video.py");
const MAX_PICTURE_BYTES: u64 = 25 * 1024 * 1024;

#[derive(Deserialize)]
pub struct Range {
    pub first: i64,
    pub last: i64,
}

/// `photos.json`: with the pictures next to it, everything needed to rebuild the timelapse.
/// `docs/make-video.py`, also in the zip, turns it into an MP4.
#[derive(Serialize)]
struct Listing<'a> {
    track: ListedTrack<'a>,
    frames: Vec<Frame<'a>>,
}

#[derive(Serialize)]
struct ListedTrack<'a> {
    name: &'a str,
    subject: Subject,
    guides: &'a Guides,
}

#[derive(Serialize)]
struct Frame<'a> {
    file: String,
    taken_on: Date,
    captured_at: Timestamp,
    alignment: &'a Option<Alignment>,
    note: &'a Option<String>,
}

/// Pictures `first` to `last` of an export. Every part lists all the pictures, so unpacking them all
/// into one folder gives the same result in any order.
///
/// Reached through a signed link, so a script can use it without holding the API key. The link stops
/// working when the export expires, is stopped, or its API key is revoked.
pub async fn show(export: Export, Params(range): Params<Range>) -> laravel::Result<Download> {
    laravel::abort_unless(export.is_open(), 410)?;
    let user = User::find_or_fail(export.user_id).await?;
    let track = Track::find_or_fail(export.track_id).await?;
    authorize(&user, &track).await?;

    let mut pictures = exports::pictures(&export).await?;
    let listing = serde_json::to_vec_pretty(&Listing {
        track: ListedTrack {
            name: &track.name,
            subject: track.subject,
            guides: &track.guides,
        },
        frames: pictures
            .iter()
            .map(|picture| Frame {
                file: file_of(picture),
                taken_on: picture.taken_on,
                captured_at: picture.captured_at,
                alignment: &picture.alignment,
                note: &picture.note,
            })
            .collect(),
    })?;
    pictures.retain(|picture| (range.first..=range.last).contains(&picture.position));

    let name = format!("everyday-{}-{}.zip", range.first, range.last);
    Ok(Download::try_stream(name, zip(export, listing, pictures)))
}

/// Made while it downloads, one picture in memory at a time: no temporary file, nothing to erase.
fn zip(export: Export, listing: Vec<u8>, pictures: Vec<Picture>) -> impl Stream<Item = laravel::Result<Vec<u8>>> {
    try_stream! {
        let today = laravel::now().date();
        let mut zip = ZipFileWriter::new(Vec::new());
        zip.write_entry_whole(entry("photos.json", today), &listing).await?;
        zip.write_entry_whole(entry("make-video.py", today), MAKE_VIDEO.as_bytes()).await?;

        for picture in pictures {
            // Stopping an export also cuts the download already running...
            let is_open = Export::query().filter(Export::id.eq(export.id) & Export::open()).exists().await?;
            laravel::abort_unless(is_open, 410)?;
            let bytes = match storage::get_with_limit(&picture.path, MAX_PICTURE_BYTES).await {
                // Erased since the listing was made...
                Err(error) if error.is::<NotFound>() => continue,
                bytes => bytes?,
            };
            zip.write_entry_whole(entry(&file_of(&picture), picture.taken_on), &bytes).await?;
            // A slow client can take minutes over the next line...
            drop(bytes);
            yield mem::take(zip.inner_mut());
        }

        yield zip.close().await?;
    }
}

/// Numbered in playback order, so a plain directory listing is already the video's order.
fn file_of(picture: &Picture) -> String {
    let extension = picture.path.rsplit_once('.').map_or("jpg", |(_, extension)| extension);
    format!("photos/{:05}_{}.{extension}", picture.position, picture.taken_on)
}

/// Pictures are compressed already, so everything is stored as is. Zip dates start in 1980.
fn entry(name: &str, date: Date) -> ZipEntry {
    let date = ZipDateTimeBuilder::new()
        .year(i32::from(date.year()).clamp(1980, 2107))
        .month(date.month() as u32)
        .day(date.day() as u32);
    ZipEntryBuilder::new(name.into(), Compression::Stored)
        .last_modification_date(date.build())
        .unix_permissions(0o644)
        .build()
}
