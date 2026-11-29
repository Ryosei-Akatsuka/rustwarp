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

/// 4 秒経過しても届かなかったリクエストは可視時に再要求できるようにする。
const REQUEST_RETRY_SECS: f64 = 4.0;

struct CachedSource {
    generation: u64,
    hash: u64,
    uri: String,
    source: ImageSource<'static>,
}

thread_local! {
    /// 最後に同期したプロジェクト世代。変化したら全キャッシュを破棄する。
    static PROJECT_GEN: Cell<u64> = const { Cell::new(0) };
    /// 再生中のサムネイル要求スロットリング用最終時刻（秒）。
    static LAST_RUNNING_REQUEST: Cell<f64> = const { Cell::new(-1.0) };
    /// 再生中スロットリングで許可したフレームの pass 番号（同一フレーム内の全可視タイルを通す）。
    static RUNNING_ALLOW_PASS: Cell<u64> = const { Cell::new(u64::MAX) };
    /// 送信済みのリクエスト `(target_id, costume_index) -> (asset_id, requested_at)`。
    static REQUESTED: RefCell<HashMap<(String, usize), (String, f64)>> = RefCell::new(HashMap::new());
    /// テクスチャ URI のキャッシュ（単調増加世代 `gen` で ABA 回避 & 毎フレームハッシュ回避）。
    static SOURCES: RefCell<HashMap<(String, usize), CachedSource>> = RefCell::new(HashMap::new());
    /// ターゲットごとの最後に有効だったカレントコスチュームサムネイル（再生中の灰色チラつき防止）。
    static LAST_TARGET_SOURCE: RefCell<HashMap<String, (String, ImageSource<'static>)>> =
        RefCell::new(HashMap::new());
    /// 置換・削除で不要になったテクスチャ URI。次回の `sync_cache` で `ctx.forget_image` する。
    static STALE_URIS: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
}

fn png_hash(png: &[u8]) -> u64 {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    png.hash(&mut hasher);
    hasher.finish()
}

fn uri_still_referenced(uri: &str) -> bool {
    let in_sources = SOURCES.with(|sources| sources.borrow().values().any(|c| c.uri == uri));
    if in_sources {
        return true;
    }
    LAST_TARGET_SOURCE.with(|last| last.borrow().values().any(|(u, _)| u == uri))
}

/// プロジェクト切替・コスチューム編集／削除で不要になったサムネイルの
/// リクエスト状態と GPU テクスチャを解放する。毎フレーム先頭で呼ぶ。
pub fn sync_cache(ctx: &egui::Context, state: &AppState) {
    let _perf = crate::scroll_span("thumbnail-sync");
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
        RUNNING_ALLOW_PASS.with(|p| p.set(u64::MAX));
        REQUESTED.with(|requests| requests.borrow_mut().clear());
        SOURCES.with(|sources| {
            for cached in sources.borrow_mut().drain().map(|(_, v)| v) {
                ctx.forget_image(&cached.uri);
            }
        });
        LAST_TARGET_SOURCE.with(|last| {
            for (uri, _) in last.borrow_mut().drain().map(|(_, v)| v) {
                ctx.forget_image(&uri);
            }
        });
        STALE_URIS.with(|stale| {
            for uri in stale.borrow_mut().drain(..) {
                ctx.forget_image(&uri);
            }
        });
        return;
    }

    REQUESTED.with(|requests| {
        requests.borrow_mut().retain(|(target_id, index), (asset_id, _)| {
            state
                .targets
                .iter()
                .find(|t| t.id == *target_id)
                .and_then(|t| t.costumes.get(*index))
                .is_some_and(|c| c.asset_id == *asset_id)
        });
    });

    let mut candidates = Vec::new();
    LAST_TARGET_SOURCE.with(|last| {
        last.borrow_mut().retain(|target_id, (uri, _)| {
            if state.targets.iter().any(|t| t.id == *target_id) {
                true
            } else {
                candidates.push(uri.clone());
                false
            }
        });
    });
    SOURCES.with(|sources| {
        sources.borrow_mut().retain(|key, cached| {
            if state.costume_thumbnails.contains_key(key) {
                true
            } else {
                candidates.push(cached.uri.clone());
                false
            }
        });
    });
    STALE_URIS.with(|stale| {
        candidates.extend(stale.borrow_mut().drain(..));
    });
    for uri in candidates {
        if !uri_still_referenced(&uri) {
            ctx.forget_image(&uri);
        }
    }
}

