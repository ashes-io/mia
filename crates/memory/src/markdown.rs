//! Deterministic Markdown projection, line-diff CAS writeback, and one-time lossless migration
//! from legacy Markdown memory files into the canonical `memory.db` store.

use std::{
    collections::HashMap,
    ffi::OsStr,
    fs, io,
    path::Path,
    sync::{Arc, Mutex, PoisonError},
};

use jiff::{SignedDuration, Timestamp};
use mia_domain::{
    BotId, MemoryKind, MemoryRecord, MemoryScope, MemorySource, MemoryStatus, MemoryTier,
    MemoryTrust, ProjectId, Space, Written, canonical_content, default_importance, is_valid_topic,
    normalize_fragment,
};
use rusqlite::{OptionalExtension, params};
use uuid::Uuid;

use crate::{
    hygiene::sanitize_and_validate,
    search::{CachedItem, tokenize_for_fts},
    store::{
        MemoryStore, MemoryStoreError, insert_record, mark_deleted, mark_superseded, ms_to_ts,
        scope_to_cols, sha256_hex, tier_as_str, ts_to_ms, validate_optional_topic,
    },
};

impl MemoryStore {
    /// Projects all active non-expired records in `(scope, tier, topic)` into a deterministic
    /// Markdown sheet with `changed_at` equal to the latest update timestamp.
    pub fn render_markdown(
        &self,
        scope: &MemoryScope,
        tier: MemoryTier,
        topic: Option<&str>,
        now: Timestamp,
    ) -> Result<Option<Written>, MemoryStoreError> {
        let topic = validate_optional_topic(topic)?;
        let cache = self.cache.read().unwrap_or_else(PoisonError::into_inner);
        let mut items: Vec<&CachedItem> = cache
            .items
            .values()
            .filter(|item| {
                item.scope == *scope
                    && item.tier == tier
                    && item.topic == topic
                    && !item.is_expired(now)
            })
            .collect();
        if items.is_empty() {
            return Ok(None);
        }
        items.sort_by(|a, b| {
            a.sort_order
                .cmp(&b.sort_order)
                .then_with(|| a.created_at.cmp(&b.created_at))
                .then_with(|| a.id.cmp(&b.id))
        });
        let latest = items.iter().map(|item| item.updated_at).max();
        let body = items
            .iter()
            .map(|item| item.content.as_str())
            .collect::<Vec<_>>()
            .join("\n");
        Ok(Some(Written {
            text: format!("{body}\n"),
            changed_at: latest,
        }))
    }

