//! Pluggable embedding interface and offline deterministic bilingual (CJK + English + code)
//! signed feature-hashing vector encoder.

use std::collections::{HashMap, HashSet};

/// Dimension of the built-in local bilingual embedding vector.
pub const DEFAULT_EMBED_DIM: usize = 384;

/// Stable model identifier stored alongside persisted vector blobs.
pub const DEFAULT_MODEL_ID: &str = "local-bilingual-hash-v1";

/// Pluggable text embedding contract allowing local neural models to swap in later without
/// changing storage or retrieval logic.
pub trait Embedder: Send + Sync {
    /// Stable identifier persisted alongside vectors; changing it triggers re-embedding.
    fn model_id(&self) -> &str;

    /// Length of every vector returned by [`embed`](Self::embed).
    fn dimensions(&self) -> usize;

    /// Produces an L2-normalized dense `f32` vector of length [`dimensions`](Self::dimensions).
    fn embed(&self, text: &str) -> Vec<f32>;

    /// Batch helper defaulting to sequential embedding.
    fn embed_batch(&self, texts: &[&str]) -> Vec<Vec<f32>> {
        texts.iter().map(|text| self.embed(text)).collect()
    }
}

/// Zero-dependency, deterministic bilingual local embedder using signed 2-hash Count-Sketch
/// projection over identifier-aware code/Latin sub-tokens, character n-grams, CJK 1–3-grams,
/// and core bilingual software engineering concept stems.
#[derive(Clone, Copy, Debug, Default)]
pub struct LocalBilingualEmbedder;

impl Embedder for LocalBilingualEmbedder {
    fn model_id(&self) -> &str {
        DEFAULT_MODEL_ID
    }

    fn dimensions(&self) -> usize {
        DEFAULT_EMBED_DIM
    }

    fn embed(&self, text: &str) -> Vec<f32> {
        let tokenized = tokenize_bilingual(text);
        let mut features: HashMap<String, (f32, u32)> = HashMap::new();

        let mut add = |prefix: char, term: &str, base_weight: f32| {
            if term.is_empty() {
                return;
            }
            let weight = base_weight * stopword_factor(term);
            let key = format!("{prefix}:{term}");
            features
                .entry(key)
                .and_modify(|(_, count)| *count += 1)
                .or_insert((weight, 1));
        };

        for tok in &tokenized.latin_exact {
            add('e', tok, 1.4);
        }
        for part in &tokenized.latin_parts {
            add('p', part, 1.0);
            if part.len() >= 3 {
                let bounded = format!("<{part}>");
                let chars: Vec<char> = bounded.chars().collect();
                for n in [3_usize, 4] {
                    if chars.len() >= n {
                        for window in chars.windows(n) {
                            let gram: String = window.iter().collect();
                            add('g', &gram, 0.5);
                        }
                    }
                }
            }
        }
        for gram in &tokenized.cjk_bigrams {
            add('b', gram, 1.15);
        }
        for gram in &tokenized.cjk_trigrams {
            add('t', gram, 0.85);
        }
        for uni in &tokenized.cjk_unigrams {
            add('u', uni, 0.35);
        }
        for stem in &tokenized.concept_stems {
            add('c', stem, 0.9);
        }

        let mut vec = vec![0.0_f32; DEFAULT_EMBED_DIM];
        for (feature, (weight, count)) in features {
            let tf = 1.0 + (count as f32).ln();
            let val = weight * tf;
            let (bucket, sign) = signed_hash(&feature, DEFAULT_EMBED_DIM);
            vec[bucket] += sign * val;
        }
        l2_normalize(&mut vec);
        vec
    }
}

/// Structured bilingual tokens extracted deterministically from any text or code snippet.
#[derive(Clone, Debug, Default)]
pub struct TokenizedText {
    pub latin_exact: Vec<String>,
    pub latin_parts: Vec<String>,
    pub cjk_unigrams: Vec<String>,
    pub cjk_bigrams: Vec<String>,
    pub cjk_trigrams: Vec<String>,
    pub concept_stems: Vec<&'static str>,
}

