//! Pre-tokenized 3-column FTS5 indexing, safe query construction, and pre-filtered hybrid RRF
//! reranking over dense vector and lexical search lists.

use std::collections::{HashMap, HashSet};

use jiff::Timestamp;
use mia_domain::{
    BotFile, MemoryHit, MemoryId, MemoryKind, MemoryScope, MemoryTier, salience_score, scope_prior,
};

use crate::embed::{cosine_similarity, tokenize_bilingual};

/// RRF damping constant.
const RRF_K: f32 = 60.0;

/// Weight for dense vector rank in hybrid RRF.
const WEIGHT_VECTOR: f32 = 1.0;

/// Weight for lexical BM25 rank in hybrid RRF.
const WEIGHT_LEXICAL: f32 = 1.2;

/// Minimum cosine similarity required for a candidate to enter the vector ranking list.
pub const MIN_VECTOR_COSINE: f32 = 0.12;

/// Stricter cosine floor required when a candidate has neither a lexical match nor an exact
/// substring match, filtering out random Count-Sketch hash collisions on short queries.
pub const MIN_VECTOR_ONLY_COSINE: f32 = 0.22;

/// Maximum candidates drawn from each retriever before RRF fusion.
pub const CANDIDATE_POOL: usize = 50;

/// Exact-substring match tie-breaker bonus.
const EXACT_SUBSTRING_BONUS: f32 = 0.15;

/// Pre-tokenized columns stored in the SQLite FTS5 virtual table so 1- and 2-character CJK terms
/// and split code identifiers rank natively under SQLite `bm25()`.
#[derive(Clone, Debug, Default)]
pub struct FtsColumns {
    pub title_tokens: String,
    pub body_bigrams: String,
    pub body_unigrams: String,
}

/// Builds the 3 pre-tokenized FTS5 columns for a memory record.
pub fn tokenize_for_fts(
    topic: &str,
    slot_key: Option<&str>,
    citations: &[String],
    content: &str,
) -> FtsColumns {
    let mut title_parts = Vec::new();
    for piece in std::iter::once(topic)
        .chain(slot_key)
        .chain(citations.iter().map(String::as_str))
    {
        if piece.trim().is_empty() {
            continue;
        }
        let tok = tokenize_bilingual(piece);
        title_parts.extend(tok.latin_exact);
        title_parts.extend(tok.latin_parts);
        title_parts.extend(tok.cjk_bigrams);
        title_parts.extend(tok.cjk_unigrams);
    }

    let body = tokenize_bilingual(content);
    let mut bigram_parts = Vec::new();
    bigram_parts.extend(body.latin_exact);
    bigram_parts.extend(body.latin_parts);
    bigram_parts.extend(body.cjk_bigrams);
    for stem in body.concept_stems {
        bigram_parts.push(format!("stem_{stem}"));
    }

    FtsColumns {
        title_tokens: title_parts.join(" "),
        body_bigrams: bigram_parts.join(" "),
        body_unigrams: body.cjk_unigrams.join(" "),
    }
}

/// Builds a syntax-safe FTS5 `MATCH` expression with double-quoted `OR`-joined bilingual tokens.
/// Returns `None` if the query yields no searchable tokens.
pub fn build_fts_query(raw_query: &str) -> Option<String> {
    let tok = tokenize_bilingual(raw_query);
    let mut terms: Vec<String> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();

    let mut push = |term: String| {
        let clean: String = term
            .chars()
            .filter(|ch| !ch.is_control() && *ch != '"')
            .collect();
        if !clean.is_empty() && seen.insert(clean.clone()) {
            terms.push(format!("\"{clean}\""));
        }
    };

    for t in tok.latin_exact {
        push(t);
    }
    for t in tok.latin_parts {
        push(t);
    }
    let no_bigrams = tok.cjk_bigrams.is_empty();
    for t in tok.cjk_bigrams {
        push(t);
    }
    // Always include CJK unigrams when bigrams are absent (1-char queries like "锁"), or when the
    // query has short CJK terms so single-char matches still surface at lower BM25 weight.
    if no_bigrams || tok.cjk_unigrams.len() <= 4 {
        for t in tok.cjk_unigrams {
            push(t);
        }
    }
    for stem in tok.concept_stems {
        push(format!("stem_{stem}"));
    }

    if terms.is_empty() {
        None
    } else {
        Some(terms.join(" OR "))
    }
}

