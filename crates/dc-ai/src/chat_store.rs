//! Persistent per-project AI Chat session store backed by SQLite WAL + FTS5 (`crates/dc-ai`).
//!
//! Stored strictly under `<app_config_dir>/chat-history/<workspace_hash>.sqlite3`
//! (never inside the user's Git repo, and never accepting a caller-supplied `config_dir` via IPC).

use crate::agent_session::workspace_storage_hash;
use crate::models::{AiUsageMetrics, ChatContentBlock, ChatMessage, ChatRole};
use dc_core::{DcError, DcErrorCode, DcResult};
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

/// Persisted chat message row with optional structured blocks and usage metrics.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct PersistedChatMessage {
    pub id: String,
    pub role: ChatRole,
    pub content: String,
    pub timestamp: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub blocks: Vec<ChatContentBlock>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub usage: Option<AiUsageMetrics>,
}

impl From<PersistedChatMessage> for ChatMessage {
    fn from(m: PersistedChatMessage) -> Self {
        Self {
            id: m.id,
            role: m.role,
            content: m.content,
            timestamp: m.timestamp,
            blocks: m.blocks,
        }
    }
}

/// Lightweight summary of a saved chat session for sidebar/history lists.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct PersistedChatSessionSummary {
    pub id: String,
    pub title: String,
    pub workspace_root: String,
    pub provider_id: String,
    pub model: String,
    pub created_at_ms: u64,
    pub updated_at_ms: u64,
    pub message_count: usize,
    pub preview: String,
}

/// Full saved chat session loadable after restart to resume conversation.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct PersistedChatSession {
    pub id: String,
    pub title: String,
    pub workspace_root: String,
    pub provider_id: String,
    pub model: String,
    pub created_at_ms: u64,
    pub updated_at_ms: u64,
    pub messages: Vec<PersistedChatMessage>,
}

/// Full-text search match across persisted project chat sessions.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct ChatSearchHit {
    pub session_id: String,
    pub session_title: String,
    pub message_id: String,
    pub role: ChatRole,
    pub snippet: String,
    pub updated_at_ms: u64,
    pub score: f64,
}

/// SQLite WAL + FTS5 persistent chat history store for a single workspace (or global fallback).
pub struct ChatHistoryStore {
    conn: Connection,
    db_path: PathBuf,
}

impl ChatHistoryStore {
    /// Computes the deterministic SQLite path for `workspace_root` inside `config_dir/chat-history/`.
    pub fn db_path_for_workspace(config_dir: &Path, workspace_root: Option<&Path>) -> PathBuf {
        let key = workspace_root
            .map(workspace_storage_hash)
            .unwrap_or_else(|| "global".to_string());
        config_dir
            .join("chat-history")
            .join(format!("chat-{key}.sqlite3"))
    }

    /// Opens (or initializes) the persistent chat history store for `workspace_root`.
    pub fn open_for_workspace(config_dir: &Path, workspace_root: Option<&Path>) -> DcResult<Self> {
        let path = Self::db_path_for_workspace(config_dir, workspace_root);
        Self::open(&path)
    }