impl TokenizedText {
    /// Distinct terms suitable for Jaccard overlap and in-memory lexical matching.
    pub fn distinct_terms(&self) -> HashSet<String> {
        let mut set = HashSet::new();
        for term in &self.latin_exact {
            set.insert(term.clone());
        }
        for term in &self.latin_parts {
            set.insert(term.clone());
        }
        for term in &self.cjk_bigrams {
            set.insert(term.clone());
        }
        if self.cjk_bigrams.is_empty() {
            for term in &self.cjk_unigrams {
                set.insert(term.clone());
            }
        }
        for stem in &self.concept_stems {
            set.insert(format!("stem:{stem}"));
        }
        set
    }
}

/// Extracts identifier-aware Latin/code tokens, CJK 1–3-grams, and bilingual dev concept stems.
pub fn tokenize_bilingual(text: &str) -> TokenizedText {
    let mut out = TokenizedText::default();
    let mut latin_buf = String::new();
    let mut cjk_run: Vec<char> = Vec::new();

    let flush_latin = |buf: &mut String, out: &mut TokenizedText| {
        if buf.is_empty() {
            return;
        }
        let raw = std::mem::take(buf);
        let trimmed = raw.trim_matches(|ch: char| !ch.is_alphanumeric());
        if trimmed.is_empty() {
            return;
        }
        let lower = trimmed.to_lowercase();
        if lower.len() >= 2 {
            out.latin_exact.push(lower.clone());
        }
        for part in split_code_identifier(trimmed) {
            if part.len() >= 2 {
                out.latin_parts.push(part);
            }
        }
    };

    let flush_cjk = |run: &mut Vec<char>, out: &mut TokenizedText| {
        if run.is_empty() {
            return;
        }
        for &ch in run.iter() {
            out.cjk_unigrams.push(ch.to_string());
        }
        if run.len() >= 2 {
            for pair in run.windows(2) {
                out.cjk_bigrams.push(pair.iter().collect());
            }
        }
        if run.len() >= 3 {
            for tri in run.windows(3) {
                out.cjk_trigrams.push(tri.iter().collect());
            }
        }
        run.clear();
    };

    for ch in text.chars() {
        if is_cjk_char(ch) {
            flush_latin(&mut latin_buf, &mut out);
            cjk_run.push(ch);
        } else if ch.is_ascii_alphanumeric()
            || matches!(ch, '_' | ':' | '-' | '/' | '.')
            || (ch.is_alphanumeric() && !is_cjk_char(ch))
        {
            flush_cjk(&mut cjk_run, &mut out);
            latin_buf.push(ch);
        } else {
            flush_latin(&mut latin_buf, &mut out);
            flush_cjk(&mut cjk_run, &mut out);
        }
    }
    flush_latin(&mut latin_buf, &mut out);
    flush_cjk(&mut cjk_run, &mut out);

    // Match bilingual concept clusters against extracted words and CJK bigrams/trigrams.
    let mut seen_stems: HashSet<&'static str> = HashSet::new();
    let lower_all = text.to_lowercase();
    for part in out.latin_parts.iter().chain(out.latin_exact.iter()) {
        if let Some(stem) = lookup_concept_stem(part)
            && seen_stems.insert(stem)
        {
            out.concept_stems.push(stem);
        }
    }
    for gram in out
        .cjk_bigrams
        .iter()
        .chain(out.cjk_trigrams.iter())
        .chain(out.cjk_unigrams.iter())
    {
        if let Some(stem) = lookup_concept_stem(gram)
            && seen_stems.insert(stem)
        {
            out.concept_stems.push(stem);
        }
    }
    if lower_all.contains("rate limit") && seen_stems.insert("rate_limit") {
        out.concept_stems.push("rate_limit");
    }

    out
}