/// サムネイルのテクスチャ。まだ届いていなければ `None`
/// （カレントコスチュームの切替直後・再生中は最後に有効だったサムネイルを保持して灰色チラつきを防ぐ）。
pub fn source(state: &AppState, target: &str, index: usize) -> Option<ImageSource<'static>> {
    let key = (target.to_owned(), index);
    let is_current_costume = state
        .targets
        .iter()
        .find(|t| t.id == target)
        .is_some_and(|t| t.current_costume == index && !t.costumes.is_empty());

    let Some(png) = state.costume_thumbnails.get(&key) else {
        if is_current_costume {
            return LAST_TARGET_SOURCE
                .with(|last| last.borrow().get(target).map(|(_, src)| src.clone()));
        }
        return None;
    };
    let generation = state.costume_thumbnail_gen.get(&key).copied().unwrap_or(0);
    let (uri, src) = SOURCES.with(|sources| {
        let mut sources = sources.borrow_mut();
        if let Some(cached) = sources.get(&key)
            && cached.generation == generation
            && generation != 0
        {
            return (cached.uri.clone(), cached.source.clone());
        }
        let hash = png_hash(png);
        if let Some(cached) = sources.get_mut(&key)
            && cached.hash == hash
        {
            cached.generation = generation;
            return (cached.uri.clone(), cached.source.clone());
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
                uri: uri.clone(),
                source: source.clone(),
            },
        ) {
            STALE_URIS.with(|stale| stale.borrow_mut().push(old.uri));
        }
        (uri, source)
    });
    if is_current_costume {
        LAST_TARGET_SOURCE.with(|last| {
            let mut last = last.borrow_mut();
            let same = last.get(target).is_some_and(|(old_uri, _)| *old_uri == uri);
            if !same
                && let Some((old_uri, _)) = last.insert(target.to_owned(), (uri, src.clone()))
            {
                STALE_URIS.with(|stale| stale.borrow_mut().push(old_uri));
            }
        });
    }
    Some(src)
}

fn running_allows_request(ctx: &egui::Context, state: &AppState) -> bool {
    if !state.running {
        LAST_RUNNING_REQUEST.with(|t| t.set(-1.0));
        RUNNING_ALLOW_PASS.with(|p| p.set(u64::MAX));
        return true;
    }
    let pass = ctx.cumulative_pass_nr();
    if RUNNING_ALLOW_PASS.with(|p| p.get() == pass) {
        return true;
    }
    let now = ctx.input(|i| i.time);
    LAST_RUNNING_REQUEST.with(|last| {
        let prev = last.get();
        if prev < 0.0 || now - prev >= 0.33 {
            last.set(now);
            RUNNING_ALLOW_PASS.with(|p| p.set(pass));
            true
        } else {
            false
        }
    })
}

/// 1 枚分のサムネイルを（まだなら）要求する。
pub fn request(state: &AppState, rt: &mut dyn Runtime, target: &Target, index: usize) {
    request_at(0.0, state, rt, target, index);
}

/// 時刻付きで 1 枚分のサムネイルを要求する（可視中に 4 秒以上未着なら再要求可能）。
pub fn request_at(
    now: f64,
    state: &AppState,
    rt: &mut dyn Runtime,
    target: &Target,
    index: usize,
) {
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
        if let Some((old_asset, requested_at)) = requests.get(&key)
            && old_asset == asset_id
            && (now <= 0.0 || now - *requested_at < REQUEST_RETRY_SECS)
        {
            return false;
        }
        requests.insert(key, (asset_id.clone(), now));
        true
    });
    if is_new {
        rt.send(Command::GetCostumeThumbnail {
            target: target.id.clone(),
            index,
        });
    }
}

/// スプライト一覧の可視行（＋プリフェッチ行）から個別にカレントコスチュームを要求する。
pub fn request_target_current(
    ctx: &egui::Context,
    target: &Target,
    state: &AppState,
    rt: &mut dyn Runtime,
) {
    if !running_allows_request(ctx, state) {
        return;
    }
    let now = ctx.input(|i| i.time);
    request_at(now, state, rt, target, target.current_costume);
}

/// ステージと編集中のターゲットの現在のコスチュームのみを要求する。
/// スプライト一覧の可視タイルは `sprite_list` 側から `request_target_current` で要求する。
/// プロジェクト実行中は 30fps アニメーションでのフラッドを防ぐため最大 3 Hz にスロットリングする。
pub fn request_visible(ctx: &egui::Context, state: &AppState, rt: &mut dyn Runtime) {
    sync_cache(ctx, state);
    if !running_allows_request(ctx, state) {
        return;
    }
    let now = ctx.input(|i| i.time);
    if let Some(stage) = state.targets.iter().find(|t| t.is_stage) {
        request_at(now, state, rt, stage, stage.current_costume);
    }
    if let Some(editing) = state.editing()
        && !editing.is_stage
    {
        request_at(now, state, rt, editing, editing.current_costume);
    }
}