    /// Atomically applies a compare-and-swap Markdown edit from the user to `(scope, tier, topic)`.
    /// Unchanged lines retain their existing IDs and metadata; added lines become `UserVerified`
    /// records; removed lines are soft-deleted; single-line replacements supersede their prior row.
    pub fn apply_markdown_cas(
        &self,
        scope: &MemoryScope,
        tier: MemoryTier,
        topic: Option<&str>,
        seen: Option<&str>,
        text: &str,
        now: Timestamp,
    ) -> Result<bool, MemoryStoreError> {
        let topic_str = validate_optional_topic(topic)?;
        let effective_tier = if scope.is_session() {
            MemoryTier::ShortTerm
        } else {
            tier
        };
        let lock = self.markdown_lock(scope, effective_tier, &topic_str);
        let _guard = lock.lock().unwrap_or_else(PoisonError::into_inner);

        let current = self.render_markdown(scope, effective_tier, topic, now)?;
        let current_text = current.as_ref().map(|w| w.text.as_str());
        if !cas_matches(current_text, seen) {
            return Err(MemoryStoreError::Changed);
        }

        let normalized = normalize_fragment(text);
        let incoming_lines: Vec<String> = if normalized.is_empty() {
            Vec::new()
        } else {
            let mut out = Vec::new();
            for line in normalized.lines() {
                if line.trim().is_empty() {
                    continue;
                }
                out.push(sanitize_and_validate(line, MemorySource::User)?);
            }
            out
        };

        let now_ms = ts_to_ms(now);
        let expires_at = (effective_tier == MemoryTier::ShortTerm)
            .then(|| now + SignedDuration::from_hours(i64::from(scope.default_ttl_days()) * 24));

        let mut conn = self.writer.lock().unwrap_or_else(PoisonError::into_inner);
        let tx = conn.transaction()?;

        // Load existing active records in display order.
        let existing = load_scope_bucket(&tx, scope, effective_tier, &topic_str, now_ms)?;
        let existing_contents: Vec<&str> = existing.iter().map(|r| r.content.as_str()).collect();
        let incoming_refs: Vec<&str> = incoming_lines.iter().map(String::as_str).collect();
        if existing_contents == incoming_refs {
            return Ok(false);
        }

        // Match unchanged lines by exact text so IDs, access counts, and citations are preserved.
        let mut available: HashMap<String, Vec<usize>> = HashMap::new();
        for (idx, rec) in existing.iter().enumerate() {
            available.entry(rec.content.clone()).or_default().push(idx);
        }

        let mut matched_existing: Vec<bool> = vec![false; existing.len()];
        let mut matched_incoming: Vec<Option<usize>> = vec![None; incoming_lines.len()];
        for (in_idx, line) in incoming_lines.iter().enumerate() {
            if let Some(indices) = available.get_mut(line)
                && !indices.is_empty()
            {
                let ex_idx = indices.remove(0);
                matched_existing[ex_idx] = true;
                matched_incoming[in_idx] = Some(ex_idx);
            }
        }

        let unmatched_old: Vec<usize> = matched_existing
            .iter()
            .enumerate()
            .filter_map(|(idx, &used)| (!used).then_some(idx))
            .collect();
        let mut unmatched_old_iter = unmatched_old.into_iter();

        let mut removed_ids = Vec::new();
        let mut added_cache = Vec::new();

        for (new_order, (line, kept_idx)) in incoming_lines
            .iter()
            .zip(matched_incoming.iter())
            .enumerate()
        {
            if let Some(ex_idx) = *kept_idx {
                let rec = &existing[ex_idx];
                tx.execute(
                    "UPDATE memory_items SET sort_order = ?1 WHERE id = ?2",
                    params![new_order as i64, rec.id.to_string()],
                )?;
                if let Some(cached) =
                    crate::store::load_cached_item_by_id(&tx, rec.id, &*self.embedder)?
                {
                    added_cache.push(cached);
                }
            } else {
                let supersedes = unmatched_old_iter.next().map(|idx| existing[idx].id);
                let new_id = mia_domain::MemoryId::new();
                let content_hash = sha256_hex(&canonical_content(line));
                let vector = self.embedder.embed(line);
                let fts = tokenize_for_fts(&topic_str, None, &[], line);
                let record = MemoryRecord {
                    id: new_id,
                    scope: scope.clone(),
                    tier: effective_tier,
                    kind: MemoryKind::Semantic,
                    topic: topic_str.clone(),
                    slot_key: None,
                    content: line.clone(),
                    citations: Vec::new(),
                    importance: default_importance(
                        MemorySource::User,
                        effective_tier,
                        MemoryKind::Semantic,
                        false,
                    ),
                    pinned: false,
                    access_count: 0,
                    distinct_sessions: 0,
                    promotion_candidate: false,
                    status: MemoryStatus::Active,
                    supersedes_id: supersedes,
                    superseded_by: None,
                    promoted_from_id: None,
                    source: MemorySource::User,
                    source_bot: None,
                    source_session: None,
                    trust: MemoryTrust::UserVerified,
                    created_at: now,
                    updated_at: now,
                    last_accessed_at: now,
                    expires_at,
                };
                insert_record(
                    &tx,
                    &record,
                    &content_hash,
                    new_order as i64,
                    &fts,
                    self.embedder.model_id(),
                    &vector,
                )?;
                if let Some(old_id) = supersedes {
                    mark_superseded(&tx, old_id, new_id, now_ms)?;
                    removed_ids.push(old_id);
                }
                added_cache.push(CachedItem::from_record(&record, new_order as i64, vector));
            }
        }

        for remaining_old_idx in unmatched_old_iter {
            let old_id = existing[remaining_old_idx].id;
            mark_deleted(&tx, old_id, now_ms)?;
            removed_ids.push(old_id);
        }

        tx.commit()?;

        {
            let mut cache = self.cache.write().unwrap_or_else(PoisonError::into_inner);
            for id in removed_ids {
                cache.items.remove(&id);
            }
            for item in added_cache {
                cache.items.insert(item.id, item);
            }
        }

        Ok(true)
    }

