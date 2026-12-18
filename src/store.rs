use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::Path;

use rusqlite::{params, Connection, OptionalExtension};
use thiserror::Error;
use uuid::Uuid;

use crate::layout::{CELL_MAX_HEIGHT, CELL_MAX_WIDTH, CELL_MIN_HEIGHT, CELL_MIN_WIDTH};
use crate::sync::{
    now_utc_ms, SyncCategory, SyncCompletedItem, SyncConfig, SyncSnapshot, SyncTheme, SyncTodo,
    SyncTombstone, SYNC_SCHEMA_VERSION,
};
use crate::theme::{valid_app_theme, valid_category_color, DEFAULT_THEME};

pub const CATEGORY_EMOJIS: &[&str] = &[
    "🏠", "💼", "💰", "📚", "🛒", "🎯", "❤️", "💪", "🍽️", "✈️", "🎨", "🎵", "🌱", "🐾", "💻", "🔧",
    "📅", "⭐", "🎮", "🚗", "🏖️", "🎁", "☕", "📝", "🏥", "🎓", "📈", "🏦", "🧹", "🧺", "🛏️", "🚿",
    "🧘", "🏃", "🥗", "🍕", "🌍", "🌤️", "🌧️", "🌸", "🌳", "🐶", "🐱", "👶", "👪", "📱", "📷", "🔑",
];

pub fn valid_category_icon(icon: &str) -> bool {
    icon.is_empty() || CATEGORY_EMOJIS.contains(&icon)
}

pub fn valid_category_width(width: Option<i64>) -> bool {
    match width {
        None => true,
        Some(w) => (CELL_MIN_WIDTH as i64..=CELL_MAX_WIDTH as i64).contains(&w),
    }
}