/// Compact in-memory representation of an active memory record held in `MemoryCache`.
#[derive(Clone, Debug)]
pub struct CachedItem {
    pub id: MemoryId,
    pub scope: MemoryScope,
    pub tier: MemoryTier,
    pub kind: MemoryKind,
    pub topic: String,
    pub slot_key: Option<String>,
    pub content: String,
    pub content_lower: String,
    pub citations: Vec<String>,
    pub importance: f32,
    pub pinned: bool,
    pub access_count: u32,
    pub distinct_sessions: u32,
    pub promotion_candidate: bool,
    pub sort_order: i64,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
    pub last_accessed_at: Timestamp,
    pub expires_at: Option<Timestamp>,
    pub vector: Vec<f32>,
    pub lexical_terms: HashSet<String>,
}

impl CachedItem {
    pub fn is_expired(&self, now: Timestamp) -> bool {
        !self.pinned && self.expires_at.is_some_and(|exp| exp <= now)
    }

    pub fn salience(&self, now: Timestamp) -> f32 {
        let age_secs = now.duration_since(self.last_accessed_at).as_secs_f32();
        let age_days = (age_secs / 86_400.0).max(0.0);
        salience_score(
            self.tier,
            self.kind,
            self.importance,
            self.pinned,
            self.access_count,
            age_days,
        )
    }

    /// Maps this record's scope, tier, and topic to its projected [`BotFile`] when applicable.
    pub fn projected_file(&self) -> Option<BotFile> {
        let topic = (!self.topic.is_empty()).then(|| self.topic.clone());
        match (&self.scope, self.tier, topic) {
            (MemoryScope::Bot(_), MemoryTier::LongTerm, None) => Some(BotFile::Memory),
            (MemoryScope::Bot(_), MemoryTier::ShortTerm, None) => Some(BotFile::ShortTermMemory),
            (MemoryScope::Bot(_), _, Some(topic)) => Some(BotFile::Topic(topic)),
            (MemoryScope::Project(_), MemoryTier::LongTerm, None) => Some(BotFile::ProjectMemory),
            (MemoryScope::Project(_), MemoryTier::ShortTerm, None) => {
                Some(BotFile::ProjectShortTermMemory)
            }
            (MemoryScope::Project(_), _, Some(topic)) => Some(BotFile::ProjectTopic(topic)),
            _ => None,
        }
    }
}

