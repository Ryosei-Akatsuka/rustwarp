//! コスチュームのサムネイル。
//!
//! ランタイム（scratch-vm）に `Command::GetCostumeThumbnail` を送り、
//! `Event::CostumeThumbnail { target, index, png }` で PNG を受け取る。
//! 受け取ったバイト列は `rw_core::AppState::costume_thumbnails` に入り、
//! ここで egui のテクスチャにする。届くまでは呼び出し側がプレースホルダーを描く。

use std::borrow::Cow;
use std::cell::RefCell;
use std::collections::HashMap;
use std::hash::{Hash, Hasher};

use egui::ImageSource;
use egui::load::Bytes;
use rw_bridge::Runtime;
use rw_core::{AppState, Command, Target};

struct CachedSource {
    ptr: usize,
    len: usize,
    hash: u64,
    source: ImageSource<'static>,
}

thread_local! {
    /// 送信済みのリクエスト `(target_id, costume_index) -> asset_id`（O(1) 検索・更新）。
    static REQUESTED: RefCell<HashMap<(String, usize), String>> = RefCell::new(HashMap::new());
    /// テクスチャ URI のキャッシュ（ポインタ + 長さで O(1) ヒットし、毎フレームの PNG ハッシュを回避）。
    static SOURCES: RefCell<HashMap<(String, usize), CachedSource>> = RefCell::new(HashMap::new());
}

fn png_hash(png: &[u8]) -> u64 {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    png.hash(&mut hasher);
    hasher.finish()
}

/// サムネイルのテクスチャ。まだ届いていなければ `None`。
pub fn source(state: &AppState, target: &str, index: usize) -> Option<ImageSource<'static>> {
    let key = (target.to_owned(), index);
    let png = state.costume_thumbnails.get(&key)?;
    let ptr = png.as_ptr() as usize;
    let len = png.len();
    SOURCES.with(|sources| {
        let mut sources = sources.borrow_mut();
        if let Some(cached) = sources.get(&key)
            && cached.ptr == ptr
            && cached.len == len
        {
            return Some(cached.source.clone());
        }
        let hash = png_hash(png);
        if let Some(cached) = sources.get_mut(&key)
            && cached.hash == hash
        {
            cached.ptr = ptr;
            cached.len = len;
            return Some(cached.source.clone());
        }
        let source = ImageSource::Bytes {
            uri: Cow::Owned(format!(
                "bytes://costume-thumb/{target}/{index}/{hash:x}.png"
            )),
            bytes: Bytes::Shared(png.clone().into()),
        };
        sources.insert(
            key,
            CachedSource {
                ptr,
                len,
                hash,
                source: source.clone(),
            },
        );
        Some(source)
    })
}

/// 1 枚分のサムネイルを（まだなら）要求する。
pub fn request(state: &AppState, rt: &mut dyn Runtime, target: &Target, index: usize) {
    if index >= target.costumes.len() {
        return;
    }
    let key = (target.id.clone(), index);
    if state.costume_thumbnails.contains_key(&key) {
        REQUESTED.with(|requests| {
            requests.borrow_mut().remove(&key);
        });
        return;
    }
    let asset_id = &target.costumes[index].asset_id;
    let is_new = REQUESTED.with(|requests| {
        let mut requests = requests.borrow_mut();
        if requests.get(&key).is_some_and(|old| old == asset_id) {
            return false;
        }
        requests.insert(key, asset_id.clone());
        true
    });
    if is_new {
        rt.send(Command::GetCostumeThumbnail {
            target: target.id.clone(),
            index,
        });
    }
}

/// ペインに出ているすべてのスプライト + ステージの現在のコスチュームを要求する。
pub fn request_visible(state: &AppState, rt: &mut dyn Runtime) {
    for target in &state.targets {
        request(state, rt, target, target.current_costume);
    }
}