pub fn valid_category_height(height: Option<i64>) -> bool {
    match height {
        None => true,
        Some(h) => (CELL_MIN_HEIGHT as i64..=CELL_MAX_HEIGHT as i64).contains(&h),
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Todo {
    pub id: i64,
    pub title: String,
    pub done: bool,
    pub category_id: i64,
    pub position: i64,
    /// Parent todo this item is nested under (max nesting depth = 1). Positions are
    /// ordered among siblings sharing the same `(category_id, parent_id)`.
    pub parent_id: Option<i64>,
    pub high_priority: bool,
    pub completed_at: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CompletedItem {
    pub id: i64,
    pub title: String,
    pub category_name: String,
    pub category_icon: String,
    pub completed_at: i64,
    /// True if cleared from active categories into the completed archive;
    /// false if still checked off in an active category.
    pub archived: bool,
}

/// Converts days since Unix epoch (1970-01-01) to Gregorian `(year, month, day)`.
/// Howard Hinnant's civil-from-days algorithm.
pub fn civil_from_days(z: i64) -> (i32, u32, u32) {
    let z = z + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = y + if m <= 2 { 1 } else { 0 };
    (year as i32, m as u32, d as u32)
}

pub fn format_date_long(year: i32, month: u32, day: u32) -> String {
    let month_name = match month {
        1 => "January",
        2 => "February",
        3 => "March",
        4 => "April",
        5 => "May",
        6 => "June",
        7 => "July",
        8 => "August",
        9 => "September",
        10 => "October",
        11 => "November",
        12 => "December",
        _ => "Unknown",
    };
    format!("{month_name} {day}, {year}")
}

pub fn format_date_short(year: i32, month: u32, day: u32) -> String {
    let month_name = match month {
        1 => "Jan",
        2 => "Feb",
        3 => "Mar",
        4 => "Apr",
        5 => "May",
        6 => "Jun",
        7 => "Jul",
        8 => "Aug",
        9 => "Sep",
        10 => "Oct",
        11 => "Nov",
        12 => "Dec",
        _ => "Unk",
    };
    format!("{month_name} {day}, {year}")
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Category {
    pub id: i64,
    pub name: String,
    pub icon: String,
    pub color: String,
    pub position: i64,
    pub width: Option<i64>,
    pub height: Option<i64>,
}

#[derive(Debug, Error)]
pub enum StoreError {
    #[error("todo not found")]
    TodoNotFound,
    #[error("category not found")]
    CategoryNotFound,
    #[error("{0}")]
    Validation(String),
    #[error("{0}")]
    Storage(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct SyncMeta {
    sync_id: String,
    updated_at: i64,
}

/// In-memory view backed by SQLite. All SQLite writes succeed before the cached maps change.
pub struct MemoryDb {
    disk: Option<Connection>,
    todos: HashMap<i64, Todo>,
    categories: HashMap<i64, Category>,
    completed_items: HashMap<i64, CompletedItem>,
    category_sync: HashMap<i64, SyncMeta>,
    todo_sync: HashMap<i64, SyncMeta>,
    completed_item_sync: HashMap<i64, SyncMeta>,
    tombstones: HashMap<(String, String), i64>,
    app_theme: String,
    theme_updated_at: i64,
    sync_config: Option<SyncConfig>,
    sync_etag: Option<String>,
    local_revision: u64,
    last_timestamp_ms: i64,
}

pub fn open_default_db() -> Result<MemoryDb, StoreError> {
    let root = dirs::config_dir()
        .ok_or_else(|| StoreError::Storage("find application data directory".into()))?;
    let dir = root.join("scrivi");
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(&dir)
            .map_err(|e| StoreError::Storage(format!("create application data directory: {e}")))?;
    }
    #[cfg(not(unix))]
    {
        fs::create_dir_all(&dir)
            .map_err(|e| StoreError::Storage(format!("create application data directory: {e}")))?;
    }
    MemoryDb::open(dir.join("todos.sqlite"))
}

impl MemoryDb {
    pub fn open(path: impl AsRef<Path>) -> Result<Self, StoreError> {
        let disk = Connection::open(path.as_ref())
            .map_err(|e| StoreError::Storage(format!("open todo database: {e}")))?;
        Self::from_connection(disk)
    }

    pub fn open_in_memory() -> Result<Self, StoreError> {
        let disk = Connection::open_in_memory()
            .map_err(|e| StoreError::Storage(format!("open todo database: {e}")))?;
        Self::from_connection(disk)
    }

    fn from_connection(disk: Connection) -> Result<Self, StoreError> {
        let mut db = Self {
            disk: Some(disk),
            todos: HashMap::new(),
            categories: HashMap::new(),
            completed_items: HashMap::new(),
            category_sync: HashMap::new(),
            todo_sync: HashMap::new(),
            completed_item_sync: HashMap::new(),
            tombstones: HashMap::new(),
            app_theme: String::new(),
            theme_updated_at: 0,
            sync_config: None,
            sync_etag: None,
            local_revision: 0,
            last_timestamp_ms: 0,
        };
        db.load()?;
        Ok(db)
    }

    fn next_timestamp_ms(&mut self) -> i64 {
        let now = now_utc_ms().max(self.last_timestamp_ms.saturating_add(1));
        self.last_timestamp_ms = now;
        now
    }

    fn conn(&self) -> Result<&Connection, StoreError> {
        self.disk
            .as_ref()
            .ok_or_else(|| StoreError::Storage("database is closed".into()))
    }

    fn conn_mut(&mut self) -> Result<&mut Connection, StoreError> {
        self.disk
            .as_mut()
            .ok_or_else(|| StoreError::Storage("database is closed".into()))
    }

    pub fn close(&mut self) -> Result<(), StoreError> {
        if let Some(conn) = self.disk.take() {
            conn.close()
                .map_err(|(_, e)| StoreError::Storage(format!("close todo database: {e}")))?;
        }
        Ok(())
    }

    /// Test helper for installing SQLite triggers or inspecting raw database state.
    #[doc(hidden)]
    pub fn exec_sql_for_test(&self, sql: &str) -> Result<(), StoreError> {
        self.conn()?
            .execute_batch(sql)
            .map_err(|e| StoreError::Storage(format!("execute sql: {e}")))
    }

    fn load(&mut self) -> Result<(), StoreError> {
        let conn = self.conn()?;
        conn.execute_batch(
            "PRAGMA foreign_keys = ON;
             CREATE TABLE IF NOT EXISTS categories (
                 id INTEGER PRIMARY KEY AUTOINCREMENT,
                 name TEXT NOT NULL COLLATE NOCASE UNIQUE,
                 icon TEXT NOT NULL DEFAULT ''
             );",
        )
        .map_err(|e| StoreError::Storage(format!("initialize category database: {e}")))?;

        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS todos (
                 id INTEGER PRIMARY KEY AUTOINCREMENT,
                 title TEXT NOT NULL,
                 done INTEGER NOT NULL DEFAULT 0 CHECK (done IN (0, 1)),
                 category_id INTEGER REFERENCES categories(id)
             );",
        )
        .map_err(|e| StoreError::Storage(format!("initialize todo database: {e}")))?;

        self.migrate_categories()?;
        self.migrate_category_icons()?;
        self.migrate_appearance_and_order()?;
        self.migrate_subcategories()?;
        self.migrate_category_width()?;
        self.migrate_category_height()?;
        self.migrate_todo_priority()?;
        self.recover_uncategorized()?;
        self.migrate_sync_metadata()?;
        self.migrate_completed_items()?;
        self.load_categories()?;

        let (
            stored_theme,
            theme_updated_at,
            sync_token,
            sync_gist_id,
            sync_etag,
            loaded_todos,
            loaded_completed,
            loaded_tombstones,
        ) = {
            let conn = self.conn()?;
            let load_setting = |key: &str| -> Result<Option<String>, StoreError> {
                conn.query_row("SELECT value FROM settings WHERE key = ?1", params![key], |row| {
                    row.get(0)
                })
                .optional()
                .map_err(|e| StoreError::Storage(format!("load {key}: {e}")))
            };
            let stored_theme = load_setting("theme")?;
            let theme_updated_at = load_setting("theme_updated_at")?
                .and_then(|v| v.parse::<i64>().ok())
                .unwrap_or(0);
            let sync_token = load_setting("sync_token")?;
            let sync_gist_id = load_setting("sync_gist_id")?;
            let sync_etag = load_setting("sync_etag")?.filter(|s| !s.is_empty());

            let mut stmt = conn
                .prepare(
                    "SELECT id, title, done, COALESCE(category_id, 0), position, parent_id, high_priority, completed_at, sync_id, updated_at FROM todos",
                )
                .map_err(|e| StoreError::Storage(format!("load todos: {e}")))?;
            let rows = stmt
                .query_map([], |row| {
                    let done_int: i64 = row.get(2)?;
                    let high_priority_int: i64 = row.get(6)?;
                    Ok((
                        Todo {
                            id: row.get(0)?,
                            title: row.get(1)?,
                            done: done_int != 0,
                            category_id: row.get(3)?,
                            position: row.get(4)?,
                            parent_id: row.get(5)?,
                            high_priority: high_priority_int != 0,
                            completed_at: row.get(7)?,
                        },
                        SyncMeta {
                            sync_id: row.get(8)?,
                            updated_at: row.get(9)?,
                        },
                    ))
                })
                .map_err(|e| StoreError::Storage(format!("load todos: {e}")))?;

            let mut loaded_todos = Vec::new();
            for row in rows {
                loaded_todos.push(row.map_err(|e| StoreError::Storage(format!("read todo: {e}")))?);
            }

            let mut c_stmt = conn
                .prepare(
                    "SELECT id, title, category_name, category_icon, completed_at, sync_id, updated_at FROM completed_items",
                )
                .map_err(|e| StoreError::Storage(format!("load completed items: {e}")))?;
            let c_rows = c_stmt
                .query_map([], |row| {
                    Ok((
                        CompletedItem {
                            id: row.get(0)?,
                            title: row.get(1)?,
                            category_name: row.get(2)?,
                            category_icon: row.get(3)?,
                            completed_at: row.get(4)?,
                            archived: true,
                        },
                        SyncMeta {
                            sync_id: row.get(5)?,
                            updated_at: row.get(6)?,
                        },
                    ))
                })
                .map_err(|e| StoreError::Storage(format!("load completed items: {e}")))?;
            let mut loaded_completed = Vec::new();
            for row in c_rows {
                loaded_completed.push(
                    row.map_err(|e| StoreError::Storage(format!("read completed item: {e}")))?,
                );
            }

            let mut t_stmt = conn
                .prepare("SELECT entity_type, sync_id, deleted_at FROM sync_tombstones")
                .map_err(|e| StoreError::Storage(format!("load tombstones: {e}")))?;
            let t_rows = t_stmt
                .query_map([], |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, i64>(2)?,
                    ))
                })
                .map_err(|e| StoreError::Storage(format!("load tombstones: {e}")))?;
            let mut loaded_tombstones = Vec::new();
            for row in t_rows {
                loaded_tombstones
                    .push(row.map_err(|e| StoreError::Storage(format!("read tombstone: {e}")))?);
            }

            (
                stored_theme,
                theme_updated_at,
                sync_token,
                sync_gist_id,
                sync_etag,
                loaded_todos,
                loaded_completed,
                loaded_tombstones,
            )
        };

        self.app_theme = match stored_theme {
            Some(t) if !t.is_empty() => t,
            _ => DEFAULT_THEME.to_string(),
        };
        if !valid_app_theme(&self.app_theme) {
            return Err(StoreError::Storage(format!(
                "load theme: unknown theme {:?}",
                self.app_theme
            )));
        }
        self.theme_updated_at = theme_updated_at;
        self.last_timestamp_ms = self.last_timestamp_ms.max(theme_updated_at);
        self.sync_config = match (sync_token, sync_gist_id) {
            (Some(token), Some(gist_id)) if !token.is_empty() && !gist_id.is_empty() => {
                Some(SyncConfig { token, gist_id })
            }
            _ => None,
        };
        self.sync_etag = sync_etag;

        for (item, meta) in loaded_todos {
            self.last_timestamp_ms = self.last_timestamp_ms.max(meta.updated_at);
            self.todo_sync.insert(item.id, meta);
            self.todos.insert(item.id, item);
        }
        for (item, meta) in loaded_completed {
            self.last_timestamp_ms = self
                .last_timestamp_ms
                .max(meta.updated_at)
                .max(item.completed_at);
            self.completed_item_sync.insert(item.id, meta);
            self.completed_items.insert(item.id, item);
        }
        for (entity_type, sync_id, deleted_at) in loaded_tombstones {
            self.last_timestamp_ms = self.last_timestamp_ms.max(deleted_at);
            self.tombstones.insert((entity_type, sync_id), deleted_at);
        }
        self.move_empty_categories_to_end()?;
        Ok(())
    }

    fn table_has_column(conn: &Connection, table: &str, col: &str) -> Result<bool, StoreError> {
        let pragma = format!("PRAGMA table_info({table})");
        let mut stmt = conn
            .prepare(&pragma)
            .map_err(|e| StoreError::Storage(format!("inspect {table} schema: {e}")))?;
        let rows = stmt
            .query_map([], |row| row.get::<_, String>(1))
            .map_err(|e| StoreError::Storage(format!("inspect {table} schema: {e}")))?;
        for row in rows {
            let name = row.map_err(|e| StoreError::Storage(format!("read {table} schema: {e}")))?;
            if name == col {
                return Ok(true);
            }
        }
        Ok(false)
    }

    fn migrate_categories(&self) -> Result<(), StoreError> {
        let conn = self.conn()?;
        if !Self::table_has_column(conn, "todos", "category_id")? {
            conn.execute_batch(
                "ALTER TABLE todos ADD COLUMN category_id INTEGER REFERENCES categories(id)",
            )
            .map_err(|e| StoreError::Storage(format!("migrate todo categories: {e}")))?;
        }
        Ok(())
    }

    fn migrate_category_icons(&self) -> Result<(), StoreError> {
        let conn = self.conn()?;
        if !Self::table_has_column(conn, "categories", "icon")? {
            conn.execute_batch("ALTER TABLE categories ADD COLUMN icon TEXT NOT NULL DEFAULT ''")
                .map_err(|e| StoreError::Storage(format!("migrate category icons: {e}")))?;
        }
        Ok(())
    }

    fn migrate_appearance_and_order(&mut self) -> Result<(), StoreError> {
        let conn = self.conn_mut()?;
        let tx = conn
            .transaction()
            .map_err(|e| StoreError::Storage(format!("begin appearance migration: {e}")))?;

        let columns = [
            ("categories", "position", "INTEGER NOT NULL DEFAULT 0"),
            ("categories", "color", "TEXT NOT NULL DEFAULT ''"),
            ("todos", "position", "INTEGER NOT NULL DEFAULT 0"),
        ];

        for (table, name, definition) in columns {
            if Self::table_has_column(&tx, table, name)? {
                continue;
            }
            tx.execute_batch(&format!("ALTER TABLE {table} ADD COLUMN {name} {definition}"))
                .map_err(|e| StoreError::Storage(format!("migrate {table} {name}: {e}")))?;
            if name == "position" {
                tx.execute_batch(&format!("UPDATE {table} SET position = id"))
                    .map_err(|e| StoreError::Storage(format!("initialize {table} order: {e}")))?;
            }
        }

        tx.execute_batch(
            "CREATE TABLE IF NOT EXISTS settings (key TEXT PRIMARY KEY, value TEXT NOT NULL)",
        )
        .map_err(|e| StoreError::Storage(format!("initialize settings: {e}")))?;

        tx.commit()
            .map_err(|e| StoreError::Storage(format!("save appearance migration: {e}")))?;
        Ok(())
    }

    fn migrate_subcategories(&mut self) -> Result<(), StoreError> {
        let conn = self.conn()?;
        if !Self::table_has_column(conn, "todos", "parent_id")? {
            conn.execute_batch(
                "ALTER TABLE todos ADD COLUMN parent_id INTEGER REFERENCES todos(id)",
            )
            .map_err(|e| StoreError::Storage(format!("migrate todos parent_id: {e}")))?;
        }
        Ok(())
    }

    fn migrate_category_width(&self) -> Result<(), StoreError> {
        let conn = self.conn()?;
        if !Self::table_has_column(conn, "categories", "width")? {
            conn.execute_batch("ALTER TABLE categories ADD COLUMN width INTEGER")
                .map_err(|e| StoreError::Storage(format!("migrate category width: {e}")))?;
        }
        Ok(())
    }

    fn migrate_category_height(&self) -> Result<(), StoreError> {
        let conn = self.conn()?;
        if !Self::table_has_column(conn, "categories", "height")? {
            conn.execute_batch("ALTER TABLE categories ADD COLUMN height INTEGER")
                .map_err(|e| StoreError::Storage(format!("migrate category height: {e}")))?;
        }
        Ok(())
    }

    fn migrate_todo_priority(&self) -> Result<(), StoreError> {
        let conn = self.conn()?;
        if !Self::table_has_column(conn, "todos", "high_priority")? {
            conn.execute_batch(
                "ALTER TABLE todos ADD COLUMN high_priority INTEGER NOT NULL DEFAULT 0 CHECK (high_priority IN (0, 1))",
            )
            .map_err(|e| StoreError::Storage(format!("migrate todo priority: {e}")))?;
        }
        Ok(())
    }

    fn recover_uncategorized(&mut self) -> Result<(), StoreError> {
        let conn = self.conn_mut()?;
        let count: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM todos WHERE category_id IS NULL",
                [],
                |row| row.get(0),
            )
            .map_err(|e| StoreError::Storage(format!("check uncategorized todos: {e}")))?;
        if count == 0 {
            return Ok(());
        }

        let tx = conn
            .transaction()
            .map_err(|e| StoreError::Storage(format!("begin todo recovery: {e}")))?;

        let mut name = "Recovered todos".to_string();
        let mut suffix = 2usize;
        loop {
            let exists: bool = tx
                .query_row(
                    "SELECT EXISTS(SELECT 1 FROM categories WHERE name = ?1 COLLATE NOCASE)",
                    params![name],
                    |row| row.get(0),
                )
                .map_err(|e| StoreError::Storage(format!("find recovery category: {e}")))?;
            if !exists {
                break;
            }
            name = format!("Recovered todos {suffix}");
            suffix += 1;
        }

        tx.execute(
            "INSERT INTO categories (name, position) SELECT ?1, COALESCE(MAX(position), -1) + 1 FROM categories",
            params![name],
        )
        .map_err(|e| StoreError::Storage(format!("create recovery category: {e}")))?;

        let id = tx.last_insert_rowid();
        tx.execute(
            "UPDATE todos SET category_id = ?1 WHERE category_id IS NULL",
            params![id],
        )
        .map_err(|e| StoreError::Storage(format!("recover uncategorized todos: {e}")))?;

        tx.commit()
            .map_err(|e| StoreError::Storage(format!("save recovered todos: {e}")))?;
        Ok(())
    }

    fn migrate_sync_metadata(&mut self) -> Result<(), StoreError> {
        let base_ts = now_utc_ms();
        let conn = self.conn_mut()?;
        let tx = conn
            .transaction()
            .map_err(|e| StoreError::Storage(format!("begin sync migration: {e}")))?;

        for table in ["categories", "todos"] {
            if !Self::table_has_column(&tx, table, "sync_id")? {
                tx.execute_batch(&format!("ALTER TABLE {table} ADD COLUMN sync_id TEXT"))
                    .map_err(|e| StoreError::Storage(format!("migrate {table} sync_id: {e}")))?;
            }
            if !Self::table_has_column(&tx, table, "updated_at")? {
                tx.execute_batch(&format!(
                    "ALTER TABLE {table} ADD COLUMN updated_at INTEGER NOT NULL DEFAULT 0"
                ))
                .map_err(|e| StoreError::Storage(format!("migrate {table} updated_at: {e}")))?;
            }

            let mut stmt = tx
                .prepare(&format!("SELECT id, sync_id, updated_at FROM {table}"))
                .map_err(|e| StoreError::Storage(format!("read {table} sync metadata: {e}")))?;
            let rows: Vec<(i64, Option<String>, i64)> = stmt
                .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))
                .map_err(|e| StoreError::Storage(format!("read {table} sync metadata: {e}")))?
                .collect::<Result<Vec<_>, _>>()
                .map_err(|e| StoreError::Storage(format!("read {table} sync metadata: {e}")))?;
            drop(stmt);

            for (row_id, existing_sync_id, existing_updated) in rows {
                let needs_id = existing_sync_id
                    .as_deref()
                    .is_none_or(|s| s.trim().is_empty());
                let needs_ts = existing_updated <= 0;
                if needs_id || needs_ts {
                    let sync_id = if needs_id {
                        Uuid::new_v4().to_string()
                    } else {
                        existing_sync_id.unwrap_or_default()
                    };
                    let updated_at = if needs_ts { base_ts } else { existing_updated };
                    tx.execute(
                        &format!("UPDATE {table} SET sync_id = ?1, updated_at = ?2 WHERE id = ?3"),
                        params![sync_id, updated_at, row_id],
                    )
                    .map_err(|e| {
                        StoreError::Storage(format!("backfill {table} sync metadata: {e}"))
                    })?;
                }
            }
        }

        tx.execute_batch(
            "CREATE UNIQUE INDEX IF NOT EXISTS idx_categories_sync_id ON categories(sync_id);
             CREATE UNIQUE INDEX IF NOT EXISTS idx_todos_sync_id ON todos(sync_id);
             CREATE TABLE IF NOT EXISTS sync_tombstones (
                 entity_type TEXT NOT NULL,
                 sync_id TEXT NOT NULL,
                 deleted_at INTEGER NOT NULL,
                 PRIMARY KEY (entity_type, sync_id)
             );",
        )
        .map_err(|e| StoreError::Storage(format!("create sync metadata schema: {e}")))?;

        tx.commit()
            .map_err(|e| StoreError::Storage(format!("save sync migration: {e}")))?;
        Ok(())
    }

    fn migrate_completed_items(&mut self) -> Result<(), StoreError> {
        let now = now_utc_ms();
        let conn = self.conn_mut()?;
        let tx = conn
            .transaction()
            .map_err(|e| StoreError::Storage(format!("begin completed items migration: {e}")))?;
        if !Self::table_has_column(&tx, "todos", "completed_at")? {
            tx.execute_batch("ALTER TABLE todos ADD COLUMN completed_at INTEGER")
                .map_err(|e| StoreError::Storage(format!("migrate todos completed_at: {e}")))?;
        }
        tx.execute(
            "UPDATE todos SET completed_at = CASE WHEN updated_at > 0 THEN updated_at ELSE ?1 END WHERE done = 1 AND completed_at IS NULL",
            params![now],
        )
        .map_err(|e| StoreError::Storage(format!("backfill completed_at: {e}")))?;
        tx.execute_batch(
            "CREATE TABLE IF NOT EXISTS completed_items (
                 id INTEGER PRIMARY KEY AUTOINCREMENT,
                 title TEXT NOT NULL,
                 category_name TEXT NOT NULL DEFAULT '',
                 category_icon TEXT NOT NULL DEFAULT '',
                 completed_at INTEGER NOT NULL,
                 sync_id TEXT NOT NULL UNIQUE,
                 updated_at INTEGER NOT NULL DEFAULT 0
             );",
        )
        .map_err(|e| StoreError::Storage(format!("create completed_items table: {e}")))?;
        tx.commit()
            .map_err(|e| StoreError::Storage(format!("save completed items migration: {e}")))?;
        Ok(())
    }

    pub(crate) fn local_completion_day(&self, timestamp_ms: i64) -> i64 {
        self.conn()
            .and_then(|conn| {
                conn.query_row(
                    "SELECT unixepoch(date(?1, 'unixepoch', 'localtime')) / 86400",
                    [timestamp_ms.div_euclid(1000)],
                    |row| row.get(0),
                )
                .map_err(|e| StoreError::Storage(format!("read local date: {e}")))
            })
            .unwrap_or_else(|_| timestamp_ms.div_euclid(86_400_000))
    }

    /// Moves any empty categories (categories with no items) to the end of the ordering,
    /// preserving the relative order of non-empty categories and of empty categories.
    pub fn move_empty_categories_to_end(&mut self) -> Result<bool, StoreError> {
        let occupied = self.todos.values().map(|todo| todo.category_id).collect();
        let Some(reordered) = self.empty_categories_order(&occupied, &HashSet::new()) else {
            return Ok(false);
        };
        let now = self.next_timestamp_ms();
        let tx = self
            .conn_mut()?
            .transaction()
            .map_err(|e| StoreError::Storage(format!("begin empty category reorder: {e}")))?;
        Self::write_category_order(&tx, Some(&reordered), now)?;
        tx.commit()
            .map_err(|e| StoreError::Storage(format!("save category order: {e}")))?;
        self.cache_category_order(Some(reordered), now);
        self.local_revision += 1;
        Ok(true)
    }

    fn empty_categories_order(
        &self,
        occupied: &HashSet<i64>,
        previously_occupied: &HashSet<i64>,
    ) -> Option<Vec<Category>> {
        let ordered = self.list_categories();
        let mut reordered = ordered.clone();
        reordered.sort_by_key(|category| {
            if occupied.contains(&category.id) {
                0
            } else if previously_occupied.contains(&category.id) {
                2
            } else {
                1
            }
        });
        (ordered != reordered).then_some(reordered)
    }

    fn write_category_order(
        tx: &rusqlite::Transaction<'_>,
        reordered: Option<&[Category]>,
        now: i64,
    ) -> Result<(), StoreError> {
        for (pos, category) in reordered.unwrap_or_default().iter().enumerate() {
            tx.execute(
                "UPDATE categories SET position = ?1, updated_at = ?2 WHERE id = ?3",
                params![pos as i64, now, category.id],
            )
            .map_err(|e| StoreError::Storage(format!("save category order: {e}")))?;
        }
        Ok(())
    }

    fn cache_category_order(&mut self, reordered: Option<Vec<Category>>, now: i64) {
        for (pos, mut category) in reordered.unwrap_or_default().into_iter().enumerate() {
            category.position = pos as i64;
            if let Some(meta) = self.category_sync.get_mut(&category.id) {
                meta.updated_at = now;
            }
            self.categories.insert(category.id, category);
        }
    }

    fn load_categories(&mut self) -> Result<(), StoreError> {
        let loaded = {
            let conn = self.conn()?;
            let mut stmt = conn
                .prepare("SELECT id, name, icon, color, position, width, height, sync_id, updated_at FROM categories")
                .map_err(|e| StoreError::Storage(format!("load categories: {e}")))?;
            let rows = stmt
                .query_map([], |row| {
                    Ok((
                        Category {
                            id: row.get(0)?,
                            name: row.get(1)?,
                            icon: row.get(2)?,
                            color: row.get(3)?,
                            position: row.get(4)?,
                            width: row.get(5)?,
                            height: row.get(6)?,
                        },
                        SyncMeta {
                            sync_id: row.get(7)?,
                            updated_at: row.get(8)?,
                        },
                    ))
                })
                .map_err(|e| StoreError::Storage(format!("load categories: {e}")))?;

            let mut items = Vec::new();
            for row in rows {
                let (item, meta) =
                    row.map_err(|e| StoreError::Storage(format!("read category: {e}")))?;
                if !valid_category_color(&item.color) {
                    return Err(StoreError::Storage(format!(
                        "read category {}: unknown color {:?}",
                        item.id, item.color
                    )));
                }
                if !valid_category_width(item.width) {
                    return Err(StoreError::Storage(format!(
                        "read category {}: invalid width {:?}",
                        item.id, item.width
                    )));
                }
                if !valid_category_height(item.height) {
                    return Err(StoreError::Storage(format!(
                        "read category {}: invalid height {:?}",
                        item.id, item.height
                    )));
                }
                items.push((item, meta));
            }
            items
        };

        for (item, meta) in loaded {
            self.last_timestamp_ms = self.last_timestamp_ms.max(meta.updated_at);
            self.category_sync.insert(item.id, meta);
            self.categories.insert(item.id, item);
        }
        Ok(())
    }

    pub fn local_revision(&self) -> u64 {
        self.local_revision
    }

    pub fn sync_config(&self) -> Option<SyncConfig> {
        self.sync_config.clone()
    }

    pub fn sync_etag(&self) -> Option<&str> {
        self.sync_etag.as_deref()
    }

    pub fn category_sync_id(&self, id: i64) -> Option<&str> {
        self.category_sync.get(&id).map(|m| m.sync_id.as_str())
    }

    pub fn todo_sync_id(&self, id: i64) -> Option<&str> {
        self.todo_sync.get(&id).map(|m| m.sync_id.as_str())
    }

    pub fn set_sync_config(
        &mut self,
        config: Option<&SyncConfig>,
        etag: Option<&str>,
    ) -> Result<(), StoreError> {
        let token_val = config.map(|c| c.token.as_str()).unwrap_or("");
        let gist_val = config.map(|c| c.gist_id.as_str()).unwrap_or("");
        let etag_val = etag.unwrap_or("");

        let conn = self.conn_mut()?;
        let tx = conn
            .transaction()
            .map_err(|e| StoreError::Storage(format!("begin sync config save: {e}")))?;
        for (key, val) in [
            ("sync_token", token_val),
            ("sync_gist_id", gist_val),
            ("sync_etag", etag_val),
        ] {
            if val.is_empty() {
                tx.execute("DELETE FROM settings WHERE key = ?1", params![key])
                    .map_err(|e| StoreError::Storage(format!("clear {key}: {e}")))?;
            } else {
                tx.execute(
                    "INSERT INTO settings (key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                    params![key, val],
                )
                .map_err(|e| StoreError::Storage(format!("save {key}: {e}")))?;
            }
        }
        tx.commit()
            .map_err(|e| StoreError::Storage(format!("save sync config: {e}")))?;

        self.sync_config = config.cloned();
        self.sync_etag = etag.filter(|s| !s.is_empty()).map(str::to_string);
        Ok(())
    }

    pub fn set_sync_etag(&mut self, etag: Option<&str>) -> Result<(), StoreError> {
        let etag_val = etag.unwrap_or("");
        if etag_val.is_empty() {
            self.conn()?
                .execute("DELETE FROM settings WHERE key = 'sync_etag'", [])
                .map_err(|e| StoreError::Storage(format!("clear sync_etag: {e}")))?;
        } else {
            self.conn()?
                .execute(
                    "INSERT INTO settings (key, value) VALUES ('sync_etag', ?1) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                    params![etag_val],
                )
                .map_err(|e| StoreError::Storage(format!("save sync_etag: {e}")))?;
        }
        self.sync_etag = etag.filter(|s| !s.is_empty()).map(str::to_string);
        Ok(())
    }

    pub fn export_sync_snapshot(&self) -> SyncSnapshot {
        let mut categories = Vec::with_capacity(self.categories.len());
        for cat in self.categories.values() {
            let Some(meta) = self.category_sync.get(&cat.id) else {
                continue;
            };
            categories.push(SyncCategory {
                sync_id: meta.sync_id.clone(),
                name: cat.name.clone(),
                icon: cat.icon.clone(),
                color: cat.color.clone(),
                position: cat.position,
                width: cat.width,
                height: cat.height,
                updated_at: meta.updated_at,
            });
        }

        let mut todos = Vec::with_capacity(self.todos.len());
        for item in self.todos.values() {
            let Some(meta) = self.todo_sync.get(&item.id) else {
                continue;
            };
            let Some(cat_meta) = self.category_sync.get(&item.category_id) else {
                continue;
            };
            let parent_sync_id = item
                .parent_id
                .and_then(|pid| self.todo_sync.get(&pid).map(|m| m.sync_id.clone()));
            todos.push(SyncTodo {
                sync_id: meta.sync_id.clone(),
                title: item.title.clone(),
                done: item.done,
                category_sync_id: cat_meta.sync_id.clone(),
                parent_sync_id,
                position: item.position,
                high_priority: item.high_priority,
                completed_at: item.completed_at,
                updated_at: meta.updated_at,
            });
        }

        let mut completed_items = Vec::with_capacity(self.completed_items.len());
        for item in self.completed_items.values() {
            let Some(meta) = self.completed_item_sync.get(&item.id) else {
                continue;
            };
            completed_items.push(SyncCompletedItem {
                sync_id: meta.sync_id.clone(),
                title: item.title.clone(),
                category_name: item.category_name.clone(),
                category_icon: item.category_icon.clone(),
                completed_at: item.completed_at,
                updated_at: meta.updated_at,
            });
        }

        let tombstones = self
            .tombstones
            .iter()
            .map(|((entity_type, sync_id), &deleted_at)| SyncTombstone {
                entity_type: entity_type.clone(),
                sync_id: sync_id.clone(),
                deleted_at,
            })
            .collect();

        let mut snapshot = SyncSnapshot {
            schema_version: SYNC_SCHEMA_VERSION,
            theme: SyncTheme {
                value: self.app_theme.clone(),
                updated_at: self.theme_updated_at,
            },
            categories,
            todos,
            completed_items,
            tombstones,
        };
        snapshot.canonicalize();
        snapshot
    }

    /// Replaces local state with `merged` without bumping `local_revision`, preserving
    /// local integer IDs where `sync_id` matches so active UI state stays intact.
    pub fn apply_sync_snapshot(&mut self, merged: &SyncSnapshot) -> Result<bool, StoreError> {
        let current = self.export_sync_snapshot();
        let mut target = merged.clone();
        target.canonicalize();
        if current == target {
            return Ok(false);
        }

        let theme_value = if valid_app_theme(&target.theme.value) {
            target.theme.value.clone()
        } else {
            DEFAULT_THEME.to_string()
        };
        let theme_updated_at = target.theme.updated_at;

        let existing_cat_ids: HashMap<&str, i64> = self
            .category_sync
            .iter()
            .map(|(&id, meta)| (meta.sync_id.as_str(), id))
            .collect();
        let existing_todo_ids: HashMap<&str, i64> = self
            .todo_sync
            .iter()
            .map(|(&id, meta)| (meta.sync_id.as_str(), id))
            .collect();
        let existing_completed_ids: HashMap<&str, i64> = self
            .completed_item_sync
            .iter()
            .map(|(&id, meta)| (meta.sync_id.as_str(), id))
            .collect();

        let mut next_cat_id = self.categories.keys().copied().max().unwrap_or(0) + 1;
        let mut cat_id_by_sync: HashMap<String, i64> = HashMap::with_capacity(target.categories.len());
        let mut new_categories = HashMap::with_capacity(target.categories.len());
        let mut new_category_sync = HashMap::with_capacity(target.categories.len());

        for sc in &target.categories {
            let id = match existing_cat_ids.get(sc.sync_id.as_str()) {
                Some(&existing_id) => existing_id,
                None => {
                    let assigned = next_cat_id;
                    next_cat_id += 1;
                    assigned
                }
            };
            let icon = if valid_category_icon(&sc.icon) {
                sc.icon.clone()
            } else {
                String::new()
            };
            let color = if valid_category_color(&sc.color) {
                sc.color.clone()
            } else {
                String::new()
            };
            let width = if valid_category_width(sc.width) {
                sc.width
            } else {
                None
            };
            let height = if valid_category_height(sc.height) {
                sc.height
            } else {
                None
            };
            cat_id_by_sync.insert(sc.sync_id.clone(), id);
            new_categories.insert(
                id,
                Category {
                    id,
                    name: sc.name.clone(),
                    icon,
                    color,
                    position: sc.position,
                    width,
                    height,
                },
            );
            new_category_sync.insert(
                id,
                SyncMeta {
                    sync_id: sc.sync_id.clone(),
                    updated_at: sc.updated_at,
                },
            );
        }

        let mut next_todo_id = self.todos.keys().copied().max().unwrap_or(0) + 1;
        let mut todo_id_by_sync: HashMap<String, i64> = HashMap::with_capacity(target.todos.len());
        for st in &target.todos {
            if !cat_id_by_sync.contains_key(&st.category_sync_id) {
                continue;
            }
            let id = match existing_todo_ids.get(st.sync_id.as_str()) {
                Some(&existing_id) => existing_id,
                None => {
                    let assigned = next_todo_id;
                    next_todo_id += 1;
                    assigned
                }
            };
            todo_id_by_sync.insert(st.sync_id.clone(), id);
        }

        let mut new_todos = HashMap::with_capacity(todo_id_by_sync.len());
        let mut new_todo_sync = HashMap::with_capacity(todo_id_by_sync.len());
        for st in &target.todos {
            let Some(&id) = todo_id_by_sync.get(&st.sync_id) else {
                continue;
            };
            let Some(&category_id) = cat_id_by_sync.get(&st.category_sync_id) else {
                continue;
            };
            let parent_id = st
                .parent_sync_id
                .as_ref()
                .and_then(|pid| todo_id_by_sync.get(pid).copied());
            new_todos.insert(
                id,
                Todo {
                    id,
                    title: st.title.clone(),
                    done: st.done,
                    category_id,
                    position: st.position,
                    parent_id,
                    high_priority: st.high_priority,
                    completed_at: st.done.then_some(st.completed_at.unwrap_or(st.updated_at)),
                },
            );
            new_todo_sync.insert(
                id,
                SyncMeta {
                    sync_id: st.sync_id.clone(),
                    updated_at: st.updated_at,
                },
            );
        }

        let mut next_completed_id = self.completed_items.keys().copied().max().unwrap_or(0) + 1;
        let mut new_completed = HashMap::with_capacity(target.completed_items.len());
        let mut new_completed_sync = HashMap::with_capacity(target.completed_items.len());
        for sc in &target.completed_items {
            let id = match existing_completed_ids.get(sc.sync_id.as_str()) {
                Some(&existing_id) => existing_id,
                None => {
                    let assigned = next_completed_id;
                    next_completed_id += 1;
                    assigned
                }
            };
            let category_icon = if valid_category_icon(&sc.category_icon) {
                sc.category_icon.clone()
            } else {
                String::new()
            };
            new_completed.insert(
                id,
                CompletedItem {
                    id,
                    title: sc.title.clone(),
                    category_name: sc.category_name.clone(),
                    category_icon,
                    completed_at: sc.completed_at,
                    archived: true,
                },
            );
            new_completed_sync.insert(
                id,
                SyncMeta {
                    sync_id: sc.sync_id.clone(),
                    updated_at: sc.updated_at,
                },
            );
        }

        let mut new_tombstones = HashMap::with_capacity(target.tombstones.len());
        for t in &target.tombstones {
            new_tombstones.insert((t.entity_type.clone(), t.sync_id.clone()), t.deleted_at);
        }

        let conn = self.conn_mut()?;
        let tx = conn
            .transaction()
            .map_err(|e| StoreError::Storage(format!("begin sync apply: {e}")))?;
        tx.execute("DELETE FROM todos WHERE parent_id IS NOT NULL", [])
            .map_err(|e| StoreError::Storage(format!("clear subtodos for sync: {e}")))?;
        tx.execute("DELETE FROM todos", [])
            .map_err(|e| StoreError::Storage(format!("clear todos for sync: {e}")))?;
        tx.execute("DELETE FROM categories", [])
            .map_err(|e| StoreError::Storage(format!("clear categories for sync: {e}")))?;
        tx.execute("DELETE FROM completed_items", [])
            .map_err(|e| StoreError::Storage(format!("clear completed items for sync: {e}")))?;
        tx.execute("DELETE FROM sync_tombstones", [])
            .map_err(|e| StoreError::Storage(format!("clear tombstones for sync: {e}")))?;

        for (&id, cat) in &new_categories {
            let meta = &new_category_sync[&id];
            tx.execute(
                "INSERT INTO categories (id, name, icon, color, position, width, height, sync_id, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
                params![
                    cat.id,
                    cat.name,
                    cat.icon,
                    cat.color,
                    cat.position,
                    cat.width,
                    cat.height,
                    meta.sync_id,
                    meta.updated_at,
                ],
            )
            .map_err(|e| StoreError::Storage(format!("insert synced category: {e}")))?;
        }

        // Top-level todos before children so foreign key on parent_id is satisfied
        for (&id, item) in new_todos.iter().filter(|(_, t)| t.parent_id.is_none()) {
            let meta = &new_todo_sync[&id];
            tx.execute(
                "INSERT INTO todos (id, title, done, category_id, position, parent_id, high_priority, completed_at, sync_id, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
                params![
                    item.id,
                    item.title,
                    item.done,
                    item.category_id,
                    item.position,
                    item.parent_id,
                    item.high_priority,
                    item.completed_at,
                    meta.sync_id,
                    meta.updated_at,
                ],
            )
            .map_err(|e| StoreError::Storage(format!("insert synced todo: {e}")))?;
        }
        for (&id, item) in new_todos.iter().filter(|(_, t)| t.parent_id.is_some()) {
            let meta = &new_todo_sync[&id];
            tx.execute(
                "INSERT INTO todos (id, title, done, category_id, position, parent_id, high_priority, completed_at, sync_id, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
                params![
                    item.id,
                    item.title,
                    item.done,
                    item.category_id,
                    item.position,
                    item.parent_id,
                    item.high_priority,
                    item.completed_at,
                    meta.sync_id,
                    meta.updated_at,
                ],
            )
            .map_err(|e| StoreError::Storage(format!("insert synced subtodo: {e}")))?;
        }

        for (&id, item) in &new_completed {
            let meta = &new_completed_sync[&id];
            tx.execute(
                "INSERT INTO completed_items (id, title, category_name, category_icon, completed_at, sync_id, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                params![
                    item.id,
                    item.title,
                    item.category_name,
                    item.category_icon,
                    item.completed_at,
                    meta.sync_id,
                    meta.updated_at,
                ],
            )
            .map_err(|e| StoreError::Storage(format!("insert synced completed item: {e}")))?;
        }

        for ((entity_type, sync_id), deleted_at) in &new_tombstones {
            tx.execute(
                "INSERT INTO sync_tombstones (entity_type, sync_id, deleted_at) VALUES (?1, ?2, ?3)",
                params![entity_type, sync_id, deleted_at],
            )
            .map_err(|e| StoreError::Storage(format!("insert synced tombstone: {e}")))?;
        }

        tx.execute(
            "INSERT INTO settings (key, value) VALUES ('theme', ?1) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![theme_value],
        )
        .map_err(|e| StoreError::Storage(format!("save synced theme: {e}")))?;
        tx.execute(
            "INSERT INTO settings (key, value) VALUES ('theme_updated_at', ?1) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![theme_updated_at.to_string()],
        )
        .map_err(|e| StoreError::Storage(format!("save synced theme timestamp: {e}")))?;

        tx.commit()
            .map_err(|e| StoreError::Storage(format!("commit sync apply: {e}")))?;

        for meta in new_category_sync.values() {
            self.last_timestamp_ms = self.last_timestamp_ms.max(meta.updated_at);
        }
        for meta in new_todo_sync.values() {
            self.last_timestamp_ms = self.last_timestamp_ms.max(meta.updated_at);
        }
        for meta in new_completed_sync.values() {
            self.last_timestamp_ms = self.last_timestamp_ms.max(meta.updated_at);
        }
        for &deleted_at in new_tombstones.values() {
            self.last_timestamp_ms = self.last_timestamp_ms.max(deleted_at);
        }
        self.last_timestamp_ms = self.last_timestamp_ms.max(theme_updated_at);

        self.categories = new_categories;
        self.category_sync = new_category_sync;
        self.todos = new_todos;
        self.todo_sync = new_todo_sync;
        self.completed_items = new_completed;
        self.completed_item_sync = new_completed_sync;
        self.tombstones = new_tombstones;
        self.app_theme = theme_value;
        self.theme_updated_at = theme_updated_at;
        Ok(true)
    }

    pub fn app_theme(&self) -> &str {
        &self.app_theme
    }

    pub fn category(&self, id: i64) -> Option<Category> {
        self.categories.get(&id).cloned()
    }

    pub fn todo(&self, id: i64) -> Option<Todo> {
        self.todos.get(&id).cloned()
    }

    pub fn add_in_category(&mut self, title: &str, category_id: i64) -> Result<i64, StoreError> {
        let title = title.trim().to_string();
        if title.is_empty() {
            return Err(StoreError::Validation("enter a todo first".into()));
        }
        if !self.categories.contains_key(&category_id) {
            return Err(StoreError::CategoryNotFound);
        }
        let position = self
            .todos
            .values()
            .filter(|t| t.category_id == category_id && t.parent_id.is_none())
            .map(|t| t.position + 1)
            .max()
            .unwrap_or(0);

        let sync_id = Uuid::new_v4().to_string();
        let now = self.next_timestamp_ms();
        let conn = self.conn()?;
        conn.execute(
            "INSERT INTO todos (title, category_id, position, parent_id, sync_id, updated_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![title, category_id, position, None::<i64>, sync_id, now],
        )
        .map_err(|e| StoreError::Storage(format!("save todo: {e}")))?;
        let id = conn.last_insert_rowid();
        self.todo_sync.insert(
            id,
            SyncMeta {
                sync_id,
                updated_at: now,
            },
        );
        self.todos.insert(
            id,
            Todo {
                id,
                title,
                done: false,
                category_id,
                position,
                parent_id: None,
                high_priority: false,
                completed_at: None,
            },
        );
        self.local_revision += 1;
        Ok(id)
    }

    pub fn add_category(&mut self, name: &str) -> Result<i64, StoreError> {
        self.add_category_with_icon(name, "")
    }

    pub fn add_category_with_icon(&mut self, name: &str, icon: &str) -> Result<i64, StoreError> {
        if !valid_category_icon(icon) {
            return Err(StoreError::Validation(
                "choose a category emoji from the picker".into(),
            ));
        }
        let name = name.trim().to_string();
        if name.is_empty() {
            return Err(StoreError::Validation(
                "enter a category name first".into(),
            ));
        }
        let lower = name.to_lowercase();
        if self
            .categories
            .values()
            .any(|item| item.name.to_lowercase() == lower)
        {
            return Err(StoreError::Validation(
                "a category with that name already exists".into(),
            ));
        }
        let position = self
            .categories
            .values()
            .map(|c| c.position + 1)
            .max()
            .unwrap_or(0);

        let sync_id = Uuid::new_v4().to_string();
        let now = self.next_timestamp_ms();
        let conn = self.conn()?;
        conn.execute(
            "INSERT INTO categories (name, icon, position, sync_id, updated_at) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![name, icon, position, sync_id, now],
        )
        .map_err(|e| StoreError::Storage(format!("save category: {e}")))?;
        let id = conn.last_insert_rowid();
        self.category_sync.insert(
            id,
            SyncMeta {
                sync_id,
                updated_at: now,
            },
        );
        self.categories.insert(
            id,
            Category {
                id,
                name,
                icon: icon.to_string(),
                color: String::new(),
                position,
                width: None,
                height: None,
            },
        );
        self.local_revision += 1;
        Ok(id)
    }

    pub fn set_category_icon(&mut self, id: i64, icon: &str) -> Result<(), StoreError> {
        if !self.categories.contains_key(&id) {
            return Err(StoreError::CategoryNotFound);
        }
        if !valid_category_icon(icon) {
            return Err(StoreError::Validation(
                "choose a category emoji from the picker".into(),
            ));
        }
        let now = self.next_timestamp_ms();
        self.conn()?
            .execute(
                "UPDATE categories SET icon = ?1, updated_at = ?2 WHERE id = ?3",
                params![icon, now, id],
            )
            .map_err(|e| StoreError::Storage(format!("save category icon: {e}")))?;
        if let Some(item) = self.categories.get_mut(&id) {
            item.icon = icon.to_string();
        }
        if let Some(meta) = self.category_sync.get_mut(&id) {
            meta.updated_at = now;
        }
        self.local_revision += 1;
        Ok(())
    }

    pub fn set_category_color(&mut self, id: i64, color: &str) -> Result<(), StoreError> {
        if !self.categories.contains_key(&id) {
            return Err(StoreError::CategoryNotFound);
        }
        if !valid_category_color(color) {
            return Err(StoreError::Validation(
                "choose a valid category color".into(),
            ));
        }
        let now = self.next_timestamp_ms();
        self.conn()?
            .execute(
                "UPDATE categories SET color = ?1, updated_at = ?2 WHERE id = ?3",
                params![color, now, id],
            )
            .map_err(|e| StoreError::Storage(format!("save category color: {e}")))?;
        if let Some(item) = self.categories.get_mut(&id) {
            item.color = color.to_string();
        }
        if let Some(meta) = self.category_sync.get_mut(&id) {
            meta.updated_at = now;
        }
        self.local_revision += 1;
        Ok(())
    }

    pub fn set_category_width(&mut self, id: i64, width: Option<i64>) -> Result<(), StoreError> {
        if !self.categories.contains_key(&id) {
            return Err(StoreError::CategoryNotFound);
        }
        if !valid_category_width(width) {
            return Err(StoreError::Validation(format!(
                "category width must be between {} and {} pixels",
                CELL_MIN_WIDTH as i64, CELL_MAX_WIDTH as i64
            )));
        }
        let now = self.next_timestamp_ms();
        self.conn()?
            .execute(
                "UPDATE categories SET width = ?1, updated_at = ?2 WHERE id = ?3",
                params![width, now, id],
            )
            .map_err(|e| StoreError::Storage(format!("save category width: {e}")))?;
        if let Some(item) = self.categories.get_mut(&id) {
            item.width = width;
        }
        if let Some(meta) = self.category_sync.get_mut(&id) {
            meta.updated_at = now;
        }
        self.local_revision += 1;
        Ok(())
    }

    pub fn set_category_height(&mut self, id: i64, height: Option<i64>) -> Result<(), StoreError> {
        if !self.categories.contains_key(&id) {
            return Err(StoreError::CategoryNotFound);
        }
        if !valid_category_height(height) {
            return Err(StoreError::Validation(format!(
                "category height must be between {} and {} pixels",
                CELL_MIN_HEIGHT as i64, CELL_MAX_HEIGHT as i64
            )));
        }
        let now = self.next_timestamp_ms();
        self.conn()?
            .execute(
                "UPDATE categories SET height = ?1, updated_at = ?2 WHERE id = ?3",
                params![height, now, id],
            )
            .map_err(|e| StoreError::Storage(format!("save category height: {e}")))?;
        if let Some(item) = self.categories.get_mut(&id) {
            item.height = height;
        }
        if let Some(meta) = self.category_sync.get_mut(&id) {
            meta.updated_at = now;
        }
        self.local_revision += 1;
        Ok(())
    }

    pub fn set_category_size(
        &mut self,
        id: i64,
        width: Option<i64>,
        height: Option<i64>,
    ) -> Result<(), StoreError> {
        if !self.categories.contains_key(&id) {
            return Err(StoreError::CategoryNotFound);
        }
        if !valid_category_width(width) {
            return Err(StoreError::Validation(format!(
                "category width must be between {} and {} pixels",
                CELL_MIN_WIDTH as i64, CELL_MAX_WIDTH as i64
            )));
        }
        if !valid_category_height(height) {
            return Err(StoreError::Validation(format!(
                "category height must be between {} and {} pixels",
                CELL_MIN_HEIGHT as i64, CELL_MAX_HEIGHT as i64
            )));
        }
        let now = self.next_timestamp_ms();
        self.conn()?
            .execute(
                "UPDATE categories SET width = ?1, height = ?2, updated_at = ?3 WHERE id = ?4",
                params![width, height, now, id],
            )
            .map_err(|e| StoreError::Storage(format!("save category size: {e}")))?;
        if let Some(item) = self.categories.get_mut(&id) {
            item.width = width;
            item.height = height;
        }
        if let Some(meta) = self.category_sync.get_mut(&id) {
            meta.updated_at = now;
        }
        self.local_revision += 1;
        Ok(())
    }

    pub fn set_app_theme(&mut self, name: &str) -> Result<(), StoreError> {
        if !valid_app_theme(name) {
            return Err(StoreError::Validation("choose a valid theme".into()));
        }
        let now = self.next_timestamp_ms();
        let conn = self.conn_mut()?;
        let tx = conn
            .transaction()
            .map_err(|e| StoreError::Storage(format!("begin theme update: {e}")))?;
        tx.execute(
            "INSERT INTO settings (key, value) VALUES ('theme', ?1) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![name],
        )
        .map_err(|e| StoreError::Storage(format!("save theme: {e}")))?;
        tx.execute(
            "INSERT INTO settings (key, value) VALUES ('theme_updated_at', ?1) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![now.to_string()],
        )
        .map_err(|e| StoreError::Storage(format!("save theme timestamp: {e}")))?;
        tx.commit()
            .map_err(|e| StoreError::Storage(format!("save theme: {e}")))?;
        self.app_theme = name.to_string();
        self.theme_updated_at = now;
        self.local_revision += 1;
        Ok(())
    }

    pub fn list_categories(&self) -> Vec<Category> {
        let mut items: Vec<Category> = self.categories.values().cloned().collect();
        items.sort_by(|a, b| a.position.cmp(&b.position).then_with(|| a.id.cmp(&b.id)));
        items
    }

    pub fn delete_category(&mut self, id: i64) -> Result<(), StoreError> {
        if !self.categories.contains_key(&id) {
            return Err(StoreError::CategoryNotFound);
        }
        let now = self.next_timestamp_ms();
        let cat_sync_id = self.category_sync.get(&id).map(|m| m.sync_id.clone());
        let todo_sync_ids: Vec<(i64, String)> = self
            .todos
            .values()
            .filter(|t| t.category_id == id)
            .filter_map(|t| {
                self.todo_sync
                    .get(&t.id)
                    .map(|m| (t.id, m.sync_id.clone()))
            })
            .collect();

        let to_archive = self.completed_records(
            self.todos.values().filter(|todo| todo.category_id == id),
            now,
        );
        let conn = self.conn_mut()?;
        let tx = conn
            .transaction()
            .map_err(|e| StoreError::Storage(format!("begin category deletion: {e}")))?;
        let archived_records = Self::write_completed_records(&tx, to_archive)?;
        tx.execute(
            "DELETE FROM todos WHERE category_id = ?1 AND parent_id IS NOT NULL",
            params![id],
        )
        .map_err(|e| StoreError::Storage(format!("delete category todos: {e}")))?;
        tx.execute("DELETE FROM todos WHERE category_id = ?1", params![id])
            .map_err(|e| StoreError::Storage(format!("delete category todos: {e}")))?;
        tx.execute("DELETE FROM categories WHERE id = ?1", params![id])
            .map_err(|e| StoreError::Storage(format!("delete category: {e}")))?;
        if let Some(ref c_sync) = cat_sync_id {
            tx.execute(
                "INSERT INTO sync_tombstones (entity_type, sync_id, deleted_at)
                 VALUES ('category', ?1, ?2)
                 ON CONFLICT(entity_type, sync_id) DO UPDATE SET deleted_at = MAX(deleted_at, excluded.deleted_at)",
                params![c_sync, now],
            )
            .map_err(|e| StoreError::Storage(format!("record category tombstone: {e}")))?;
        }
        for (_, t_sync) in &todo_sync_ids {
            tx.execute(
                "INSERT INTO sync_tombstones (entity_type, sync_id, deleted_at)
                 VALUES ('todo', ?1, ?2)
                 ON CONFLICT(entity_type, sync_id) DO UPDATE SET deleted_at = MAX(deleted_at, excluded.deleted_at)",
                params![t_sync, now],
            )
            .map_err(|e| StoreError::Storage(format!("record todo tombstone: {e}")))?;
        }
        tx.commit()
            .map_err(|e| StoreError::Storage(format!("save category deletion: {e}")))?;

        self.cache_completed_records(archived_records);
        self.categories.remove(&id);
        self.category_sync.remove(&id);
        if let Some(c_sync) = cat_sync_id {
            self.tombstones
                .entry(("category".into(), c_sync))
                .and_modify(|d| *d = (*d).max(now))
                .or_insert(now);
        }
        for (tid, t_sync) in todo_sync_ids {
            self.todo_sync.remove(&tid);
            self.tombstones
                .entry(("todo".into(), t_sync))
                .and_modify(|d| *d = (*d).max(now))
                .or_insert(now);
        }
        self.todos.retain(|_, item| item.category_id != id);
        self.local_revision += 1;
        Ok(())
    }

    pub fn set_title(&mut self, id: i64, title: &str) -> Result<(), StoreError> {
        if !self.todos.contains_key(&id) {
            return Err(StoreError::TodoNotFound);
        }
        let title = title.trim().to_string();
        if title.is_empty() {
            return Err(StoreError::Validation("enter a todo first".into()));
        }
        let now = self.next_timestamp_ms();
        self.conn()?
            .execute(
                "UPDATE todos SET title = ?1, updated_at = ?2 WHERE id = ?3",
                params![title, now, id],
            )
            .map_err(|e| StoreError::Storage(format!("save todo title: {e}")))?;
        if let Some(item) = self.todos.get_mut(&id) {
            item.title = title;
        }
        if let Some(meta) = self.todo_sync.get_mut(&id) {
            meta.updated_at = now;
        }
        self.local_revision += 1;
        Ok(())
    }

    pub fn list(&self) -> Vec<Todo> {
        let mut todos: Vec<Todo> = self.todos.values().cloned().collect();
        todos.sort_by_key(|item| item.id);
        todos
    }

    /// Top-level todos of a category, in display order.
    pub fn list_category_todos(&self, category_id: i64) -> Vec<Todo> {
        self.list_siblings(category_id, None)
    }

    /// Sub-items nested under a todo, in display order.
    pub fn list_subtodos(&self, parent_id: i64) -> Vec<Todo> {
        match self.todos.get(&parent_id) {
            Some(parent) => self.list_siblings(parent.category_id, Some(parent_id)),
            None => Vec::new(),
        }
    }

    /// Returns true if the given todo currently has nested sub-items.
    pub fn has_children(&self, id: i64) -> bool {
        self.todos.values().any(|t| t.parent_id == Some(id))
    }

    fn list_siblings(&self, category_id: i64, parent_id: Option<i64>) -> Vec<Todo> {
        let mut items: Vec<Todo> = self
            .todos
            .values()
            .filter(|item| item.category_id == category_id && item.parent_id == parent_id)
            .cloned()
            .collect();
        items.sort_by(|a, b| a.position.cmp(&b.position).then_with(|| a.id.cmp(&b.id)));
        items
    }

    pub fn move_category(&mut self, id: i64, index: isize) -> Result<(), StoreError> {
        let Some(moving) = self.categories.get(&id).cloned() else {
            return Err(StoreError::CategoryNotFound);
        };
        let groups = self.list_categories();
        let mut remaining: Vec<Category> = groups.into_iter().filter(|g| g.id != id).collect();
        if index < 0 || (index as usize) > remaining.len() {
            return Err(StoreError::Validation("invalid category position".into()));
        }
        remaining.insert(index as usize, moving);

        let now = self.next_timestamp_ms();
        let conn = self.conn_mut()?;
        let tx = conn
            .transaction()
            .map_err(|e| StoreError::Storage(format!("begin category reorder: {e}")))?;
        for (pos, group) in remaining.iter().enumerate() {
            tx.execute(
                "UPDATE categories SET position = ?1, updated_at = ?2 WHERE id = ?3",
                params![pos as i64, now, group.id],
            )
            .map_err(|e| StoreError::Storage(format!("save category order: {e}")))?;
        }
        tx.commit()
            .map_err(|e| StoreError::Storage(format!("save category order: {e}")))?;

        for (pos, mut group) in remaining.into_iter().enumerate() {
            group.position = pos as i64;
            if let Some(meta) = self.category_sync.get_mut(&group.id) {
                meta.updated_at = now;
            }
            self.categories.insert(group.id, group);
        }
        self.local_revision += 1;
        Ok(())
    }

    /// Moves a todo to `index` within a category's top-level list.
    pub fn move_todo(&mut self, id: i64, category_id: i64, index: isize) -> Result<(), StoreError> {
        self.move_todo_to(id, category_id, None, index)
    }

    /// Moves a todo to `index` among the siblings under `parent_id`, or among the
    /// category's top-level items when `parent_id` is `None`. Items with sub-items
    /// carry their sub-items with them and cannot themselves be nested (max depth = 1).
    pub fn move_todo_to(
        &mut self,
        id: i64,
        category_id: i64,
        parent_id: Option<i64>,
        index: isize,
    ) -> Result<(), StoreError> {
        let Some(mut item) = self.todos.get(&id).cloned() else {
            return Err(StoreError::TodoNotFound);
        };
        if !self.categories.contains_key(&category_id) {
            return Err(StoreError::CategoryNotFound);
        }
        let children: Vec<i64> = self
            .todos
            .values()
            .filter(|t| t.parent_id == Some(id))
            .map(|t| t.id)
            .collect();
        if let Some(parent) = parent_id {
            if parent == id {
                return Err(StoreError::Validation(
                    "a todo cannot be nested under itself".into(),
                ));
            }
            if !children.is_empty() {
                return Err(StoreError::Validation(
                    "items with sub-items cannot be nested".into(),
                ));
            }
            let parent_todo = self.todos.get(&parent).ok_or(StoreError::TodoNotFound)?;
            if parent_todo.parent_id.is_some() {
                return Err(StoreError::Validation(
                    "sub-items cannot be nested more than one level deep".into(),
                ));
            }
            if parent_todo.category_id != category_id {
                return Err(StoreError::Validation(
                    "parent todo belongs to another category".into(),
                ));
            }
        }
        let mut remaining: Vec<Todo> = self
            .list_siblings(category_id, parent_id)
            .into_iter()
            .filter(|t| t.id != id)
            .collect();
        if index < 0 || (index as usize) > remaining.len() {
            return Err(StoreError::Validation("invalid todo position".into()));
        }
        let old_parent = item.parent_id;
        let old_category_id = item.category_id;
        item.category_id = category_id;
        item.parent_id = parent_id;
        remaining.insert(index as usize, item);

        let mut parent_done_updates: Vec<(i64, bool)> = Vec::new();
        if children.is_empty() {
            if let Some(p) = parent_id {
                let all_done = remaining.iter().all(|t| t.done);
                if self.todos.get(&p).is_some_and(|g| g.done != all_done) {
                    parent_done_updates.push((p, all_done));
                }
            }
            if let Some(old_p) = old_parent {
                if old_parent != parent_id {
                    let old_children: Vec<&Todo> = self
                        .todos
                        .values()
                        .filter(|t| t.parent_id == Some(old_p) && t.id != id)
                        .collect();
                    if !old_children.is_empty() {
                        let all_done = old_children.iter().all(|t| t.done);
                        if self.todos.get(&old_p).is_some_and(|g| g.done != all_done) {
                            parent_done_updates.push((old_p, all_done));
                        }
                    }
                }
            }
        }

        let reordered_categories = if old_category_id != category_id {
            let occupied: HashSet<_> = self
                .todos
                .values()
                .filter(|t| t.id != id && t.parent_id != Some(id))
                .map(|t| t.category_id)
                .chain([category_id])
                .collect();
            if occupied.contains(&old_category_id) {
                None
            } else {
                self.empty_categories_order(&occupied, &HashSet::from([old_category_id]))
            }
        } else {
            None
        };
        let now = self.next_timestamp_ms();
        let conn = self.conn_mut()?;
        let tx = conn
            .transaction()
            .map_err(|e| StoreError::Storage(format!("begin todo move: {e}")))?;
        for (pos, target) in remaining.iter().enumerate() {
            tx.execute(
                "UPDATE todos SET category_id = ?1, parent_id = ?2, position = ?3, updated_at = ?4 WHERE id = ?5",
                params![category_id, parent_id, pos as i64, now, target.id],
            )
            .map_err(|e| StoreError::Storage(format!("save todo order: {e}")))?;
        }
        if !children.is_empty() {
            tx.execute(
                "UPDATE todos SET category_id = ?1, updated_at = ?2 WHERE parent_id = ?3",
                params![category_id, now, id],
            )
            .map_err(|e| StoreError::Storage(format!("move sub-category todos: {e}")))?;
        }
        for (parent, done) in &parent_done_updates {
            let completed_at = if *done { Some(now) } else { None };
            tx.execute(
                "UPDATE todos SET done = ?1, completed_at = ?2, updated_at = ?3 WHERE id = ?4",
                params![done, completed_at, now, parent],
            )
            .map_err(|e| StoreError::Storage(format!("save completion: {e}")))?;
        }
        Self::write_category_order(&tx, reordered_categories.as_deref(), now)?;
        tx.commit()
            .map_err(|e| StoreError::Storage(format!("save todo order: {e}")))?;

        for (pos, mut target) in remaining.into_iter().enumerate() {
            target.category_id = category_id;
            target.parent_id = parent_id;
            target.position = pos as i64;
            if let Some(meta) = self.todo_sync.get_mut(&target.id) {
                meta.updated_at = now;
            }
            self.todos.insert(target.id, target);
        }
        for child in children {
            if let Some(t) = self.todos.get_mut(&child) {
                t.category_id = category_id;
            }
            if let Some(meta) = self.todo_sync.get_mut(&child) {
                meta.updated_at = now;
            }
        }
        for (parent, done) in parent_done_updates {
            if let Some(t) = self.todos.get_mut(&parent) {
                t.done = done;
                t.completed_at = if done { Some(now) } else { None };
            }
            if let Some(meta) = self.todo_sync.get_mut(&parent) {
                meta.updated_at = now;
            }
        }
        self.cache_category_order(reordered_categories, now);
        self.local_revision += 1;
        Ok(())
    }

    /// Sets completion. Toggling a parent item applies to all of its sub-items; toggling a
    /// sub-item checks the parent once every sibling is done (and unchecks it otherwise).
    pub fn set_done(&mut self, id: i64, done: bool) -> Result<(), StoreError> {
        let Some(item) = self.todos.get(&id).cloned() else {
            return Err(StoreError::TodoNotFound);
        };
        let children: Vec<i64> = self
            .todos
            .values()
            .filter(|t| t.parent_id == Some(id))
            .map(|t| t.id)
            .collect();
        let mut updates: Vec<(i64, bool)> = vec![(id, done)];
        if !children.is_empty() {
            updates.extend(children.into_iter().map(|child_id| (child_id, done)));
        } else if let Some(parent) = item.parent_id {
            let all_done = self
                .todos
                .values()
                .filter(|t| t.parent_id == Some(parent))
                .all(|t| if t.id == id { done } else { t.done });
            if self.todos.get(&parent).is_some_and(|g| g.done != all_done) {
                updates.push((parent, all_done));
            }
        }

        let now = self.next_timestamp_ms();
        let resolved_updates: Vec<(i64, bool, Option<i64>)> = updates
            .into_iter()
            .map(|(target, value)| {
                let completed_at = if value {
                    Some(
                        self.todos
                            .get(&target)
                            .and_then(|t| if t.done { t.completed_at } else { None })
                            .unwrap_or(now),
                    )
                } else {
                    None
                };
                (target, value, completed_at)
            })
            .collect();

        let conn = self.conn_mut()?;
        let tx = conn
            .transaction()
            .map_err(|e| StoreError::Storage(format!("begin completion: {e}")))?;
        for (target, value, completed_at) in &resolved_updates {
            tx.execute(
                "UPDATE todos SET done = ?1, completed_at = ?2, updated_at = ?3 WHERE id = ?4",
                params![value, completed_at, now, target],
            )
            .map_err(|e| StoreError::Storage(format!("save completion: {e}")))?;
        }
        tx.commit()
            .map_err(|e| StoreError::Storage(format!("save completion: {e}")))?;

        for (target, value, completed_at) in resolved_updates {
            if let Some(t) = self.todos.get_mut(&target) {
                t.done = value;
                t.completed_at = completed_at;
            }
            if let Some(meta) = self.todo_sync.get_mut(&target) {
                meta.updated_at = now;
            }
        }
        self.local_revision += 1;
        Ok(())
    }

    /// Sets per-item high priority highlighting without cascading to parents or sub-items.
    pub fn set_high_priority(&mut self, id: i64, high_priority: bool) -> Result<(), StoreError> {
        if !self.todos.contains_key(&id) {
            return Err(StoreError::TodoNotFound);
        }
        let now = self.next_timestamp_ms();
        self.conn()?
            .execute(
                "UPDATE todos SET high_priority = ?1, updated_at = ?2 WHERE id = ?3",
                params![high_priority, now, id],
            )
            .map_err(|e| StoreError::Storage(format!("save todo priority: {e}")))?;
        if let Some(item) = self.todos.get_mut(&id) {
            item.high_priority = high_priority;
        }
        if let Some(meta) = self.todo_sync.get_mut(&id) {
            meta.updated_at = now;
        }
        self.local_revision += 1;
        Ok(())
    }

    /// Deletes a todo. Deleting a sub-category also deletes the todos nested under it.
    /// Any deleted todo that was completed is preserved in `completed_items`.
    /// If deleting this todo leaves its category empty, that category is automatically moved
    /// to the end of the category ordering.
    fn completed_records<'a>(
        &self,
        todos: impl Iterator<Item = &'a Todo>,
        now: i64,
    ) -> Vec<SyncCompletedItem> {
        todos
            .filter(|todo| todo.done)
            .map(|todo| {
                let meta = self.todo_sync.get(&todo.id);
                let (category_name, category_icon) = self
                    .categories
                    .get(&todo.category_id)
                    .map(|category| (category.name.clone(), category.icon.clone()))
                    .unwrap_or_default();
                SyncCompletedItem {
                    sync_id: meta
                        .map_or_else(|| Uuid::new_v4().to_string(), |meta| meta.sync_id.clone()),
                    title: todo.title.clone(),
                    category_name,
                    category_icon,
                    completed_at: todo
                        .completed_at
                        .unwrap_or_else(|| meta.map_or(now, |meta| meta.updated_at)),
                    updated_at: now,
                }
            })
            .collect()
    }

    fn write_completed_records(
        tx: &rusqlite::Transaction<'_>,
        items: Vec<SyncCompletedItem>,
    ) -> Result<Vec<(CompletedItem, SyncMeta)>, StoreError> {
        let mut archived = Vec::with_capacity(items.len());
        for item in items {
            let id = tx.query_row(
                "INSERT INTO completed_items (title, category_name, category_icon, completed_at, sync_id, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)
                 ON CONFLICT(sync_id) DO UPDATE SET
                     title = excluded.title,
                     category_name = excluded.category_name,
                     category_icon = excluded.category_icon,
                     completed_at = excluded.completed_at,
                     updated_at = excluded.updated_at
                 RETURNING id",
                params![item.title, item.category_name, item.category_icon, item.completed_at, item.sync_id, item.updated_at],
                |row| row.get(0),
            )
            .map_err(|e| StoreError::Storage(format!("archive completed todo: {e}")))?;
            archived.push((
                CompletedItem {
                    id,
                    title: item.title,
                    category_name: item.category_name,
                    category_icon: item.category_icon,
                    completed_at: item.completed_at,
                    archived: true,
                },
                SyncMeta {
                    sync_id: item.sync_id,
                    updated_at: item.updated_at,
                },
            ));
        }
        Ok(archived)
    }

    fn cache_completed_records(&mut self, archived: Vec<(CompletedItem, SyncMeta)>) {
        for (item, meta) in archived {
            self.completed_item_sync.insert(item.id, meta);
            self.completed_items.insert(item.id, item);
        }
    }

    pub fn delete(&mut self, id: i64) -> Result<(), StoreError> {
        let Some((old_parent, old_category_id)) =
            self.todos.get(&id).map(|t| (t.parent_id, t.category_id))
        else {
            return Err(StoreError::TodoNotFound);
        };
        let parent_done_update = old_parent.and_then(|p| {
            let remaining: Vec<&Todo> = self
                .todos
                .values()
                .filter(|t| t.parent_id == Some(p) && t.id != id)
                .collect();
            if remaining.is_empty() {
                return None;
            }
            let all_done = remaining.iter().all(|t| t.done);
            self.todos
                .get(&p)
                .filter(|g| g.done != all_done)
                .map(|_| (p, all_done))
        });

        let now = self.next_timestamp_ms();
        let deleted_todos: Vec<Todo> = self
            .todos
            .values()
            .filter(|t| t.id == id || t.parent_id == Some(id))
            .cloned()
            .collect();
        let deleted_ids_and_sync: Vec<(i64, String)> = deleted_todos
            .iter()
            .filter_map(|t| self.todo_sync.get(&t.id).map(|m| (t.id, m.sync_id.clone())))
            .collect();
        let to_archive = self.completed_records(deleted_todos.iter(), now);

        let occupied: HashSet<_> = self
            .todos
            .values()
            .filter(|t| t.id != id && t.parent_id != Some(id))
            .map(|t| t.category_id)
            .collect();
        let reordered_categories = if occupied.contains(&old_category_id) {
            None
        } else {
            self.empty_categories_order(&occupied, &HashSet::from([old_category_id]))
        };

        let conn = self.conn_mut()?;
        let tx = conn
            .transaction()
            .map_err(|e| StoreError::Storage(format!("begin todo deletion: {e}")))?;

        let archived_records = Self::write_completed_records(&tx, to_archive)?;

        tx.execute("DELETE FROM todos WHERE parent_id = ?1", params![id])
            .map_err(|e| StoreError::Storage(format!("delete sub-category todos: {e}")))?;
        tx.execute("DELETE FROM todos WHERE id = ?1", params![id])
            .map_err(|e| StoreError::Storage(format!("delete todo: {e}")))?;
        for (_, t_sync) in &deleted_ids_and_sync {
            tx.execute(
                "INSERT INTO sync_tombstones (entity_type, sync_id, deleted_at)
                 VALUES ('todo', ?1, ?2)
                 ON CONFLICT(entity_type, sync_id) DO UPDATE SET deleted_at = MAX(deleted_at, excluded.deleted_at)",
                params![t_sync, now],
            )
            .map_err(|e| StoreError::Storage(format!("record todo tombstone: {e}")))?;
        }
        if let Some((parent, done)) = parent_done_update {
            let completed_at = if done { Some(now) } else { None };
            tx.execute(
                "UPDATE todos SET done = ?1, completed_at = ?2, updated_at = ?3 WHERE id = ?4",
                params![done, completed_at, now, parent],
            )
            .map_err(|e| StoreError::Storage(format!("save completion: {e}")))?;
        }
        Self::write_category_order(&tx, reordered_categories.as_deref(), now)?;
        tx.commit()
            .map_err(|e| StoreError::Storage(format!("save todo deletion: {e}")))?;

        self.todos
            .retain(|_, item| item.id != id && item.parent_id != Some(id));
        for (tid, t_sync) in deleted_ids_and_sync {
            self.todo_sync.remove(&tid);
            self.tombstones
                .entry(("todo".into(), t_sync))
                .and_modify(|d| *d = (*d).max(now))
                .or_insert(now);
        }
        self.cache_completed_records(archived_records);
        if let Some((parent, done)) = parent_done_update {
            if let Some(g) = self.todos.get_mut(&parent) {
                g.done = done;
                g.completed_at = if done { Some(now) } else { None };
            }
            if let Some(meta) = self.todo_sync.get_mut(&parent) {
                meta.updated_at = now;
            }
        }
        self.cache_category_order(reordered_categories, now);
        self.local_revision += 1;
        Ok(())
    }

    /// Deletes all completed todos across all categories, archiving them into `completed_items`
    /// with their completion dates, and moves any categories that become empty to the end.
    pub fn delete_completed(&mut self) -> Result<usize, StoreError> {
        let completed_todos: Vec<Todo> = self.todos.values().filter(|t| t.done).cloned().collect();
        if completed_todos.is_empty() {
            return Ok(0);
        }

        let now = self.next_timestamp_ms();
        let completed_ids: HashSet<i64> = completed_todos.iter().map(|t| t.id).collect();
        let unparent_children: Vec<i64> = self
            .todos
            .values()
            .filter(|t| !t.done && t.parent_id.is_some_and(|pid| completed_ids.contains(&pid)))
            .map(|t| t.id)
            .collect();

        let deleted_ids_and_sync: Vec<(i64, String)> = completed_todos
            .iter()
            .filter_map(|t| self.todo_sync.get(&t.id).map(|m| (t.id, m.sync_id.clone())))
            .collect();

        let to_archive = self.completed_records(completed_todos.iter(), now);

        let previously_occupied = self.todos.values().map(|t| t.category_id).collect();
        let occupied = self
            .todos
            .values()
            .filter(|t| !t.done)
            .map(|t| t.category_id)
            .collect();
        let reordered_categories = self.empty_categories_order(&occupied, &previously_occupied);

        let conn = self.conn_mut()?;
        let tx = conn
            .transaction()
            .map_err(|e| StoreError::Storage(format!("begin delete completed: {e}")))?;

        let archived_records = Self::write_completed_records(&tx, to_archive)?;

        for child_id in &unparent_children {
            tx.execute(
                "UPDATE todos SET parent_id = NULL, updated_at = ?1 WHERE id = ?2",
                params![now, child_id],
            )
            .map_err(|e| StoreError::Storage(format!("unparent active child: {e}")))?;
        }
        tx.execute(
            "DELETE FROM todos WHERE done = 1 AND parent_id IS NOT NULL",
            [],
        )
        .map_err(|e| StoreError::Storage(format!("delete completed subtodos: {e}")))?;
        tx.execute("DELETE FROM todos WHERE done = 1", [])
            .map_err(|e| StoreError::Storage(format!("delete completed todos: {e}")))?;

        for (_, t_sync) in &deleted_ids_and_sync {
            tx.execute(
                "INSERT INTO sync_tombstones (entity_type, sync_id, deleted_at)
                 VALUES ('todo', ?1, ?2)
                 ON CONFLICT(entity_type, sync_id) DO UPDATE SET deleted_at = MAX(deleted_at, excluded.deleted_at)",
                params![t_sync, now],
            )
            .map_err(|e| StoreError::Storage(format!("record todo tombstone: {e}")))?;
        }

        Self::write_category_order(&tx, reordered_categories.as_deref(), now)?;

        tx.commit()
            .map_err(|e| StoreError::Storage(format!("save delete completed: {e}")))?;

        let deleted_count = completed_ids.len();
        self.todos.retain(|id, _| !completed_ids.contains(id));
        for child_id in unparent_children {
            if let Some(t) = self.todos.get_mut(&child_id) {
                t.parent_id = None;
            }
            if let Some(meta) = self.todo_sync.get_mut(&child_id) {
                meta.updated_at = now;
            }
        }
        for (tid, t_sync) in deleted_ids_and_sync {
            self.todo_sync.remove(&tid);
            self.tombstones
                .entry(("todo".into(), t_sync))
                .and_modify(|d| *d = (*d).max(now))
                .or_insert(now);
        }
        self.cache_completed_records(archived_records);
        self.cache_category_order(reordered_categories, now);
        self.local_revision += 1;
        Ok(deleted_count)
    }

    /// Permanently removes an archived item from the completed items history.
    pub fn delete_completed_item(&mut self, id: i64) -> Result<(), StoreError> {
        if !self.completed_items.contains_key(&id) {
            return Err(StoreError::TodoNotFound);
        }
        let now = self.next_timestamp_ms();
        let sync_id = self.completed_item_sync.get(&id).map(|m| m.sync_id.clone());

        let conn = self.conn_mut()?;
        let tx = conn
            .transaction()
            .map_err(|e| StoreError::Storage(format!("begin completed item deletion: {e}")))?;
        tx.execute("DELETE FROM completed_items WHERE id = ?1", params![id])
            .map_err(|e| StoreError::Storage(format!("delete completed item: {e}")))?;
        if let Some(ref c_sync) = sync_id {
            tx.execute(
                "INSERT INTO sync_tombstones (entity_type, sync_id, deleted_at)
                 VALUES ('completed_item', ?1, ?2)
                 ON CONFLICT(entity_type, sync_id) DO UPDATE SET deleted_at = MAX(deleted_at, excluded.deleted_at)",
                params![c_sync, now],
            )
            .map_err(|e| StoreError::Storage(format!("record completed item tombstone: {e}")))?;
        }
        tx.commit()
            .map_err(|e| StoreError::Storage(format!("save completed item deletion: {e}")))?;

        self.completed_items.remove(&id);
        self.completed_item_sync.remove(&id);
        if let Some(c_sync) = sync_id {
            self.tombstones
                .entry(("completed_item".into(), c_sync))
                .and_modify(|d| *d = (*d).max(now))
                .or_insert(now);
        }
        self.local_revision += 1;
        Ok(())
    }

    pub fn completed_todo_count(&self) -> usize {
        self.todos.values().filter(|t| t.done).count()
    }

    /// Lists all completed items (both archived completed items and currently checked-off active todos),
    /// ordered newest completion timestamp first.
    pub fn list_completed_items(&self) -> Vec<CompletedItem> {
        let mut items: Vec<CompletedItem> = self.completed_items.values().cloned().collect();
        for t in self.todos.values().filter(|t| t.done) {
            let (category_name, category_icon) = self
                .categories
                .get(&t.category_id)
                .map(|c| (c.name.clone(), c.icon.clone()))
                .unwrap_or_default();
            let completed_at = t
                .completed_at
                .unwrap_or_else(|| self.todo_sync.get(&t.id).map(|m| m.updated_at).unwrap_or(0));
            items.push(CompletedItem {
                id: t.id,
                title: t.title.clone(),
                category_name,
                category_icon,
                completed_at,
                archived: false,
            });
        }
        items.sort_by(|a, b| {
            b.completed_at
                .cmp(&a.completed_at)
                .then_with(|| a.title.cmp(&b.title))
                .then_with(|| b.id.cmp(&a.id))
        });
        items
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    fn add_test_todo(db: &mut MemoryDb, title: &str) -> Result<i64, StoreError> {
        let mut groups = db.list_categories();
        if groups.is_empty() {
            db.add_category("Test")?;
            groups = db.list_categories();
        }
        db.add_in_category(title, groups[0].id)
    }

    #[test]
    fn test_categories_persist_and_delete_their_todos() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("todos.sqlite");
        let mut db = MemoryDb::open(&path).unwrap();
        for name in ["  Life  ", "Money", "Work"] {
            db.add_category(name).unwrap();
        }
        let groups = db.list_categories();
        assert_eq!(groups.len(), 3);
        assert_eq!(groups[0].name, "Life");
        for (i, group) in groups.iter().enumerate() {
            if i > 0 {
                assert!(group.id > groups[i - 1].id);
            }
            db.add_in_category(&format!("{} task", group.name), group.id)
                .unwrap();
        }
        let items = db.list();
        db.set_done(items[1].id, true).unwrap();

        let mut reopened = MemoryDb::open(&path).unwrap();
        assert_eq!(reopened.list_categories(), groups);
        assert_eq!(reopened.list(), db.list());
        reopened.close().unwrap();

        db.delete_category(groups[0].id).unwrap();
        assert_eq!(db.list_categories().len(), 2);
        let items = db.list();
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].title, "Money task");
        assert!(items[0].done);
        assert_eq!(items[0].category_id, groups[1].id);
        assert_eq!(items[1].category_id, groups[2].id);

        let mut reopened = MemoryDb::open(&path).unwrap();
        assert_eq!(reopened.list_categories(), db.list_categories());
        assert_eq!(reopened.list(), items);
        reopened.close().unwrap();
        db.close().unwrap();
    }

    #[test]
    fn test_invalid_category_operations() {
        let mut db = MemoryDb::open_in_memory().unwrap();
        db.add_category("Work").unwrap();
        for name in ["", " \t\n ", " work "] {
            assert!(db.add_category(name).is_err());
        }
        for id in [0, 42] {
            assert!(matches!(
                db.delete_category(id),
                Err(StoreError::CategoryNotFound)
            ));
        }
        assert!(matches!(
            db.add_in_category("Task", 42),
            Err(StoreError::CategoryNotFound)
        ));
        assert!(matches!(
            db.add_in_category("Task", 0),
            Err(StoreError::CategoryNotFound)
        ));
        assert_eq!(db.list_categories().len(), 1);
        assert!(db.list().is_empty());
    }

    #[test]
    fn test_category_icons_persist_and_preserve_cache_on_failure() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("todos.sqlite");
        let mut db = MemoryDb::open(&path).unwrap();
        db.add_category_with_icon("Life", "🏠").unwrap();
        let id = db.list_categories()[0].id;

        let check_persisted = |db: &MemoryDb, icon: &str| {
            let mut reopened = MemoryDb::open(&path).unwrap();
            assert_eq!(reopened.category(id).unwrap().icon, icon);
            assert_eq!(db.category(id).unwrap().icon, icon);
            reopened.close().unwrap();
        };

        check_persisted(&db, "🏠");
        db.set_category_icon(id, "⭐").unwrap();
        check_persisted(&db, "⭐");

        assert!(matches!(
            db.set_category_icon(42, "⭐"),
            Err(StoreError::CategoryNotFound)
        ));
        assert!(db.set_category_icon(id, "not an emoji").is_err());
        assert!(db.add_category_with_icon("Invalid", "not an emoji").is_err());

        db.exec_sql_for_test(
            "CREATE TRIGGER prevent_icon_update BEFORE UPDATE OF icon ON categories
             BEGIN SELECT RAISE(ABORT, 'update blocked'); END;",
        )
        .unwrap();
        assert!(db.set_category_icon(id, "💼").is_err());
        check_persisted(&db, "⭐");

        db.exec_sql_for_test("DROP TRIGGER prevent_icon_update;")
            .unwrap();
        db.set_category_icon(id, "").unwrap();
        check_persisted(&db, "");
        db.close().unwrap();
    }

    #[test]
    fn test_order_moves_and_themes_persist() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("todos.sqlite");
        let mut db = MemoryDb::open(&path).unwrap();
        for name in ["Life", "Work", "Home"] {
            db.add_category(name).unwrap();
        }
        let groups = db.list_categories();
        for title in ["A", "B", "C"] {
            db.add_in_category(title, groups[0].id).unwrap();
        }
        db.add_in_category("D", groups[1].id).unwrap();
        db.add_in_category("H", groups[2].id).unwrap();
        let items = db.list();
        db.set_done(items[1].id, true).unwrap();
        db.move_category(groups[2].id, 0).unwrap();
        db.move_todo(items[2].id, groups[0].id, 0).unwrap();
        db.move_todo(items[1].id, groups[1].id, 0).unwrap();
        db.set_app_theme("Ocean").unwrap();
        db.set_category_color(groups[1].id, "Rose").unwrap();

        let got = db.list_categories();
        assert_eq!(got[0].name, "Home");
        assert_eq!(got[1].name, "Life");
        assert_eq!(got[2].name, "Work");

        let life = db.list_category_todos(groups[0].id);
        let work = db.list_category_todos(groups[1].id);
        assert_eq!(life.len(), 2);
        assert_eq!(life[0].title, "C");
        assert_eq!(life[1].title, "A");
        assert_eq!(work.len(), 2);
        assert_eq!(work[0].title, "B");
        assert!(work[0].done);
        assert_eq!(work[1].title, "D");

        let mut reopened = MemoryDb::open(&path).unwrap();
        assert_eq!(db.list_categories(), reopened.list_categories());
        assert_eq!(life, reopened.list_category_todos(groups[0].id));
        assert_eq!(work, reopened.list_category_todos(groups[1].id));
        assert_eq!(reopened.app_theme(), "Ocean");
        assert_eq!(reopened.category(groups[1].id).unwrap().color, "Rose");

        reopened.add_in_category("E", groups[1].id).unwrap();
        let work_after = reopened.list_category_todos(groups[1].id);
        assert_eq!(work_after.last().unwrap().title, "E");
        reopened.close().unwrap();
        db.close().unwrap();
    }

    #[test]
    fn test_order_and_theme_failures_preserve_state() {
        let mut db = MemoryDb::open_in_memory().unwrap();
        for name in ["Life", "Work"] {
            db.add_category(name).unwrap();
        }
        let groups = db.list_categories();
        for title in ["A", "B"] {
            db.add_in_category(title, groups[0].id).unwrap();
        }
        let items = db.list();

        assert!(matches!(
            db.move_todo(items[0].id, 42, 0),
            Err(StoreError::CategoryNotFound)
        ));
        assert!(db.move_todo(items[0].id, groups[1].id, 2).is_err());
        assert!(db.move_category(groups[0].id, -1).is_err());
        assert!(db.set_app_theme("unknown").is_err());
        assert!(db.set_category_color(groups[0].id, "unknown").is_err());

        db.exec_sql_for_test(
            "CREATE TRIGGER prevent_reorder BEFORE UPDATE OF position ON todos
             WHEN OLD.id = 1 BEGIN SELECT RAISE(ABORT, 'reorder blocked'); END;
             CREATE TRIGGER prevent_category_reorder BEFORE UPDATE OF position ON categories
             WHEN OLD.id = 1 BEGIN SELECT RAISE(ABORT, 'reorder blocked'); END;",
        )
        .unwrap();

        assert!(db.move_todo(items[1].id, groups[0].id, 0).is_err());
        assert!(db.move_category(groups[1].id, 0).is_err());
        assert_eq!(db.list(), items);
        assert_eq!(db.list_categories(), groups);
        assert_eq!(db.app_theme(), DEFAULT_THEME);

        let position: i64 = db
            .conn()
            .unwrap()
            .query_row(
                "SELECT position FROM todos WHERE id = ?1",
                params![items[1].id],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(position, items[1].position);
    }

    #[test]
    fn test_existing_categories_migrate_without_losing_data() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("todos.sqlite");
        let legacy = Connection::open(&path).unwrap();
        legacy
            .execute_batch(
                "PRAGMA foreign_keys = ON;
                 CREATE TABLE categories (id INTEGER PRIMARY KEY AUTOINCREMENT, name TEXT NOT NULL COLLATE NOCASE UNIQUE);
                 CREATE TABLE todos (id INTEGER PRIMARY KEY AUTOINCREMENT, title TEXT NOT NULL,
                     done INTEGER NOT NULL DEFAULT 0, category_id INTEGER REFERENCES categories(id));
                 INSERT INTO categories (id, name) VALUES (1, 'Work');
                 INSERT INTO todos (title, done, category_id) VALUES ('Keep', 1, 1);",
            )
            .unwrap();
        legacy.close().unwrap();

        let mut db = MemoryDb::open(&path).unwrap();
        assert_eq!(
            db.category(1).unwrap(),
            Category {
                id: 1,
                name: "Work".into(),
                icon: String::new(),
                color: String::new(),
                position: 1,
                width: None,
                height: None,
            }
        );
        let todos = db.list();
        assert!(todos[0].completed_at.is_some());
        assert_eq!(
            todos,
            vec![Todo {
                id: 1,
                title: "Keep".into(),
                done: true,
                category_id: 1,
                position: 1,
                parent_id: None,
                high_priority: false,
                completed_at: todos[0].completed_at,
            }]
        );
        db.set_category_icon(1, "💼").unwrap();
        db.close().unwrap();
    }

    #[test]
    fn test_category_deletion_rolls_back_on_failure() {
        let mut db = MemoryDb::open_in_memory().unwrap();
        db.add_category("Work").unwrap();
        let id = db.list_categories()[0].id;
        db.add_in_category("Keep", id).unwrap();
        let expected_todos = db.list();
        let expected_categories = db.list_categories();

        db.exec_sql_for_test(
            "CREATE TRIGGER prevent_category_delete BEFORE DELETE ON categories
             BEGIN SELECT RAISE(ABORT, 'deletion blocked'); END;",
        )
        .unwrap();
        assert!(db.delete_category(id).is_err());
        assert_eq!(db.list(), expected_todos);
        assert_eq!(db.list_categories(), expected_categories);

        let saved_category: i64 = db
            .conn()
            .unwrap()
            .query_row(
                "SELECT category_id FROM todos WHERE id = ?1",
                params![expected_todos[0].id],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(saved_category, id);

        db.close().unwrap();
        assert!(db.add_category("Unsaved").is_err());
        assert!(db.add_in_category("Unsaved", id).is_err());
        assert_eq!(db.list(), expected_todos);
        assert_eq!(db.list_categories(), expected_categories);
    }

    #[test]
    fn test_existing_todos_migrate_to_recovery_category() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("todos.sqlite");
        let legacy = Connection::open(&path).unwrap();
        legacy
            .execute_batch(
                "CREATE TABLE todos (
                     id INTEGER PRIMARY KEY AUTOINCREMENT,
                     title TEXT NOT NULL,
                     done INTEGER NOT NULL DEFAULT 0 CHECK (done IN (0, 1))
                 );
                 INSERT INTO todos (title, done) VALUES ('Keep', 0), ('Complete', 1);",
            )
            .unwrap();
        legacy.close().unwrap();

        let mut db = MemoryDb::open(&path).unwrap();
        let groups = db.list_categories();
        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0].name, "Recovered todos");
        let todos = db.list();
        assert!(todos[1].completed_at.is_some());
        let expected = vec![
            Todo {
                id: 1,
                title: "Keep".into(),
                done: false,
                category_id: groups[0].id,
                position: 1,
                parent_id: None,
                high_priority: false,
                completed_at: None,
            },
            Todo {
                id: 2,
                title: "Complete".into(),
                done: true,
                category_id: groups[0].id,
                position: 2,
                parent_id: None,
                high_priority: false,
                completed_at: todos[1].completed_at,
            },
        ];
        assert_eq!(todos, expected);

        db.add_category("Work").unwrap();
        let work_id = db.list_categories()[1].id;
        db.add_in_category("New", work_id).unwrap();

        let mut reopened = MemoryDb::open(&path).unwrap();
        assert_eq!(reopened.list(), db.list());
        reopened.close().unwrap();
        db.close().unwrap();
    }

    #[test]
    fn test_recovery_avoids_existing_category_names() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("todos.sqlite");
        let mut db = MemoryDb::open(&path).unwrap();
        db.add_category("Recovered todos").unwrap();
        db.exec_sql_for_test("INSERT INTO todos (title) VALUES ('Legacy');")
            .unwrap();
        db.close().unwrap();

        let mut db = MemoryDb::open(&path).unwrap();
        let groups = db.list_categories();
        assert_eq!(groups.len(), 2);
        // Empty "Recovered todos" is automatically moved to the end on opening
        assert_eq!(groups[0].name, "Recovered todos 2");
        assert_eq!(groups[1].name, "Recovered todos");
        assert_eq!(db.list()[0].category_id, groups[0].id);
        db.close().unwrap();
    }

    #[test]
    fn test_recovery_rolls_back_on_failure() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("todos.sqlite");
        let mut db = MemoryDb::open(&path).unwrap();
        db.exec_sql_for_test(
            "INSERT INTO todos (title) VALUES ('Legacy');
             CREATE TRIGGER prevent_recovery BEFORE UPDATE OF category_id ON todos
             BEGIN SELECT RAISE(ABORT, 'recovery blocked'); END;",
        )
        .unwrap();
        db.close().unwrap();

        assert!(MemoryDb::open(&path).is_err());

        let disk = Connection::open(&path).unwrap();
        let categories: i64 = disk
            .query_row("SELECT COUNT(*) FROM categories", [], |row| row.get(0))
            .unwrap();
        let unassigned: i64 = disk
            .query_row(
                "SELECT COUNT(*) FROM todos WHERE category_id IS NULL",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(categories, 0);
        assert_eq!(unassigned, 1);
        disk.close().unwrap();
    }

    #[test]
    fn test_edit_todo_persists_and_preserves_state_on_failure() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("todos.sqlite");
        let mut db = MemoryDb::open(&path).unwrap();
        add_test_todo(&mut db, "Original").unwrap();
        let id = db.list()[0].id;
        db.set_done(id, true).unwrap();
        db.set_title(id, "  Edited  ").unwrap();

        let expected = db.list();
        assert_eq!(expected[0].title, "Edited");
        assert!(expected[0].done);

        let mut reopened = MemoryDb::open(&path).unwrap();
        assert_eq!(reopened.list(), expected);

        assert!(db.set_title(id, " \t ").is_err());
        assert!(matches!(
            db.set_title(42, "Missing"),
            Err(StoreError::TodoNotFound)
        ));

        db.exec_sql_for_test(
            "CREATE TRIGGER prevent_title_update BEFORE UPDATE OF title ON todos
             BEGIN SELECT RAISE(ABORT, 'update blocked'); END;",
        )
        .unwrap();
        assert!(db.set_title(id, "Unsaved").is_err());

        let saved_title: String = reopened
            .conn()
            .unwrap()
            .query_row("SELECT title FROM todos WHERE id = ?1", params![id], |row| {
                row.get(0)
            })
            .unwrap();
        assert_eq!(db.list(), expected);
        assert_eq!(saved_title, expected[0].title);
        reopened.close().unwrap();
        db.close().unwrap();
    }

    #[test]
    fn test_todo_lifecycle() {
        let mut db = MemoryDb::open_in_memory().unwrap();
        add_test_todo(&mut db, "  Buy milk  ").unwrap();
        add_test_todo(&mut db, "Read a book").unwrap();
        let items = db.list();
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].title, "Buy milk");
        assert!(!items[0].done);
        assert!(items[0].id < items[1].id);

        let id = items[0].id;
        db.set_done(id, true).unwrap();
        assert!(db.list()[0].done);
        db.set_done(id, false).unwrap();
        assert!(!db.list()[0].done);

        db.delete(id).unwrap();
        let remaining = db.list();
        assert_eq!(remaining.len(), 1);
        assert_eq!(remaining[0].title, "Read a book");

        add_test_todo(&mut db, "Third todo").unwrap();
        assert!(db.list()[1].id > items[1].id);
        assert!(MemoryDb::open_in_memory().unwrap().list().is_empty());
    }

    #[test]
    fn test_invalid_operations() {
        let mut db = MemoryDb::open_in_memory().unwrap();
        for title in ["", " \t\n "] {
            assert!(add_test_todo(&mut db, title).is_err());
        }
        assert!(db.list().is_empty());
        assert!(matches!(db.set_done(42, true), Err(StoreError::TodoNotFound)));
        assert!(matches!(db.delete(42), Err(StoreError::TodoNotFound)));
    }

    #[test]
    fn test_list_returns_copies() {
        let mut db = MemoryDb::open_in_memory().unwrap();
        add_test_todo(&mut db, "Original").unwrap();
        let mut items = db.list();
        items[0].title = "Changed".into();
        assert_eq!(db.list()[0].title, "Original");
    }

    #[test]
    fn test_persistence() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("todos.sqlite");
        let mut db = MemoryDb::open(&path).unwrap();
        for title in ["Keep", "Complete", "Delete"] {
            add_test_todo(&mut db, title).unwrap();
        }
        let items = db.list();
        db.set_done(items[1].id, true).unwrap();
        db.delete(items[2].id).unwrap();
        let expected = db.list();

        let mut reopened = MemoryDb::open(&path).unwrap();
        assert_eq!(reopened.list(), expected);
        reopened.close().unwrap();
        db.close().unwrap();

        let mut reopened = MemoryDb::open(&path).unwrap();
        assert_eq!(reopened.list(), expected);
        add_test_todo(&mut reopened, "New").unwrap();
        assert!(reopened.list()[2].id > items[2].id);
        reopened.close().unwrap();
    }

    #[test]
    fn test_failed_writes_preserve_memory() {
        let mut db = MemoryDb::open_in_memory().unwrap();
        add_test_todo(&mut db, "Keep").unwrap();
        let expected = db.list();
        db.close().unwrap();

        assert!(add_test_todo(&mut db, "Unsaved").is_err());
        assert_eq!(db.list(), expected);

        assert!(db.set_done(expected[0].id, true).is_err());
        assert_eq!(db.list(), expected);

        assert!(db.delete(expected[0].id).is_err());
        assert_eq!(db.list(), expected);
    }

    #[test]
    fn test_invalid_database_fails_to_open() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("todos.sqlite");
        fs::write(&path, b"not a SQLite database").unwrap();
        assert!(MemoryDb::open(&path).is_err());
    }

    fn titles(items: &[Todo]) -> Vec<&str> {
        items.iter().map(|t| t.title.as_str()).collect()
    }

    #[test]
    fn test_subitems_nest_persist_and_move() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("todos.sqlite");
        let mut db = MemoryDb::open(&path).unwrap();
        let life = db.add_category("Life").unwrap();
        let work = db.add_category("Work").unwrap();
        let call = db.add_in_category("Call mom", life).unwrap();
        let buy = db.add_in_category("  To buy ", life).unwrap();
        let milk = db.add_in_category("Milk", life).unwrap();
        let eggs = db.add_in_category("Eggs", life).unwrap();
        let walk = db.add_in_category("Walk", life).unwrap();

        db.move_todo_to(milk, life, Some(buy), 0).unwrap();
        db.move_todo_to(eggs, life, Some(buy), 1).unwrap();

        assert_eq!(titles(&db.list_category_todos(life)), ["Call mom", "To buy", "Walk"]);
        assert!(db.has_children(buy));
        assert!(!db.has_children(call));
        assert_eq!(titles(&db.list_subtodos(buy)), ["Milk", "Eggs"]);
        assert_eq!(db.todo(milk).unwrap().parent_id, Some(buy));

        // Max depth = 1 validations
        assert!(db.move_todo_to(buy, life, Some(buy), 0).is_err());
        assert!(db.move_todo_to(walk, life, Some(milk), 0).is_err());
        assert!(db.move_todo_to(buy, life, Some(call), 0).is_err());
        assert!(db.move_todo_to(walk, work, Some(buy), 0).is_err());
        assert!(db.move_todo_to(walk, life, Some(buy), 5).is_err());
        assert!(db.move_todo_to(walk, life, Some(999), 0).is_err());

        // A former parent can be nested once its children are moved out
        let temp_parent = db.add_in_category("Temp parent", life).unwrap();
        let temp_child = db.add_in_category("Temp child", life).unwrap();
        db.move_todo_to(temp_child, life, Some(temp_parent), 0).unwrap();
        assert!(db.move_todo_to(temp_parent, life, Some(call), 0).is_err());
        db.move_todo(temp_child, life, 0).unwrap();
        db.move_todo_to(temp_parent, life, Some(call), 0).unwrap();
        assert_eq!(titles(&db.list_subtodos(call)), ["Temp parent"]);
        db.delete(call).unwrap();
        db.delete(temp_child).unwrap();

        // Move a top-level todo into the parent, then reorder within it
        db.move_todo_to(walk, life, Some(buy), 1).unwrap();
        assert_eq!(titles(&db.list_subtodos(buy)), ["Milk", "Walk", "Eggs"]);
        assert_eq!(titles(&db.list_category_todos(life)), ["To buy"]);
        // ...and back out to the top level
        db.move_todo(eggs, life, 0).unwrap();
        assert_eq!(titles(&db.list_category_todos(life)), ["Eggs", "To buy"]);
        assert_eq!(db.todo(eggs).unwrap().parent_id, None);

        // Moving a parent to another category carries its sub-items
        db.move_todo(buy, work, 0).unwrap();
        assert_eq!(titles(&db.list_category_todos(work)), ["To buy"]);
        assert_eq!(titles(&db.list_subtodos(buy)), ["Milk", "Walk"]);
        assert!(db
            .list()
            .iter()
            .filter(|t| t.parent_id == Some(buy))
            .all(|t| t.category_id == work));

        let mut reopened = MemoryDb::open(&path).unwrap();
        assert_eq!(reopened.list(), db.list());
        reopened.close().unwrap();
        db.close().unwrap();

        // Legacy SQLite database with an existing `is_group` column opens and inserts cleanly
        let legacy_path = dir.path().join("legacy_is_group.sqlite");
        let legacy = Connection::open(&legacy_path).unwrap();
        legacy
            .execute_batch(
                "CREATE TABLE categories (id INTEGER PRIMARY KEY AUTOINCREMENT, name TEXT NOT NULL COLLATE NOCASE UNIQUE, icon TEXT NOT NULL DEFAULT '', position INTEGER NOT NULL DEFAULT 0, color TEXT NOT NULL DEFAULT '');
                 CREATE TABLE todos (id INTEGER PRIMARY KEY AUTOINCREMENT, title TEXT NOT NULL, done INTEGER NOT NULL DEFAULT 0 CHECK (done IN (0, 1)), category_id INTEGER REFERENCES categories(id), position INTEGER NOT NULL DEFAULT 0, parent_id INTEGER REFERENCES todos(id), is_group INTEGER NOT NULL DEFAULT 0 CHECK (is_group IN (0, 1)));
                 CREATE TABLE settings (key TEXT PRIMARY KEY, value TEXT NOT NULL);
                 INSERT INTO categories (id, name, position) VALUES (1, 'Life', 0);
                 INSERT INTO todos (id, title, done, category_id, position, parent_id, is_group) VALUES (1, 'Group', 0, 1, 0, NULL, 1), (2, 'Child', 0, 1, 0, 1, 0);",
            )
            .unwrap();
        legacy.close().unwrap();

        let mut legacy_db = MemoryDb::open(&legacy_path).unwrap();
        assert_eq!(titles(&legacy_db.list_category_todos(1)), ["Group"]);
        assert_eq!(titles(&legacy_db.list_subtodos(1)), ["Child"]);
        let added = legacy_db.add_in_category("Added", 1).unwrap();
        assert_eq!(legacy_db.todo(added).unwrap().title, "Added");
        legacy_db.close().unwrap();
    }

    #[test]
    fn test_subitem_completion_and_deletion_cascade() {
        let mut db = MemoryDb::open_in_memory().unwrap();
        let life = db.add_category("Life").unwrap();
        let buy = db.add_in_category("To buy", life).unwrap();
        let milk = db.add_in_category("Milk", life).unwrap();
        let eggs = db.add_in_category("Eggs", life).unwrap();
        db.move_todo_to(milk, life, Some(buy), 0).unwrap();
        db.move_todo_to(eggs, life, Some(buy), 1).unwrap();
        let keep = db.add_in_category("Keep", life).unwrap();

        db.set_done(buy, true).unwrap();
        assert!(db.todo(milk).unwrap().done && db.todo(eggs).unwrap().done);
        db.set_done(milk, false).unwrap();
        assert!(!db.todo(buy).unwrap().done);
        db.set_done(milk, true).unwrap();
        assert!(db.todo(buy).unwrap().done);
        db.set_done(buy, false).unwrap();
        assert!(!db.todo(milk).unwrap().done && !db.todo(eggs).unwrap().done);

        // Failed writes leave the cache untouched
        db.exec_sql_for_test(
            "CREATE TRIGGER block_done BEFORE UPDATE OF done ON todos WHEN NEW.id = 3
             BEGIN SELECT RAISE(ABORT, 'blocked'); END;",
        )
        .unwrap();
        let before = db.list();
        assert!(db.set_done(buy, true).is_err());
        assert_eq!(db.list(), before);
        db.exec_sql_for_test("DROP TRIGGER block_done").unwrap();

        db.delete(buy).unwrap();
        assert_eq!(titles(&db.list()), ["Keep"]);
        assert_eq!(db.list()[0].id, keep);
        let rows: i64 = db
            .conn()
            .unwrap()
            .query_row("SELECT COUNT(*) FROM todos", [], |row| row.get(0))
            .unwrap();
        assert_eq!(rows, 1);

        let buy = db.add_in_category("To buy", life).unwrap();
        let bread = db.add_in_category("Bread", life).unwrap();
        db.move_todo_to(bread, life, Some(buy), 0).unwrap();

        // Moving or deleting sub-items keeps parent done state synchronized
        db.set_done(buy, true).unwrap();
        assert!(db.todo(buy).unwrap().done);
        let butter = db.add_in_category("Butter", life).unwrap();
        db.move_todo_to(butter, life, Some(buy), 1).unwrap();
        assert!(!db.todo(buy).unwrap().done);
        // Deleting the only unchecked child checks the parent again
        db.delete(butter).unwrap();
        assert!(db.todo(buy).unwrap().done);
        // Moving an unchecked top-level todo into a checked parent unchecks it
        let errand = db.add_in_category("Errand", life).unwrap();
        db.move_todo_to(errand, life, Some(buy), 1).unwrap();
        assert!(!db.todo(buy).unwrap().done);
        // Moving that only unchecked todo out re-checks the parent
        db.move_todo(errand, life, 0).unwrap();
        assert!(db.todo(buy).unwrap().done);
        // Deleting the last remaining child leaves the parent's done state unchanged
        let bread = db.list_subtodos(buy)[0].id;
        db.delete(bread).unwrap();
        assert!(db.todo(buy).unwrap().done);
        // Empty title validation
        assert!(matches!(
            db.set_title(buy, "   "),
            Err(StoreError::Validation(msg)) if msg == "enter a todo first"
        ));

        db.delete_category(life).unwrap();
        assert!(db.list().is_empty());
    }

    #[test]
    fn test_category_height_persists_and_preserves_cache_on_failure() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("todos.sqlite");
        let mut db = MemoryDb::open(&path).unwrap();
        let id = db.add_category("Life").unwrap();
        assert_eq!(db.category(id).unwrap().height, None);

        let check_persisted = |db: &MemoryDb, expected: Option<i64>| {
            let mut reopened = MemoryDb::open(&path).unwrap();
            assert_eq!(db.category(id).unwrap().height, expected);
            assert_eq!(reopened.category(id).unwrap().height, expected);
            reopened.close().unwrap();
        };

        db.set_category_height(id, Some(450)).unwrap();
        check_persisted(&db, Some(450));

        assert!(matches!(
            db.set_category_height(42, Some(450)),
            Err(StoreError::CategoryNotFound)
        ));
        assert!(matches!(
            db.set_category_height(id, Some(100)),
            Err(StoreError::Validation(_))
        ));
        assert!(matches!(
            db.set_category_height(id, Some(2500)),
            Err(StoreError::Validation(_))
        ));

        db.exec_sql_for_test(
            "CREATE TRIGGER prevent_height_update BEFORE UPDATE OF height ON categories
             BEGIN SELECT RAISE(ABORT, 'update blocked'); END;",
        )
        .unwrap();
        assert!(db.set_category_height(id, Some(520)).is_err());
        check_persisted(&db, Some(450));

        db.exec_sql_for_test("DROP TRIGGER prevent_height_update;")
            .unwrap();
        db.set_category_height(id, None).unwrap();
        check_persisted(&db, None);
        db.close().unwrap();
    }

    #[test]
    fn test_category_width_and_size_persist_and_preserve_cache_on_failure() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("todos.sqlite");
        let mut db = MemoryDb::open(&path).unwrap();
        let id = db.add_category("Life").unwrap();
        assert_eq!(db.category(id).unwrap().width, None);
        assert_eq!(db.category(id).unwrap().height, None);

        let check_persisted = |db: &MemoryDb, expected_w: Option<i64>, expected_h: Option<i64>| {
            let mut reopened = MemoryDb::open(&path).unwrap();
            assert_eq!(db.category(id).unwrap().width, expected_w);
            assert_eq!(db.category(id).unwrap().height, expected_h);
            assert_eq!(reopened.category(id).unwrap().width, expected_w);
            assert_eq!(reopened.category(id).unwrap().height, expected_h);
            reopened.close().unwrap();
        };

        db.set_category_width(id, Some(480)).unwrap();
        check_persisted(&db, Some(480), None);

        assert!(matches!(
            db.set_category_width(42, Some(480)),
            Err(StoreError::CategoryNotFound)
        ));
        assert!(matches!(
            db.set_category_width(id, Some(100)),
            Err(StoreError::Validation(_))
        ));
        assert!(matches!(
            db.set_category_width(id, Some(2500)),
            Err(StoreError::Validation(_))
        ));

        db.exec_sql_for_test(
            "CREATE TRIGGER prevent_width_update BEFORE UPDATE OF width ON categories
             BEGIN SELECT RAISE(ABORT, 'width blocked'); END;",
        )
        .unwrap();
        assert!(db.set_category_width(id, Some(520)).is_err());
        check_persisted(&db, Some(480), None);
        assert!(db.set_category_size(id, Some(540), Some(380)).is_err());
        check_persisted(&db, Some(480), None);

        db.exec_sql_for_test("DROP TRIGGER prevent_width_update;")
            .unwrap();
        db.set_category_size(id, Some(540), Some(380)).unwrap();
        check_persisted(&db, Some(540), Some(380));

        assert!(matches!(
            db.set_category_size(42, Some(500), Some(300)),
            Err(StoreError::CategoryNotFound)
        ));
        assert!(matches!(
            db.set_category_size(id, Some(100), Some(300)),
            Err(StoreError::Validation(_))
        ));
        assert!(matches!(
            db.set_category_size(id, Some(500), Some(100)),
            Err(StoreError::Validation(_))
        ));

        db.set_category_width(id, None).unwrap();
        check_persisted(&db, None, Some(380));
        db.set_category_size(id, Some(500), Some(420)).unwrap();
        check_persisted(&db, Some(500), Some(420));
        db.set_category_size(id, None, None).unwrap();
        check_persisted(&db, None, None);
        db.close().unwrap();
    }

    #[test]
    fn test_todo_priority_persists_and_preserves_cache_on_failure() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("todos.sqlite");

        // Legacy database without high_priority column migrates cleanly with default false
        let legacy = Connection::open(&path).unwrap();
        legacy
            .execute_batch(
                "PRAGMA foreign_keys = ON;
                 CREATE TABLE categories (id INTEGER PRIMARY KEY AUTOINCREMENT, name TEXT NOT NULL COLLATE NOCASE UNIQUE, icon TEXT NOT NULL DEFAULT '');
                 CREATE TABLE todos (id INTEGER PRIMARY KEY AUTOINCREMENT, title TEXT NOT NULL, done INTEGER NOT NULL DEFAULT 0 CHECK (done IN (0, 1)), category_id INTEGER REFERENCES categories(id));
                 INSERT INTO categories (id, name) VALUES (1, 'Life');
                 INSERT INTO todos (id, title, done, category_id) VALUES (1, 'Legacy task', 0, 1);",
            )
            .unwrap();
        legacy.close().unwrap();

        let mut db = MemoryDb::open(&path).unwrap();
        let life = db.list_categories()[0].id;
        let legacy_id = 1;
        assert!(!db.todo(legacy_id).unwrap().high_priority);

        let work = db.add_category("Work").unwrap();
        let parent_id = db.add_in_category("Parent", life).unwrap();
        let child_id = db.add_in_category("Child", life).unwrap();
        assert!(!db.todo(parent_id).unwrap().high_priority);
        assert!(!db.todo(child_id).unwrap().high_priority);

        db.move_todo_to(child_id, life, Some(parent_id), 0).unwrap();

        // Toggling parent or child priority is strictly per-item
        db.set_high_priority(parent_id, true).unwrap();
        assert!(db.todo(parent_id).unwrap().high_priority);
        assert!(!db.todo(child_id).unwrap().high_priority);

        db.set_high_priority(child_id, true).unwrap();
        assert!(db.todo(parent_id).unwrap().high_priority);
        assert!(db.todo(child_id).unwrap().high_priority);

        db.set_high_priority(parent_id, false).unwrap();
        assert!(!db.todo(parent_id).unwrap().high_priority);
        assert!(db.todo(child_id).unwrap().high_priority);

        // Reopen from disk confirms persistence
        let mut reopened = MemoryDb::open(&path).unwrap();
        assert!(!reopened.todo(parent_id).unwrap().high_priority);
        assert!(reopened.todo(child_id).unwrap().high_priority);
        reopened.close().unwrap();

        // Moving, nesting, editing, and completing preserve high_priority
        db.set_title(child_id, "Child edited").unwrap();
        db.set_done(child_id, true).unwrap();
        db.move_todo(child_id, work, 0).unwrap();
        assert!(db.todo(child_id).unwrap().high_priority);
        db.move_todo_to(child_id, life, Some(parent_id), 0).unwrap();
        assert!(db.todo(child_id).unwrap().high_priority);

        // Missing todo ID returns TodoNotFound
        assert!(matches!(
            db.set_high_priority(999, true),
            Err(StoreError::TodoNotFound)
        ));

        // SQLite trigger failure leaves both memory cache and disk unchanged
        db.exec_sql_for_test(
            "CREATE TRIGGER prevent_priority_update BEFORE UPDATE OF high_priority ON todos
             BEGIN SELECT RAISE(ABORT, 'priority update blocked'); END;",
        )
        .unwrap();
        assert!(db.set_high_priority(child_id, false).is_err());
        assert!(db.todo(child_id).unwrap().high_priority);

        let mut reopened = MemoryDb::open(&path).unwrap();
        assert!(reopened.todo(child_id).unwrap().high_priority);
        reopened.close().unwrap();

        db.exec_sql_for_test("DROP TRIGGER prevent_priority_update;")
            .unwrap();
        db.set_high_priority(child_id, false).unwrap();
        assert!(!db.todo(child_id).unwrap().high_priority);

        let mut reopened = MemoryDb::open(&path).unwrap();
        assert!(!reopened.todo(child_id).unwrap().high_priority);
        reopened.close().unwrap();
        db.close().unwrap();
    }

    #[test]
    fn test_sync_metadata_migration_tombstones_and_snapshot_apply() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("legacy_sync.sqlite");
        let legacy = Connection::open(&path).unwrap();
        legacy
            .execute_batch(
                "PRAGMA foreign_keys = ON;
                 CREATE TABLE categories (id INTEGER PRIMARY KEY AUTOINCREMENT, name TEXT NOT NULL COLLATE NOCASE UNIQUE, icon TEXT NOT NULL DEFAULT '');
                 CREATE TABLE todos (id INTEGER PRIMARY KEY AUTOINCREMENT, title TEXT NOT NULL, done INTEGER NOT NULL DEFAULT 0 CHECK (done IN (0, 1)), category_id INTEGER REFERENCES categories(id));
                 INSERT INTO categories (id, name) VALUES (1, 'Life');
                 INSERT INTO todos (id, title, done, category_id) VALUES (1, 'Milk', 0, 1);",
            )
            .unwrap();
        legacy.close().unwrap();

        let mut db = MemoryDb::open(&path).unwrap();
        let life_sync_id = db.category_sync_id(1).unwrap().to_string();
        let milk_sync_id = db.todo_sync_id(1).unwrap().to_string();
        assert!(!life_sync_id.is_empty());
        assert!(!milk_sync_id.is_empty());
        let rev_before = db.local_revision();

        // Sync config and ETag persist across reopen
        let cfg = SyncConfig {
            token: "tok_123".into(),
            gist_id: "gist_abc".into(),
        };
        db.set_sync_config(Some(&cfg), Some("\"etag-1\"")).unwrap();
        assert_eq!(db.local_revision(), rev_before);

        let mut reopened = MemoryDb::open(&path).unwrap();
        assert_eq!(reopened.category_sync_id(1), Some(life_sync_id.as_str()));
        assert_eq!(reopened.todo_sync_id(1), Some(milk_sync_id.as_str()));
        assert_eq!(reopened.sync_config(), Some(cfg));
        assert_eq!(reopened.sync_etag(), Some("\"etag-1\""));
        reopened.close().unwrap();

        // Deleting a todo records a tombstone and bumps revision
        let temp_id = db.add_in_category("Temp", 1).unwrap();
        let temp_sync = db.todo_sync_id(temp_id).unwrap().to_string();
        db.delete(temp_id).unwrap();
        assert!(db.local_revision() > rev_before);
        let snap = db.export_sync_snapshot();
        assert!(snap
            .tombstones
            .iter()
            .any(|t| t.entity_type == "todo" && t.sync_id == temp_sync));

        // Applying merged snapshot preserves local IDs on matching sync_ids and adds remote items
        let mut remote = snap.clone();
        remote.theme = SyncTheme {
            value: "Ocean".into(),
            updated_at: i64::MAX / 2,
        };
        remote.categories.push(SyncCategory {
            sync_id: "remote-cat".into(),
            name: "Work".into(),
            icon: "💼".into(),
            color: "Ocean".into(),
            position: 1,
            width: None,
            height: None,
            updated_at: 9999,
        });
        remote.todos.push(SyncTodo {
            sync_id: "remote-todo".into(),
            title: "Ship Android".into(),
            done: false,
            category_sync_id: "remote-cat".into(),
            parent_sync_id: None,
            position: 0,
            high_priority: true,
            completed_at: None,
            updated_at: 9999,
        });
        let rev_before_apply = db.local_revision();
        assert!(db.apply_sync_snapshot(&remote).unwrap());
        assert_eq!(db.local_revision(), rev_before_apply);
        assert_eq!(db.app_theme(), "Ocean");
        assert_eq!(db.category_sync_id(1), Some(life_sync_id.as_str()));
        assert_eq!(db.todo_sync_id(1), Some(milk_sync_id.as_str()));
        let cats = db.list_categories();
        assert_eq!(cats.len(), 2);
        assert_eq!(cats[1].name, "Work");
        assert_eq!(db.list_category_todos(cats[1].id)[0].title, "Ship Android");

        // Second identical apply returns false (no-op)
        assert!(!db.apply_sync_snapshot(&remote).unwrap());

        db.set_sync_config(None, None).unwrap();
        assert_eq!(db.sync_config(), None);
        assert_eq!(db.sync_etag(), None);
        db.close().unwrap();
    }

    #[test]
    fn test_delete_completed_archives_with_dates_and_reorders_empty_categories() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("todos.sqlite");
        let mut db = MemoryDb::open(&path).unwrap();

        let life = db.add_category_with_icon("Life", "🏠").unwrap();
        let work = db.add_category_with_icon("Work", "💼").unwrap();
        let home = db.add_category("Home").unwrap();

        let t1 = db.add_in_category("Buy milk", life).unwrap();
        let t2 = db.add_in_category("Send report", work).unwrap();
        let t3 = db.add_in_category("Plan sprint", work).unwrap();
        let t4 = db.add_in_category("Clean desk", home).unwrap();

        assert_eq!(db.completed_todo_count(), 0);
        assert!(db.todo(t1).unwrap().completed_at.is_none());

        db.set_done(t1, true).unwrap();
        db.set_done(t2, true).unwrap();
        db.set_done(t4, true).unwrap();
        // Uncheck t4 to verify completed_at clears
        assert!(db.todo(t4).unwrap().completed_at.is_some());
        db.set_done(t4, false).unwrap();
        assert!(db.todo(t4).unwrap().completed_at.is_none());

        let t1_completed_at = db.todo(t1).unwrap().completed_at.unwrap();
        let t2_completed_at = db.todo(t2).unwrap().completed_at.unwrap();
        assert_eq!(db.completed_todo_count(), 2);

        // Before bulk delete, list_completed_items includes currently-done active todos
        let active_completed = db.list_completed_items();
        assert_eq!(active_completed.len(), 2);
        assert!(active_completed.iter().all(|c| !c.archived));

        let before_clear = db.export_sync_snapshot();

        // Delete all completed items across all categories
        let deleted = db.delete_completed().unwrap();
        assert_eq!(deleted, 2);
        assert_eq!(db.completed_todo_count(), 0);
        assert_eq!(db.list_category_todos(life).len(), 0);
        assert_eq!(db.list_category_todos(work).len(), 1);
        assert_eq!(db.list_category_todos(work)[0].id, t3);
        assert_eq!(db.list_category_todos(home).len(), 1);

        // Life became empty and moved to the end of category ordering
        let cat_names: Vec<String> = db.list_categories().into_iter().map(|c| c.name).collect();
        assert_eq!(cat_names, vec!["Work", "Home", "Life"]);

        // Completed items are preserved in archive with their completion dates and categories
        let archived = db.list_completed_items();
        assert_eq!(archived.len(), 2);
        assert!(archived.iter().all(|c| c.archived));
        let milk = archived.iter().find(|c| c.title == "Buy milk").unwrap();
        assert_eq!(milk.category_name, "Life");
        assert_eq!(milk.category_icon, "🏠");
        assert_eq!(milk.completed_at, t1_completed_at);
        let report = archived.iter().find(|c| c.title == "Send report").unwrap();
        assert_eq!(report.category_name, "Work");
        assert_eq!(report.category_icon, "💼");
        assert_eq!(report.completed_at, t2_completed_at);

        let after_clear = db.export_sync_snapshot();
        assert_eq!(
            crate::sync::merge_snapshots(&after_clear, &before_clear),
            after_clear
        );

        // Persists across reopen
        db.close().unwrap();
        let mut reopened = MemoryDb::open(&path).unwrap();
        let reopened_cats: Vec<String> = reopened
            .list_categories()
            .into_iter()
            .map(|c| c.name)
            .collect();
        assert_eq!(reopened_cats, vec!["Work", "Home", "Life"]);
        assert_eq!(reopened.list_completed_items().len(), 2);

        // Permanently deleting an archived completed item removes it and records tombstone
        let milk_id = reopened
            .list_completed_items()
            .into_iter()
            .find(|c| c.title == "Buy milk")
            .unwrap()
            .id;
        reopened.delete_completed_item(milk_id).unwrap();
        assert_eq!(reopened.list_completed_items().len(), 1);
        let snap = reopened.export_sync_snapshot();
        assert!(snap
            .tombstones
            .iter()
            .any(|t| t.entity_type == "completed_item"));
        reopened.close().unwrap();
    }

    #[test]
    fn test_empty_category_moves_to_end_on_delete_and_on_open() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("todos.sqlite");
        let mut db = MemoryDb::open(&path).unwrap();

        let a = db.add_category("Alpha").unwrap();
        let b = db.add_category("Beta").unwrap();
        let c = db.add_category("Gamma").unwrap();

        let a_todo = db.add_in_category("Only task in A", a).unwrap();
        db.add_in_category("Task in B", b).unwrap();
        db.add_in_category("Task in C", c).unwrap();

        // Deleting the last item in Alpha moves Alpha to the end
        db.delete(a_todo).unwrap();
        let names: Vec<String> = db.list_categories().into_iter().map(|g| g.name).collect();
        assert_eq!(names, vec!["Beta", "Gamma", "Alpha"]);

        // Manually move empty Alpha back to position 0, then reopen DB -> should move to end on open
        db.move_category(a, 0).unwrap();
        let names_before: Vec<String> = db.list_categories().into_iter().map(|g| g.name).collect();
        assert_eq!(names_before, vec!["Alpha", "Beta", "Gamma"]);
        db.close().unwrap();

        let mut reopened = MemoryDb::open(&path).unwrap();
        let names_after: Vec<String> = reopened
            .list_categories()
            .into_iter()
            .map(|g| g.name)
            .collect();
        assert_eq!(names_after, vec!["Beta", "Gamma", "Alpha"]);
        reopened.close().unwrap();
    }

    #[test]
    fn test_civil_date_formatting() {
        assert_eq!(civil_from_days(0), (1970, 1, 1));
        assert_eq!(civil_from_days(19_782), (2024, 2, 29));
        assert_eq!(format_date_long(2026, 12, 18), "December 18, 2026");
        assert_eq!(format_date_short(2026, 12, 18), "Dec 18, 2026");
    }
}