    /// One-time idempotent lossless migration importing legacy `MEMORY.md` and `memory/<topic>.md`
    /// files from `<data_dir>/{projects,spaces,bots}` into `memory.db`, leaving original files on
    /// disk untouched as backup.
    pub fn import_legacy_markdown(
        &self,
        data_dir: &Path,
        now: Timestamp,
    ) -> Result<usize, MemoryStoreError> {
        {
            let conn = self.writer.lock().unwrap_or_else(PoisonError::into_inner);
            let done: Option<String> = conn
                .query_row(
                    "SELECT value FROM memory_meta WHERE key = 'legacy_import_done'",
                    [],
                    |row| row.get(0),
                )
                .optional()?;
            if done.as_deref() == Some("1") {
                return Ok(0);
            }
        }

        let sources = discover_legacy_markdown_files(data_dir)?;
        let mut imported = 0_usize;

        for (scope, topic, text, modified) in sources {
            let ts = modified.unwrap_or(now);
            let normalized = normalize_fragment(&text);
            if normalized.is_empty() {
                continue;
            }
            let topic_str = match topic {
                Some(ref t) if is_valid_topic(t) => t.clone(),
                None => String::new(),
                Some(_) => continue,
            };
            let mut conn = self.writer.lock().unwrap_or_else(PoisonError::into_inner);
            let tx = conn.transaction()?;
            let mut added_cache = Vec::new();

            for (order, line) in normalized.lines().enumerate() {
                if line.trim().is_empty() {
                    continue;
                }
                let Ok(clean) = sanitize_and_validate(line, MemorySource::LegacyImport) else {
                    continue;
                };
                let hash = sha256_hex(&canonical_content(&clean));
                let cols = scope_to_cols(&scope);
                let already: Option<String> = tx
                    .query_row(
                        "SELECT id FROM memory_items
                         WHERE status = 'active'
                           AND scope_kind = ?1
                           AND scope_project IS ?2
                           AND scope_template IS ?3
                           AND scope_bot IS ?4
                           AND scope_session IS ?5
                           AND tier = 'long_term'
                           AND topic = ?6
                           AND content_hash = ?7
                         LIMIT 1",
                        params![
                            cols.kind,
                            cols.project,
                            cols.template,
                            cols.bot,
                            cols.session,
                            &topic_str,
                            &hash,
                        ],
                        |row| row.get(0),
                    )
                    .optional()?;
                if already.is_some() {
                    continue;
                }

                let vector = self.embedder.embed(&clean);
                let fts = tokenize_for_fts(&topic_str, None, &[], &clean);
                let record = MemoryRecord {
                    id: mia_domain::MemoryId::new(),
                    scope: scope.clone(),
                    tier: MemoryTier::LongTerm,
                    kind: MemoryKind::Semantic,
                    topic: topic_str.clone(),
                    slot_key: None,
                    content: clean,
                    citations: Vec::new(),
                    importance: default_importance(
                        MemorySource::LegacyImport,
                        MemoryTier::LongTerm,
                        MemoryKind::Semantic,
                        false,
                    ),
                    pinned: false,
                    access_count: 0,
                    distinct_sessions: 0,
                    promotion_candidate: false,
                    status: MemoryStatus::Active,
                    supersedes_id: None,
                    superseded_by: None,
                    promoted_from_id: None,
                    source: MemorySource::LegacyImport,
                    source_bot: match scope {
                        MemoryScope::Bot(space) => Some(space.bot),
                        _ => None,
                    },
                    source_session: None,
                    trust: MemoryTrust::UserVerified,
                    created_at: ts,
                    updated_at: ts,
                    last_accessed_at: ts,
                    expires_at: None,
                };
                insert_record(
                    &tx,
                    &record,
                    &hash,
                    order as i64,
                    &fts,
                    self.embedder.model_id(),
                    &vector,
                )?;
                added_cache.push(CachedItem::from_record(&record, order as i64, vector));
                imported += 1;
            }
            tx.commit()?;

            if !added_cache.is_empty() {
                let mut cache = self.cache.write().unwrap_or_else(PoisonError::into_inner);
                for item in added_cache {
                    cache.items.insert(item.id, item);
                }
            }
        }

        let conn = self.writer.lock().unwrap_or_else(PoisonError::into_inner);
        conn.execute(
            "INSERT INTO memory_meta (key, value) VALUES ('legacy_import_done', '1')
             ON CONFLICT (key) DO UPDATE SET value = excluded.value",
            [],
        )?;
        Ok(imported)
    }