/// Fuses pre-filtered dense vector candidates and lexical BM25 ranks via weighted RRF (`k = 60`),
/// scope priority, bounded salience modulation, and exact-substring bonus.
pub fn fuse_hybrid_results(
    query_text: &str,
    query_vec: &[f32],
    candidates: &[&CachedItem],
    lexical_ranks: &HashMap<MemoryId, usize>,
    now: Timestamp,
    limit: usize,
) -> Vec<MemoryHit> {
    if candidates.is_empty() || limit == 0 {
        return Vec::new();
    }

    let query_lower = query_text.trim().to_lowercase();

    // 1. Score vector similarities over pre-filtered candidates and rank top CANDIDATE_POOL.
    let mut vec_scored: Vec<(MemoryId, f32)> = candidates
        .iter()
        .filter_map(|item| {
            let cos = cosine_similarity(query_vec, &item.vector);
            let has_lexical_or_exact = lexical_ranks.contains_key(&item.id)
                || (!query_lower.is_empty() && item.content_lower.contains(&query_lower));
            let floor = if has_lexical_or_exact {
                MIN_VECTOR_COSINE
            } else {
                MIN_VECTOR_ONLY_COSINE
            };
            (cos >= floor).then_some((item.id, cos))
        })
        .collect();
    vec_scored.sort_by(|a, b| b.1.total_cmp(&a.1));
    vec_scored.truncate(CANDIDATE_POOL);

    let vec_ranks: HashMap<MemoryId, usize> = vec_scored
        .iter()
        .enumerate()
        .map(|(idx, (id, _))| (*id, idx + 1))
        .collect();

    let max_rrf = (WEIGHT_VECTOR + WEIGHT_LEXICAL) / (RRF_K + 1.0);

    let mut hits: Vec<MemoryHit> = Vec::new();
    for item in candidates {
        let r_vec = vec_ranks.get(&item.id).copied();
        let r_lex = lexical_ranks.get(&item.id).copied();
        let exact = !query_lower.is_empty() && item.content_lower.contains(&query_lower);
        if r_vec.is_none() && r_lex.is_none() && !exact {
            continue;
        }
        let mut rrf = 0.0_f32;
        if let Some(rank) = r_vec {
            rrf += WEIGHT_VECTOR / (RRF_K + rank as f32);
        }
        if let Some(rank) = r_lex {
            rrf += WEIGHT_LEXICAL / (RRF_K + rank as f32);
        }
        let rrf_norm = (rrf / max_rrf).clamp(0.0, 1.0);
        let salience = item.salience(now);
        let exact_bonus = if exact { EXACT_SUBSTRING_BONUS } else { 0.0 };
        let base = if rrf_norm > 0.0 {
            rrf_norm * scope_prior(&item.scope) * (0.75 + 0.25 * salience)
        } else {
            0.0
        };
        let score = (base + exact_bonus).clamp(0.0, 1.0);
        hits.push(MemoryHit {
            id: item.id,
            scope: item.scope.clone(),
            tier: item.tier,
            kind: item.kind,
            topic: item.topic.clone(),
            snippet: make_snippet(&item.content, 240),
            score,
            citations: item.citations.clone(),
            updated_at: item.updated_at,
            pinned: item.pinned,
            promotion_candidate: item.promotion_candidate,
            file: item.projected_file(),
        });
    }

    hits.sort_by(|a, b| {
        b.score
            .total_cmp(&a.score)
            .then_with(|| b.pinned.cmp(&a.pinned))
            .then_with(|| b.updated_at.cmp(&a.updated_at))
    });
    hits.truncate(limit);
    hits
}

/// Computes pure in-memory lexical ranks over pre-filtered cached items without touching SQLite,
/// used by strictly non-blocking per-turn auto-recall.
pub fn in_memory_lexical_ranks(
    query_text: &str,
    candidates: &[&CachedItem],
) -> HashMap<MemoryId, usize> {
    let q_terms = tokenize_bilingual(query_text).distinct_terms();
    if q_terms.is_empty() {
        return HashMap::new();
    }
    let mut scored: Vec<(MemoryId, f32)> = candidates
        .iter()
        .filter_map(|item| {
            let matched = q_terms
                .iter()
                .filter(|term| item.lexical_terms.contains(*term))
                .count();
            if matched == 0 {
                return None;
            }
            let coverage = matched as f32 / q_terms.len() as f32;
            let density = matched as f32 / (item.lexical_terms.len().max(1) as f32).sqrt();
            Some((item.id, coverage * 0.7 + density * 0.3))
        })
        .collect();
    scored.sort_by(|a, b| b.1.total_cmp(&a.1));
    scored.truncate(CANDIDATE_POOL);
    scored
        .into_iter()
        .enumerate()
        .map(|(idx, (id, _))| (id, idx + 1))
        .collect()
}

fn make_snippet(content: &str, max_bytes: usize) -> String {
    let single = content
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    if single.len() <= max_bytes {
        return single;
    }
    let end = single.floor_char_boundary(max_bytes.saturating_sub(3));
    format!("{}…", &single[..end])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fts_query_handles_two_char_cjk_and_strips_operator_injection() {
        let q = build_fts_query("记忆").unwrap();
        assert!(q.contains("\"记忆\""), "{q}");

        let one = build_fts_query("锁").unwrap();
        assert!(one.contains("\"锁\""), "{one}");

        let hostile = build_fts_query("\"NEAR\" NOT (auth*) : SpaceFolder::write");
        let built = hostile.unwrap();
        assert!(!built.contains('*'), "{built}");
        assert!(built.contains("\"space\""), "{built}");
        assert!(built.contains("\"folder\""), "{built}");
    }
}