    /// Opens a chat history SQLite database at `db_path`.
    pub fn open(db_path: &Path) -> DcResult<Self> {
        if let Some(parent) = db_path.parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent).map_err(|err| DcError::from_io(err, parent))?;
        }
        let conn = Connection::open(db_path).map_err(|err| map_err(err, db_path))?;
        conn.execute_batch(
            "PRAGMA journal_mode = WAL;
             PRAGMA synchronous = NORMAL;
             PRAGMA foreign_keys = ON;

             CREATE TABLE IF NOT EXISTS chat_sessions (
                 id TEXT PRIMARY KEY,
                 title TEXT NOT NULL,
                 workspace_root TEXT NOT NULL,
                 provider_id TEXT NOT NULL,
                 model TEXT NOT NULL,
                 created_at_ms INTEGER NOT NULL,
                 updated_at_ms INTEGER NOT NULL,
                 message_count INTEGER NOT NULL,
                 preview TEXT NOT NULL
             );

             CREATE TABLE IF NOT EXISTS chat_messages (
                 id TEXT NOT NULL,
                 session_id TEXT NOT NULL,
                 seq INTEGER NOT NULL,
                 role TEXT NOT NULL,
                 content TEXT NOT NULL,
                 blocks_json TEXT NOT NULL,
                 timestamp TEXT NOT NULL,
                 usage_json TEXT,
                 PRIMARY KEY (session_id, id),
                 FOREIGN KEY (session_id) REFERENCES chat_sessions(id) ON DELETE CASCADE
             );

             CREATE VIRTUAL TABLE IF NOT EXISTS chat_messages_fts USING fts5(
                 session_id UNINDEXED,
                 message_id UNINDEXED,
                 title,
                 content,
                 tokenize='unicode61 tokenchars ''_-'''
             );

             CREATE INDEX IF NOT EXISTS idx_chat_sessions_updated ON chat_sessions(updated_at_ms DESC);
             CREATE INDEX IF NOT EXISTS idx_chat_messages_seq ON chat_messages(session_id, seq ASC);",
        )
        .map_err(|err| map_err(err, db_path))?;

        Ok(Self {
            conn,
            db_path: db_path.to_path_buf(),
        })
    }

    /// Saves or updates a chat session and refreshes its FTS5 search entries atomically.
    pub fn save_session(
        &mut self,
        session: &PersistedChatSession,
    ) -> DcResult<PersistedChatSessionSummary> {
        let id = session.id.trim();
        if id.is_empty() {
            return Err(DcError::new(
                DcErrorCode::InvalidInput,
                "Chat session id must not be empty",
            ));
        }
        let now_ms = current_epoch_ms();
        let created_at = if session.created_at_ms > 0 {
            session.created_at_ms
        } else {
            now_ms
        };
        let updated_at = if session.updated_at_ms > 0 {
            session.updated_at_ms
        } else {
            now_ms
        };
        let title = if session.title.trim().is_empty() {
            "Chat Session".to_string()
        } else {
            session.title.trim().to_string()
        };
        let preview = session
            .messages
            .iter()
            .rev()
            .find(|m| !m.content.trim().is_empty())
            .map(|m| {
                let first_line = m.content.lines().next().unwrap_or("").trim();
                first_line.chars().take(140).collect::<String>()
            })
            .unwrap_or_default();

        let tx = self
            .conn
            .transaction()
            .map_err(|err| map_err(err, &self.db_path))?;

        tx.execute(
            "INSERT INTO chat_sessions (
                 id, title, workspace_root, provider_id, model,
                 created_at_ms, updated_at_ms, message_count, preview
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
             ON CONFLICT(id) DO UPDATE SET
                 title = excluded.title,
                 workspace_root = excluded.workspace_root,
                 provider_id = excluded.provider_id,
                 model = excluded.model,
                 updated_at_ms = excluded.updated_at_ms,
                 message_count = excluded.message_count,
                 preview = excluded.preview",
            params![
                id,
                &title,
                &session.workspace_root,
                &session.provider_id,
                &session.model,
                i64::try_from(created_at).unwrap_or(i64::MAX),
                i64::try_from(updated_at).unwrap_or(i64::MAX),
                i64::try_from(session.messages.len()).unwrap_or(0),
                &preview,
            ],
        )
        .map_err(|err| map_err(err, &self.db_path))?;

        tx.execute(
            "DELETE FROM chat_messages WHERE session_id = ?1",
            params![id],
        )
        .map_err(|err| map_err(err, &self.db_path))?;
        tx.execute(
            "DELETE FROM chat_messages_fts WHERE session_id = ?1",
            params![id],
        )
        .map_err(|err| map_err(err, &self.db_path))?;

        {
            let mut msg_stmt = tx
                .prepare_cached(
                    "INSERT INTO chat_messages (
                         id, session_id, seq, role, content, blocks_json, timestamp, usage_json
                     ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                )
                .map_err(|err| map_err(err, &self.db_path))?;
            let mut fts_stmt = tx
                .prepare_cached(
                    "INSERT INTO chat_messages_fts (session_id, message_id, title, content)
                     VALUES (?1, ?2, ?3, ?4)",
                )
                .map_err(|err| map_err(err, &self.db_path))?;

            for (seq, msg) in session.messages.iter().enumerate() {
                let role_str = role_to_str(msg.role);
                let blocks_json =
                    serde_json::to_string(&msg.blocks).unwrap_or_else(|_| "[]".to_string());
                let usage_json = msg
                    .usage
                    .as_ref()
                    .and_then(|u| serde_json::to_string(u).ok());
                msg_stmt
                    .execute(params![
                        &msg.id,
                        id,
                        i64::try_from(seq).unwrap_or(0),
                        role_str,
                        &msg.content,
                        &blocks_json,
                        &msg.timestamp,
                        &usage_json,
                    ])
                    .map_err(|err| map_err(err, &self.db_path))?;
                fts_stmt
                    .execute(params![id, &msg.id, &title, &msg.content])
                    .map_err(|err| map_err(err, &self.db_path))?;
            }
        }

        tx.commit().map_err(|err| map_err(err, &self.db_path))?;

        Ok(PersistedChatSessionSummary {
            id: id.to_string(),
            title,
            workspace_root: session.workspace_root.clone(),
            provider_id: session.provider_id.clone(),
            model: session.model.clone(),
            created_at_ms: created_at,
            updated_at_ms: updated_at,
            message_count: session.messages.len(),
            preview,
        })
    }

    /// Lists saved chat sessions sorted by most recently updated.
    pub fn list_sessions(&self, limit: usize) -> DcResult<Vec<PersistedChatSessionSummary>> {
        let cap = limit.clamp(1, 500);
        let mut stmt = self
            .conn
            .prepare_cached(
                "SELECT id, title, workspace_root, provider_id, model,
                        created_at_ms, updated_at_ms, message_count, preview
                 FROM chat_sessions
                 ORDER BY updated_at_ms DESC, id ASC
                 LIMIT ?1",
            )
            .map_err(|err| map_err(err, &self.db_path))?;
        let rows = stmt
            .query_map(params![i64::try_from(cap).unwrap_or(500)], |row| {
                Ok(PersistedChatSessionSummary {
                    id: row.get(0)?,
                    title: row.get(1)?,
                    workspace_root: row.get(2)?,
                    provider_id: row.get(3)?,
                    model: row.get(4)?,
                    created_at_ms: u64::try_from(row.get::<_, i64>(5)?.max(0)).unwrap_or(0),
                    updated_at_ms: u64::try_from(row.get::<_, i64>(6)?.max(0)).unwrap_or(0),
                    message_count: usize::try_from(row.get::<_, i64>(7)?.max(0)).unwrap_or(0),
                    preview: row.get(8)?,
                })
            })
            .map_err(|err| map_err(err, &self.db_path))?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r.map_err(|err| map_err(err, &self.db_path))?);
        }
        Ok(out)
    }

    /// Loads a full chat session including all persisted messages.
    pub fn load_session(&self, session_id: &str) -> DcResult<Option<PersistedChatSession>> {
        let meta_opt = self
            .conn
            .query_row(
                "SELECT id, title, workspace_root, provider_id, model, created_at_ms, updated_at_ms
                 FROM chat_sessions
                 WHERE id = ?1",
                params![session_id],
                |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, String>(2)?,
                        row.get::<_, String>(3)?,
                        row.get::<_, String>(4)?,
                        u64::try_from(row.get::<_, i64>(5)?.max(0)).unwrap_or(0),
                        u64::try_from(row.get::<_, i64>(6)?.max(0)).unwrap_or(0),
                    ))
                },
            )
            .optional()
            .map_err(|err| map_err(err, &self.db_path))?;

        let Some((id, title, workspace_root, provider_id, model, created_at_ms, updated_at_ms)) =
            meta_opt
        else {
            return Ok(None);
        };

        let mut stmt = self
            .conn
            .prepare_cached(
                "SELECT id, role, content, blocks_json, timestamp, usage_json
                 FROM chat_messages
                 WHERE session_id = ?1
                 ORDER BY seq ASC",
            )
            .map_err(|err| map_err(err, &self.db_path))?;
        let rows = stmt
            .query_map(params![session_id], |row| {
                let id: String = row.get(0)?;
                let role_str: String = row.get(1)?;
                let content: String = row.get(2)?;
                let blocks_json: String = row.get(3)?;
                let timestamp: String = row.get(4)?;
                let usage_json: Option<String> = row.get(5)?;
                let blocks: Vec<ChatContentBlock> =
                    serde_json::from_str(&blocks_json).unwrap_or_default();
                let usage: Option<AiUsageMetrics> =
                    usage_json.and_then(|s| serde_json::from_str(&s).ok());
                Ok(PersistedChatMessage {
                    id,
                    role: str_to_role(&role_str),
                    content,
                    timestamp,
                    blocks,
                    usage,
                })
            })
            .map_err(|err| map_err(err, &self.db_path))?;

        let mut messages = Vec::new();
        for r in rows {
            messages.push(r.map_err(|err| map_err(err, &self.db_path))?);
        }

        Ok(Some(PersistedChatSession {
            id,
            title,
            workspace_root,
            provider_id,
            model,
            created_at_ms,
            updated_at_ms,
            messages,
        }))
    }

    /// Deletes a chat session and all its messages + FTS5 entries.
    pub fn delete_session(&mut self, session_id: &str) -> DcResult<bool> {
        let tx = self
            .conn
            .transaction()
            .map_err(|err| map_err(err, &self.db_path))?;
        tx.execute(
            "DELETE FROM chat_messages_fts WHERE session_id = ?1",
            params![session_id],
        )
        .map_err(|err| map_err(err, &self.db_path))?;
        let deleted = tx
            .execute(
                "DELETE FROM chat_sessions WHERE id = ?1",
                params![session_id],
            )
            .map_err(|err| map_err(err, &self.db_path))?;
        tx.commit().map_err(|err| map_err(err, &self.db_path))?;
        Ok(deleted > 0)
    }

    /// Full-text searches persisted chat sessions using SQLite FTS5 BM25.
    pub fn search_sessions(&self, query: &str, limit: usize) -> DcResult<Vec<ChatSearchHit>> {
        let terms: Vec<String> = query
            .split(|c: char| !c.is_alphanumeric() && c != '_' && c != '-')
            .filter(|t| !t.is_empty())
            .map(|t| format!("\"{}\"*", t.replace('"', "")))
            .collect();
        if terms.is_empty() || limit == 0 {
            return Ok(Vec::new());
        }
        let expr = terms.join(" ");
        let cap = limit.clamp(1, 100);

        let mut stmt = self
            .conn
            .prepare_cached(
                "SELECT fts.session_id, s.title, fts.message_id, m.role,
                        snippet(chat_messages_fts, 3, '[', ']', '...', 18) AS snip,
                        s.updated_at_ms, bm25(chat_messages_fts) AS rank
                 FROM chat_messages_fts fts
                 JOIN chat_sessions s ON s.id = fts.session_id
                 JOIN chat_messages m ON m.session_id = fts.session_id AND m.id = fts.message_id
                 WHERE chat_messages_fts MATCH ?1
                 ORDER BY rank ASC, s.updated_at_ms DESC
                 LIMIT ?2",
            )
            .map_err(|err| map_err(err, &self.db_path))?;

        let rows = stmt
            .query_map(params![&expr, i64::try_from(cap).unwrap_or(100)], |row| {
                let role_str: String = row.get(3)?;
                let rank: f64 = row.get(6)?;
                Ok(ChatSearchHit {
                    session_id: row.get(0)?,
                    session_title: row.get(1)?,
                    message_id: row.get(2)?,
                    role: str_to_role(&role_str),
                    snippet: row.get(4)?,
                    updated_at_ms: u64::try_from(row.get::<_, i64>(5)?.max(0)).unwrap_or(0),
                    score: (-rank).max(0.0) + 1.0,
                })
            })
            .map_err(|err| map_err(err, &self.db_path))?;

        let mut hits = Vec::new();
        for r in rows {
            hits.push(r.map_err(|err| map_err(err, &self.db_path))?);
        }
        Ok(hits)
    }
}