    fn markdown_lock(&self, scope: &MemoryScope, tier: MemoryTier, topic: &str) -> Arc<Mutex<()>> {
        let key = format!("{scope:?}:{}:{topic}", tier_as_str(tier));
        let mut map = self
            .markdown_locks
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        map.entry(key)
            .or_insert_with(|| Arc::new(Mutex::new(())))
            .clone()
    }
}

fn cas_matches(current: Option<&str>, seen: Option<&str>) -> bool {
    match (current, seen) {
        (None, None) => true,
        (Some(cur), Some(s)) => cur == s || cur.trim_end_matches('\n') == s.trim_end_matches('\n'),
        (None, Some(s)) => s.trim().is_empty(),
        (Some(_), None) => false,
    }
}

fn load_scope_bucket(
    conn: &rusqlite::Connection,
    scope: &MemoryScope,
    tier: MemoryTier,
    topic: &str,
    now_ms: i64,
) -> Result<Vec<MemoryRecord>, MemoryStoreError> {
    let cols = scope_to_cols(scope);
    let mut stmt = conn.prepare(
        "SELECT id, content, created_at, updated_at, last_accessed_at, expires_at
         FROM memory_items
         WHERE status = 'active'
           AND scope_kind = ?1
           AND scope_project IS ?2
           AND scope_template IS ?3
           AND scope_bot IS ?4
           AND scope_session IS ?5
           AND tier = ?6
           AND topic = ?7
           AND (pinned = 1 OR expires_at IS NULL OR expires_at > ?8)
         ORDER BY sort_order ASC, created_at ASC, id ASC",
    )?;
    let mut rows = stmt.query(params![
        cols.kind,
        cols.project,
        cols.template,
        cols.bot,
        cols.session,
        tier_as_str(tier),
        topic,
        now_ms,
    ])?;
    let mut out = Vec::new();
    while let Some(row) = rows.next()? {
        let id_str: String = row.get(0)?;
        let id = mia_domain::MemoryId::from(
            Uuid::parse_str(&id_str).map_err(|e| MemoryStoreError::Corrupt(e.to_string()))?,
        );
        out.push(MemoryRecord {
            id,
            scope: scope.clone(),
            tier,
            kind: MemoryKind::Semantic,
            topic: topic.to_owned(),
            slot_key: None,
            content: row.get(1)?,
            citations: Vec::new(),
            importance: 0.85,
            pinned: false,
            access_count: 0,
            distinct_sessions: 0,
            promotion_candidate: false,
            status: MemoryStatus::Active,
            supersedes_id: None,
            superseded_by: None,
            promoted_from_id: None,
            source: MemorySource::User,
            source_bot: None,
            source_session: None,
            trust: MemoryTrust::UserVerified,
            created_at: ms_to_ts(row.get(2)?),
            updated_at: ms_to_ts(row.get(3)?),
            last_accessed_at: ms_to_ts(row.get(4)?),
            expires_at: row.get::<_, Option<i64>>(5)?.map(ms_to_ts),
        });
    }
    Ok(out)
}

