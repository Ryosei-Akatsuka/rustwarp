//! コスチュームのサムネイル。
//!
//! ランタイム（scratch-vm）に `Command::GetCostumeThumbnail` を送り、
//! `Event::CostumeThumbnail { target, index, png }` で PNG を受け取る。
//! 受け取ったバイト列は `rw_core::AppState::costume_thumbnails` に入り、
//! ここで egui のテクスチャにする。届くまでは呼び出し側がプレースホルダーを描く。

use std::borrow::Cow;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::hash::{Hash, Hasher};

use egui::ImageSource;
use egui::load::Bytes;
use rw_bridge::Runtime;
use rw_core::{AppState, Command, Target};


thread_local! {
    /// 送信済みのリクエスト。応答が来ないランタイムでも毎フレーム送らないようにする。
    static REQUESTED: RefCell<HashSet<(String, usize, String)>> = RefCell::new(HashSet::new());
    /// テクスチャ URI のキャッシュ（バイト列は Arc で共有）。
    static SOURCES: RefCell<HashMap<(String, usize, u64), ImageSource<'static>>> =
        RefCell::new(HashMap::new());
}

/// サムネイルのテクスチャ。まだ届いていなければ `None`。
pub fn source(state: &AppState, target: &str, index: usize) -> Option<ImageSource<'static>> {
    let png = state.costume_thumbnails.get(&(target.to_owned(), index))?;
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    png.hash(&mut hasher);
    let hash = hasher.finish();
    let key = (target.to_owned(), index, hash);
    SOURCES.with(|sources| {
        let mut sources = sources.borrow_mut();
        sources.retain(|(id, i, old), _| id != target || *i != index || *old == hash);
        Some(
            sources
                .entry(key)
                .or_insert_with(|| ImageSource::Bytes {
                    uri: Cow::Owned(format!(
                        "bytes://costume-thumb/{target}/{index}/{hash:x}.png"
                    )),
                    bytes: Bytes::Shared(png.clone().into()),
                })
                .clone(),
        )
    })
}

/// 1 枚分のサムネイルを（まだなら）要求する。
pub fn request(state: &AppState, rt: &mut dyn Runtime, target: &Target, index: usize) {
    if index >= target.costumes.len() {
        return;
    }
    if state
        .costume_thumbnails
        .contains_key(&(target.id.clone(), index))
    {
        REQUESTED.with(|requests| {
            requests.borrow_mut().retain(|(id, i, _)| id != &target.id || *i != index);
        });
        return;
    }
    let asset_id = target.costumes[index].asset_id.clone();
    let is_new = REQUESTED.with(|requests| {
        let mut requests = requests.borrow_mut();
        requests.retain(|(id, i, old)| id != &target.id || *i != index || old == &asset_id);
        requests.insert((target.id.clone(), index, asset_id))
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