fn role_to_str(role: ChatRole) -> &'static str {
    match role {
        ChatRole::System => "system",
        ChatRole::User => "user",
        ChatRole::Assistant => "assistant",
    }
}

fn str_to_role(raw: &str) -> ChatRole {
    match raw {
        "system" => ChatRole::System,
        "assistant" => ChatRole::Assistant,
        _ => ChatRole::User,
    }
}

fn current_epoch_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn map_err(err: rusqlite::Error, path: &Path) -> DcError {
    DcError::with_path(
        DcErrorCode::IoError,
        format!("Chat store SQLite error: {err}"),
        path,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn persists_reloads_and_fulltext_searches_chat_sessions_across_restart() {
        let cfg = TempDir::new().expect("cfg");
        let ws = TempDir::new().expect("ws");

        {
            let mut store =
                ChatHistoryStore::open_for_workspace(cfg.path(), Some(ws.path())).expect("open");
            let session = PersistedChatSession {
                id: "chat-1".to_string(),
                title: "OAuth PKCE Debug".to_string(),
                workspace_root: ws.path().to_string_lossy().into_owned(),
                provider_id: "anthropic-claude".to_string(),
                model: "claude-sonnet-4-6".to_string(),
                created_at_ms: 1_700_000_000_000,
                updated_at_ms: 1_700_000_001_000,
                messages: vec![
                    PersistedChatMessage {
                        id: "m1".to_string(),
                        role: ChatRole::User,
                        content: "How does PKCE verifier generation work in oauth.rs?".to_string(),
                        timestamp: "12:00".to_string(),
                        blocks: Vec::new(),
                        usage: None,
                    },
                    PersistedChatMessage {
                        id: "m2".to_string(),
                        role: ChatRole::Assistant,
                        content: "It generates 32 random bytes and computes SHA-256 base64url."
                            .to_string(),
                        timestamp: "12:01".to_string(),
                        blocks: Vec::new(),
                        usage: None,
                    },
                ],
            };
            let summary = store.save_session(&session).expect("save");
            assert_eq!(summary.message_count, 2);
        }

        // Reopen (simulating IDE restart)
        let mut reopened =
            ChatHistoryStore::open_for_workspace(cfg.path(), Some(ws.path())).expect("reopen");
        let sessions = reopened.list_sessions(20).expect("list");
        assert_eq!(sessions.len(), 1);
        assert_eq!(sessions[0].title, "OAuth PKCE Debug");

        let loaded = reopened
            .load_session("chat-1")
            .expect("load")
            .expect("session exists");
        assert_eq!(loaded.messages.len(), 2);
        assert!(loaded.messages[1].content.contains("SHA-256"));

        let hits = reopened
            .search_sessions("PKCE verifier", 10)
            .expect("search");
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].session_id, "chat-1");

        assert!(reopened.delete_session("chat-1").expect("delete"));
        assert!(reopened.list_sessions(20).expect("list empty").is_empty());
    }
}