/// Splits identifiers on `snake_case`, `kebab-case`, `::`, `/`, `.`, and `camelCase`/`PascalCase`.
pub fn split_code_identifier(ident: &str) -> Vec<String> {
    let mut parts = Vec::new();
    for segment in ident.split(|ch: char| !ch.is_alphanumeric() || ch == '_') {
        if segment.is_empty() {
            continue;
        }
        let chars: Vec<char> = segment.chars().collect();
        let mut start = 0;
        for i in 1..chars.len() {
            let prev = chars[i - 1];
            let curr = chars[i];
            let next = chars.get(i + 1).copied();
            let boundary = (prev.is_lowercase() && curr.is_uppercase())
                || (prev.is_uppercase()
                    && curr.is_uppercase()
                    && next.is_some_and(char::is_lowercase))
                || (prev.is_ascii_alphabetic() && curr.is_ascii_digit())
                || (prev.is_ascii_digit() && curr.is_ascii_alphabetic());
            if boundary {
                let piece: String = chars[start..i].iter().collect();
                parts.push(piece.to_lowercase());
                start = i;
            }
        }
        let tail: String = chars[start..].iter().collect();
        parts.push(tail.to_lowercase());
    }
    parts
}

/// Returns true for CJK ideographs, Hiragana, Katakana, and Hangul syllables.
pub fn is_cjk_char(ch: char) -> bool {
    matches!(
        ch as u32,
        0x3040..=0x309F
            | 0x30A0..=0x30FF
            | 0x3400..=0x4DBF
            | 0x4E00..=0x9FFF
            | 0xAC00..=0xD7AF
            | 0xF900..=0xFAFF
            | 0x20000..=0x2A6DF
    )
}

/// Dot product between two unit-normalized vectors (cosine similarity).
pub fn cosine_similarity(a: &[f32], b: &[f32]) -> f32 {
    if a.len() != b.len() || a.is_empty() {
        return 0.0;
    }
    a.iter().zip(b.iter()).map(|(x, y)| x * y).sum::<f32>()
}

/// Token Jaccard similarity over bilingual terms in `[0.0, 1.0]`.
pub fn token_jaccard(a: &str, b: &str) -> f32 {
    let ta = tokenize_bilingual(a).distinct_terms();
    let tb = tokenize_bilingual(b).distinct_terms();
    if ta.is_empty() && tb.is_empty() {
        return 1.0;
    }
    if ta.is_empty() || tb.is_empty() {
        return 0.0;
    }
    let inter = ta.intersection(&tb).count() as f32;
    let union = ta.union(&tb).count() as f32;
    inter / union
}

/// Encodes an `f32` vector into packed little-endian bytes for SQLite BLOB storage.
pub fn encode_f32_le(vec: &[f32]) -> Vec<u8> {
    let mut out = Vec::with_capacity(vec.len() * 4);
    for &value in vec {
        out.extend_from_slice(&value.to_le_bytes());
    }
    out
}

/// Decodes packed little-endian bytes back into an `f32` vector.
pub fn decode_f32_le(bytes: &[u8]) -> Vec<f32> {
    bytes
        .as_chunks::<4>()
        .0
        .iter()
        .copied()
        .map(f32::from_le_bytes)
        .collect()
}

fn l2_normalize(vec: &mut [f32]) {
    let norm = vec.iter().map(|v| v * v).sum::<f32>().sqrt();
    if norm > 1e-12 {
        for v in vec.iter_mut() {
            *v /= norm;
        }
    }
}

fn signed_hash(key: &str, dim: usize) -> (usize, f32) {
    let h1 = mix64(fnv1a_64(0xcbf2_9ce4_8422_2325, key.as_bytes()));
    let h2 = mix64(fnv1a_64(0x9e37_79b9_7f4a_7c15, key.as_bytes()));
    let bucket = (h1 as usize) % dim;
    let sign = if (h2 & 1) == 0 { 1.0 } else { -1.0 };
    (bucket, sign)
}

