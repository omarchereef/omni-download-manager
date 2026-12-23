//! Small pictures of downloads. Only the ones on the screen, and a few more, stay in memory.
use std::{collections::HashMap, path::Path, sync::Arc, time::UNIX_EPOCH};

use gpui_kit::{Context, RenderImage};
use image::{DynamicImage, Frame};
use odm_core::{Status, View, picture};
use tokio::sync::Semaphore;

use crate::platform;

const SIDE: u32 = 320;
/// More than fit on most screens at once.
const KEEP: usize = 72;

enum Picture {
    Coming,
    None,
    Ready(Arc<RenderImage>),
}

struct Entry {
    picture: Picture,
    /// when it was on the screen for the last time
    used: u64,
}

pub struct Thumbs {
    entries: HashMap<String, Entry>,
    now: u64,
    turns: Arc<Semaphore>,
}

/// The window that shows them.
pub trait HasThumbs: Sized + 'static {
    fn thumbs(&mut self) -> &mut Thumbs;
}

/// An unfinished video shows the picture of its web page, a finished file its own.
fn key(v: &View) -> Option<String> {
    let web = v.thumbnail.starts_with("http");
    match v.status {
        Status::Completed => Some(format!("{}-{}", v.id, v.completed_at)),
        _ if web => Some(format!("{}-web", v.id)),
        _ => None,
    }
}

impl Thumbs {
    pub fn new() -> Self {
        Self {
            entries: HashMap::new(),
            now: 0,
            turns: Arc::new(Semaphore::new(2)),
        }
    }

    /// Called once for every picture of the window.
    pub fn next_frame(&mut self) {
        self.now += 1;
    }

    pub fn get<V: HasThumbs>(&mut self, v: &View, cx: &mut Context<V>) -> Option<Arc<RenderImage>> {
        let key = key(v)?;
        if let Some(e) = self.entries.get_mut(&key) {
            e.used = self.now;
            return match &e.picture {
                Picture::Ready(p) => Some(p.clone()),
                _ => None,
            };
        }
        let entry = Entry {
            picture: Picture::Coming,
            used: self.now,
        };
        self.entries.insert(key.clone(), entry);
        let work = tokio::spawn(make(v.clone(), self.turns.clone()));
        cx.spawn(async move |this, cx| {
            let made = work.await.ok().flatten();
            let _ = this.update(cx, |this, cx| {
                let thumbs = this.thumbs();
                if let Some(e) = thumbs.entries.get_mut(&key) {
                    e.picture = made.map_or(Picture::None, |p| Picture::Ready(Arc::new(p)));
                }
                for old in thumbs.forget() {
                    cx.drop_image(old, None);
                }
                cx.notify();
            });
        })
        .detach();
        None
    }

    /// Takes out what was not on the screen for the longest time.
    fn forget(&mut self) -> Vec<Arc<RenderImage>> {
        let mut ready: Vec<_> = self
            .entries
            .iter()
            .filter(|(_, e)| matches!(e.picture, Picture::Ready(_)))
            .map(|(k, e)| (e.used, k.clone()))
            .collect();
        ready.sort();
        let extra = ready.len().saturating_sub(KEEP);
        let old = ready.into_iter().take(extra);
        old.filter(|(used, _)| *used < self.now)
            .filter_map(|(_, k)| match self.entries.remove(&k)?.picture {
                Picture::Ready(p) => Some(p),
                _ => None,
            })
            .collect()
    }
}

async fn make(v: View, turns: Arc<Semaphore>) -> Option<RenderImage> {
    if v.status != Status::Completed {
        return from_web(&v.thumbnail).await;
    }
    let _turn = turns.acquire().await.ok()?;
    let job = move || kept(&v).map(for_screen);
    tokio::task::spawn_blocking(job).await.ok()?
}

/// The small picture that belongs to a video on a web page.
pub async fn from_web(url: &str) -> Option<RenderImage> {
    let data = picture(url).await?;
    let small = move || Some(image::load_from_memory(&data).ok()?.thumbnail(SIDE, SIDE));
    let small = tokio::task::spawn_blocking(small).await.ok()??;
    Some(for_screen(small))
}

/// Made once per file and kept as a small JPG in the data folder.
fn kept(v: &View) -> Option<DynamicImage> {
    let folder = crate::profile::data_dir().join("thumbs");
    let made = std::fs::metadata(&v.save_path).ok()?.modified().ok()?;
    let made = made.duration_since(UNIX_EPOCH).ok()?.as_millis();
    let file = folder.join(format!("{}-{made}.jpg", v.id));
    if let Ok(p) = image::open(&file) {
        return Some(p);
    }
    let small = platform::thumbnail(Path::new(&v.save_path), SIDE)?;
    let _ = std::fs::create_dir_all(folder);
    let _ = small.to_rgb8().save(file);
    Some(small)
}

fn for_screen(p: DynamicImage) -> RenderImage {
    let mut p = p.into_rgba8();
    // the graphics card wants blue first
    p.pixels_mut().for_each(|c| c.0.swap(0, 2));
    RenderImage::new(vec![Frame::new(p)])
}
