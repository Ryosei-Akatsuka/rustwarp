//! コスチュームのサムネイル。
//!
//! ランタイム（scratch-vm）に `Command::GetCostumeThumbnail` を送り、
//! `Event::CostumeThumbnail { target, index, png }` で PNG を受け取る。
//! 受け取ったバイト列は `rw_core::AppState::costume_thumbnails` に入り、
//! ここで egui のテクスチャにする。届くまでは呼び出し側がプレースホルダーを描く。

use std::borrow::Cow;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::hash::{Hash, Hasher};

use egui::ImageSource;
use egui::load::Bytes;
use rw_bridge::Runtime;
use rw_core::{AppState, Command, Target};

struct CachedSource {
    generation: u64,
    hash: u64,
    uri: String,
    source: ImageSource<'static>,
}

thread_local! {
    /// 最後に同期したプロジェクト世代。変化したら全キャッシュを破棄する。
    static PROJECT_GEN: Cell<u64> = const { Cell::new(0) };
    /// 再生中の `request_visible` スロットリング用最終時刻（秒）。
    static LAST_RUNNING_REQUEST: Cell<f64> = const { Cell::new(-1.0) };
    /// 送信済みのリクエスト `(target_id, costume_index) -> asset_id`（O(1) 検索・更新）。
    static REQUESTED: RefCell<HashMap<(String, usize), String>> = RefCell::new(HashMap::new());
    /// テクスチャ URI のキャッシュ（単調増加世代 `gen` で ABA 回避 & 毎フレームハッシュ回避）。
    static SOURCES: RefCell<HashMap<(String, usize), CachedSource>> = RefCell::new(HashMap::new());
    /// 置換・削除で不要になったテクスチャ URI。次回の `sync_cache` で `ctx.forget_image` する。
    static STALE_URIS: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
}

fn png_hash(png: &[u8]) -> u64 {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    png.hash(&mut hasher);
    hasher.finish()
}

/// プロジェクト切替・コスチューム編集／削除で不要になったサムネイルの
/// リクエスト状態と GPU テクスチャを解放する。毎フレーム先頭で呼ぶ。
pub fn sync_cache(ctx: &egui::Context, state: &AppState) {
    let project_changed = PROJECT_GEN.with(|generation| {
        if generation.get() != state.thumbnail_project_gen {
            generation.set(state.thumbnail_project_gen);
            true
        } else {
            false
        }
    });
    if project_changed {
        LAST_RUNNING_REQUEST.with(|t| t.set(-1.0));
        REQUESTED.with(|requests| requests.borrow_mut().clear());
        SOURCES.with(|sources| {
            for cached in sources.borrow_mut().drain().map(|(_, v)| v) {
                ctx.forget_image(&cached.uri);
            }
        });
    } else {
        SOURCES.with(|sources| {
            sources.borrow_mut().retain(|key, cached| {
                if state.costume_thumbnails.contains_key(key) {
                    true
                } else {
                    ctx.forget_image(&cached.uri);
                    false
                }
            });
        });
    }
    STALE_URIS.with(|stale| {
        for uri in stale.borrow_mut().drain(..) {
            ctx.forget_image(&uri);
        }
    });
}

/// サムネイルのテクスチャ。まだ届いていなければ `None`。
pub fn source(state: &AppState, target: &str, index: usize) -> Option<ImageSource<'static>> {
    let key = (target.to_owned(), index);
    let png = state.costume_thumbnails.get(&key)?;
    let generation = state.costume_thumbnail_gen.get(&key).copied().unwrap_or(0);
    SOURCES.with(|sources| {
        let mut sources = sources.borrow_mut();
        if let Some(cached) = sources.get(&key)
            && cached.generation == generation
            && generation != 0
        {
            return Some(cached.source.clone());
        }
        let hash = png_hash(png);
        if let Some(cached) = sources.get_mut(&key)
            && cached.hash == hash
        {
            cached.generation = generation;
            return Some(cached.source.clone());
        }
        let uri = format!("bytes://costume-thumb/{target}/{index}/{hash:x}.png");
        let source = ImageSource::Bytes {
            uri: Cow::Owned(uri.clone()),
            bytes: Bytes::Shared(png.clone().into()),
        };
        if let Some(old) = sources.insert(
            key,
            CachedSource {
                generation,
                hash,
                uri,
                source: source.clone(),
            },
        ) {
            STALE_URIS.with(|stale| stale.borrow_mut().push(old.uri));
        }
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
/// プロジェクト実行中は 30fps アニメーションでのフラッドを防ぐため最大 3 Hz にスロットリングする。
pub fn request_visible(ctx: &egui::Context, state: &AppState, rt: &mut dyn Runtime) {
    sync_cache(ctx, state);
    if state.running {
        let now = ctx.input(|i| i.time);
        let allow = LAST_RUNNING_REQUEST.with(|last| {
            let prev = last.get();
            if prev < 0.0 || now - prev >= 0.33 {
                last.set(now);
                true
            } else {
                false
            }
        });
        if !allow {
            return;
        }
    } else {
        LAST_RUNNING_REQUEST.with(|last| last.set(-1.0));
    }
    for target in &state.targets {
        request(state, rt, target, target.current_costume);
    }
}