fn fnv1a_64(seed: u64, bytes: &[u8]) -> u64 {
    let mut h = seed;
    for &b in bytes {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

fn mix64(mut z: u64) -> u64 {
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    z ^ (z >> 31)
}

fn stopword_factor(term: &str) -> f32 {
    match term {
        "the" | "and" | "for" | "with" | "that" | "this" | "from" | "are" | "was" | "were"
        | "been" | "have" | "has" | "had" | "not" | "but" | "into" | "onto" | "than" | "then"
        | "when" | "where" | "which" | "while" | "will" | "would" | "should" | "could" | "can"
        | "may" | "all" | "any" | "one" | "use" | "using" | "used" | "的" | "了" | "在" | "是"
        | "和" | "与" | "也" | "都" | "而" | "及" | "着" | "或" | "一个" | "我们" | "可以"
        | "の" | "に" | "は" | "を" | "た" | "が" | "で" | "て" => 0.2,
        _ => 1.0,
    }
}

/// Maps high-frequency English, Chinese, and Japanese software engineering terms to canonical
/// concept stems so cross-lingual queries share vector signal offline.
fn lookup_concept_stem(term: &str) -> Option<&'static str> {
    Some(match term {
        "auth" | "authn" | "authz" | "login" | "oauth" | "jwt" | "signin" | "鉴权" | "认证"
        | "授权" | "登录" | "認証" => "auth",
        "token" | "credential" | "credentials" | "secret" | "apikey" | "令牌" | "密钥" | "凭据"
        | "凭证" => "secret",
        "db" | "database" | "sqlite" | "rusqlite" | "sql" | "postgres" | "mysql" | "数据库"
        | "數據庫" | "データベース" => "database",
        "schema" | "migration" | "migrate" | "table" | "表结构" | "迁移" | "スキーマ" => {
            "schema"
        }
        "index" | "fts" | "fts5" | "bm25" | "索引" | "全文" => "index",
        "vector" | "embedding" | "embeddings" | "cosine" | "semantic" | "向量" | "嵌入"
        | "语义" | "ベクトル" => "vector",
        "search" | "query" | "recall" | "retrieval" | "rrf" | "检索" | "搜索" | "查询" | "召回"
        | "検索" => "search",
        "memory" | "memories" | "remember" | "note" | "notes" | "记忆" | "記憶" | "内存"
        | "メモリ" => "memory",
        "short" | "working" | "ephemeral" | "ttl" | "expire" | "expiry" | "短期" | "临时"
        | "过期" => "short_term",
        "long" | "durable" | "persistent" | "archival" | "长期" | "持久" | "归档" => {
            "long_term"
        }
        "promote" | "promotion" | "consolidate" | "晋升" | "提升" | "沉淀" | "巩固" => {
            "promote"
        }
        "role" | "position" | "template" | "specialist" | "duty" | "角色" | "职位" | "岗位"
        | "模板" | "职责" => "role",
        "project" | "repo" | "repository" | "workspace" | "项目" | "專案" | "仓库"
        | "プロジェクト" => "project",
        "session" | "thread" | "conversation" | "turn" | "会话" | "對話" | "对话" | "回合"
        | "セッション" => "session",
        "bot" | "agent" | "teammate" | "assistant" | "机器人" | "智能体" | "ボット" => {
            "bot"
        }
        "worker" | "member" | "subagent" | "工作者" | "成员" | "ワーカー" => "worker",
        "mission" | "swarm" | "teamwork" | "workflow" | "orchestrator" | "任务" | "蜂群"
        | "攻坚" | "工作流" | "统筹" => "mission",
        "cache" | "caching" | "cached" | "memo" | "lru" | "缓存" | "快取" | "キャッシュ" => {
            "cache"
        }
        "lock" | "mutex" | "rwlock" | "wal" | "atomic" | "cas" | "锁" | "互斥" | "原子"
        | "并发" | "ロック" => "concurrency",
        "async" | "background" | "nonblocking" | "channel" | "异步" | "后台" | "非阻塞" => {
            "async"
        }
        "test" | "tests" | "testing" | "tdd" | "assert" | "mock" | "测试" | "測試" | "单测"
        | "テスト" => "test",
        "build" | "compile" | "cargo" | "rustc" | "clippy" | "lint" | "构建" | "编译"
        | "ビルド" => "build",
        "docker" | "container" | "offline" | "sandbox" | "容器" | "离线" | "沙箱" => {
            "container"
        }
        "git" | "branch" | "worktree" | "merge" | "commit" | "diff" | "rebase" | "分支"
        | "合并" | "提交" | "冲突" => "git",
        "pr" | "pull" | "review" | "judge" | "gate" | "评审" | "审查" | "门禁" | "レビュー" => {
            "review"
        }
        "bug" | "crash" | "panic" | "fix" | "debug" | "regression" | "缺陷" | "崩溃" | "修复"
        | "调试" | "回退" => "bug",
        "error" | "err" | "fail" | "failure" | "exception" | "refused" | "错误" | "失败"
        | "异常" | "报错" => "error",
        "security" | "audit" | "vuln" | "vulnerability" | "injection" | "poison" | "xss"
        | "csrf" | "安全" | "审计" | "漏洞" | "注入" | "投毒" => "security",
        "permission" | "approval" | "trust" | "policy" | "guard" | "权限" | "审批" | "信任"
        | "策略" => "permission",
        "ui" | "gui" | "gpui" | "frontend" | "view" | "panel" | "layout" | "theme" | "css"
        | "界面" | "前端" | "面板" | "布局" | "主题" | "样式" => "ui",
        "font" | "icon" | "color" | "contrast" | "dark" | "light" | "字体" | "图标" | "颜色"
        | "对比度" | "深色" | "浅色" => "design",
        "i18n" | "l10n" | "locale" | "fluent" | "ftl" | "language" | "国际化" | "多语言"
        | "本地化" => "i18n",
        "perf" | "performance" | "latency" | "speed" | "benchmark" | "slow" | "性能" | "延迟"
        | "耗时" | "优化" | "卡顿" => "performance",
        "network" | "http" | "websocket" | "rpc" | "socket" | "mcp" | "bridge" | "网络"
        | "协议" | "接口" | "通信" => "network",
        "browser" | "chrome" | "chromium" | "page" | "dom" | "浏览器" | "网页" | "页面" => {
            "browser"
        }
        "terminal" | "pty" | "shell" | "cli" | "bash" | "终端" | "命令行" => "terminal",
        "file" | "path" | "folder" | "dir" | "markdown" | "export" | "import" | "文件" | "路径"
        | "目录" | "导出" | "导入" => "file",
        "json" | "serde" | "serialize" | "deserialize" | "format" | "parse" | "序列化" | "解析"
        | "格式" => "serialization",
        "config" | "settings" | "env" | "option" | "preference" | "配置" | "设置" | "偏好" => {
            "config"
        }
        "log" | "logs" | "trace" | "metric" | "telemetry" | "日志" | "追踪" | "监控" => {
            "logging"
        }
        "deploy" | "release" | "package" | "ci" | "cd" | "tag" | "发布" | "打包" | "部署" => {
            "release"
        }
        "docs" | "doc" | "adr" | "glossary" | "spec" | "readme" | "文档" | "规范" | "术语" => {
            "docs"
        }
        "arch" | "architecture" | "module" | "crate" | "seam" | "layer" | "架构" | "分层"
        | "模块" | "边界" => "architecture",
        "prompt" | "instruction" | "instructions" | "context" | "budget" | "提示词" | "指令"
        | "上下文" | "预算" => "prompt",
        "automation" | "cron" | "schedule" | "webhook" | "github" | "自动化" | "定时" | "调度" => {
            "automation"
        }
        "limit" | "quota" | "ratelimit" | "throttle" | "限流" | "配额" | "限额" => {
            "rate_limit"
        }
        "price" | "money" | "cent" | "cents" | "currency" | "payment" | "价格" | "金额"
        | "支付" => "money",
        "dedup" | "duplicate" | "supersede" | "conflict" | "merge_conflict" | "去重" | "重复"
        | "覆盖" | "取代" => "dedup",
        "decay" | "salience" | "evict" | "prune" | "gc" | "cleanup" | "衰减" | "淘汰" | "清理" => {
            "lifecycle"
        }
        "ime" | "input" | "keyboard" | "shortcut" | "focus" | "输入法" | "键盘" | "快捷键" => {
            "input"
        }
        "windows" | "linux" | "wayland" | "x11" | "macos" | "platform" | "跨平台" | "桌面" => {
            "platform"
        }
        "rust" | "typescript" | "python" | "javascript" | "go" | "java" | "cpp" => "language",
        "api" | "endpoint" | "rest" | "graphql" | "server" | "client" | "服务端" | "客户端" => {
            "api"
        }
        "queue" | "inbox" | "mail" | "message" | "handoff" | "队列" | "消息" | "通知" | "交接" => {
            "messaging"
        }
        "state" | "ledger" | "store" | "snapshot" | "backup" | "状态" | "存储" | "快照"
        | "备份" => "storage",
        "filter" | "scope" | "isolation" | "isolated" | "namespace" | "隔离" | "作用域"
        | "命名空间" => "isolation",
        "checklist" | "rule" | "rules" | "convention" | "guideline" | "playbook" | "清单"
        | "规则" | "约定" | "手册" => "procedural",
        "incident" | "postmortem" | "lesson" | "decision" | "retrospective" | "事故" | "复盘"
        | "教训" | "决策" => "episodic",
        "pin" | "pinned" | "important" | "priority" | "置顶" | "重要" | "优先级" => {
            "priority"
        }
        "cite" | "citation" | "citations" | "reference" | "verify" | "引用" | "验证" | "核对" => {
            "citation"
        }
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedder_is_deterministic_normalized_and_handles_code_and_cjk() {
        let embedder = LocalBilingualEmbedder;
        assert_eq!(embedder.dimensions(), DEFAULT_EMBED_DIM);

        let a = embedder.embed("SpaceFolder::write_atomic_cas 防止并发覆盖记忆");
        let b = embedder.embed("SpaceFolder::write_atomic_cas 防止并发覆盖记忆");
        assert_eq!(a, b);
        let norm = a.iter().map(|v| v * v).sum::<f32>().sqrt();
        assert!((norm - 1.0).abs() < 1e-4, "norm={norm}");

        let query_code = embedder.embed("write atomic cas space folder");
        let query_cjk = embedder.embed("并发 记忆");
        let unrelated = embedder.embed("banana recipe with cinnamon sugar");
        assert!(cosine_similarity(&a, &query_code) > cosine_similarity(&a, &unrelated));
        assert!(cosine_similarity(&a, &query_cjk) > cosine_similarity(&a, &unrelated));
    }

    #[test]
    fn cross_lingual_concept_stems_bridge_english_and_chinese_dev_queries() {
        let embedder = LocalBilingualEmbedder;
        let zh_doc = embedder.embed("登录鉴权使用 JWT 令牌并检查安全权限");
        let en_query = embedder.embed("authentication jwt token security permission");
        let unrelated = embedder.embed("font contrast dark theme layout");
        assert!(
            cosine_similarity(&zh_doc, &en_query) > cosine_similarity(&zh_doc, &unrelated) + 0.15
        );
    }

    #[test]
    fn code_identifier_splitting_handles_camel_snake_and_paths() {
        let parts = split_code_identifier("SpaceFolder::writeAtomicCAS_v2");
        assert_eq!(
            parts,
            ["space", "folder", "write", "atomic", "cas", "v", "2"]
        );
    }
}