type LegacyEntry = (MemoryScope, Option<String>, String, Option<Timestamp>);

fn discover_legacy_markdown_files(data_dir: &Path) -> io::Result<Vec<LegacyEntry>> {
    let mut out = Vec::new();

    // 1. projects/<project_uuid>/MEMORY.md & memory/<topic>.md
    for (uuid, folder) in uuid_subdirs(&data_dir.join("projects"))? {
        collect_folder_markdown(
            MemoryScope::Project(ProjectId::from(uuid)),
            &folder,
            &mut out,
        )?;
    }

    // 2. bots/<bot_uuid>/MEMORY.md & memory/<topic>.md (general bot memory)
    for (uuid, folder) in uuid_subdirs(&data_dir.join("bots"))? {
        collect_folder_markdown(
            MemoryScope::Bot(Space::without_project(BotId::from(uuid))),
            &folder,
            &mut out,
        )?;
    }

    // 3. spaces/<project_uuid>/<bot_uuid>/MEMORY.md & memory/<topic>.md
    for (proj_uuid, proj_folder) in uuid_subdirs(&data_dir.join("spaces"))? {
        let project = ProjectId::from(proj_uuid);
        for (bot_uuid, bot_folder) in uuid_subdirs(&proj_folder)? {
            let space = Space::in_project(BotId::from(bot_uuid), project);
            collect_folder_markdown(MemoryScope::Bot(space), &bot_folder, &mut out)?;
        }
    }

    Ok(out)
}

fn uuid_subdirs(root: &Path) -> io::Result<Vec<(Uuid, std::path::PathBuf)>> {
    let entries = match fs::read_dir(root) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        res => res?,
    };
    let mut out = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        if let Some(name) = path.file_name().and_then(OsStr::to_str)
            && let Ok(uuid) = Uuid::parse_str(name)
        {
            out.push((uuid, path));
        }
    }
    Ok(out)
}

fn collect_folder_markdown(
    scope: MemoryScope,
    folder: &Path,
    out: &mut Vec<LegacyEntry>,
) -> io::Result<()> {
    let main_path = folder.join("MEMORY.md");
    if let Some((text, ts)) = read_optional_utf8(&main_path)? {
        out.push((scope.clone(), None, text, ts));
    }
    let topics_dir = folder.join("memory");
    let entries = match fs::read_dir(&topics_dir) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
        res => res?,
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let Some(topic) = path
            .file_name()
            .and_then(OsStr::to_str)
            .and_then(|name| name.strip_suffix(".md"))
        else {
            continue;
        };
        if !is_valid_topic(topic) {
            continue;
        }
        if let Some((text, ts)) = read_optional_utf8(&path)? {
            out.push((scope.clone(), Some(topic.to_owned()), text, ts));
        }
    }
    Ok(())
}

fn read_optional_utf8(path: &Path) -> io::Result<Option<(String, Option<Timestamp>)>> {
    let bytes = match fs::read(path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        res => res?,
    };
    let Ok(text) = String::from_utf8(bytes) else {
        return Ok(None);
    };
    let modified = path
        .metadata()
        .ok()
        .and_then(|m| m.modified().ok())
        .and_then(|t| Timestamp::try_from(t).ok());
    Ok(Some((text, modified)))
}
